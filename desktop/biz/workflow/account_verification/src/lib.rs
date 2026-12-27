//! Page observations are collected outside SQLite transactions. Each listener
//! gets its own one-shot candidate store, even when it shares the same observer.
use account_service::{
    AccountService, Evidence, Repository, valid_subject, validate_id, validate_site,
};
pub use account_service::{Error, ErrorKind, Observation as Outcome, SiteAccount};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

const TTL: Duration = Duration::from_secs(120);

pub trait SiteObserver: Send + Sync {
    fn registered_sites(&self) -> &[&str] {
        &["doubao", "muse"]
    }
    fn observe(&self, profile_id: &str, session_id: &str, site_key: &str) -> Observation;
}

pub enum Observation {
    Matched {
        subject_ref: String,
        masked_label: String,
    },
    SignedOut,
    Unknown,
}

pub struct Candidate {
    pub observation_ref: String,
    pub masked_label: String,
}

struct Pending {
    profile: String,
    session: String,
    site: String,
    subject: String,
    expires: Instant,
}

pub trait Clock: Send + Sync {
    fn now(&self) -> Instant;
    fn utc_ms(&self) -> Result<i64, Error>;
}

struct SystemClock;
impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn utc_ms(&self) -> Result<i64, Error> {
        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| ErrorKind::Internal)?;
        elapsed
            .as_millis()
            .try_into()
            .map_err(|_| ErrorKind::Internal.into())
    }
}

#[derive(Default)]
struct PageSlots(Mutex<HashMap<String, Weak<Mutex<()>>>>);

impl PageSlots {
    fn slot(&self, profile: &str) -> Result<Arc<Mutex<()>>, Error> {
        let mut slots = self.0.lock().map_err(|_| ErrorKind::Internal)?;
        slots.retain(|_, slot| slot.strong_count() != 0);
        if let Some(slot) = slots.get(profile).and_then(Weak::upgrade) {
            return Ok(slot);
        }
        let slot = Arc::new(Mutex::new(()));
        slots.insert(profile.to_owned(), Arc::downgrade(&slot));
        Ok(slot)
    }
}

pub struct Verification {
    accounts: AccountService,
    observer: Arc<dyn SiteObserver>,
    clock: Arc<dyn Clock>,
    slots: Arc<PageSlots>,
    pending: Mutex<HashMap<String, Pending>>,
}

impl Verification {
    pub fn new(repo: Arc<dyn Repository>, observer: Arc<dyn SiteObserver>) -> Self {
        Self::with_clock(repo, observer, Arc::new(SystemClock))
    }

    pub fn with_clock(
        repo: Arc<dyn Repository>,
        observer: Arc<dyn SiteObserver>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            accounts: AccountService::new(repo),
            observer,
            clock,
            slots: Arc::default(),
            pending: Mutex::default(),
        }
    }

    pub fn management_session(&self) -> Self {
        Self {
            accounts: self.accounts.clone(),
            observer: self.observer.clone(),
            clock: self.clock.clone(),
            slots: self.slots.clone(),
            pending: Mutex::default(),
        }
    }

    pub fn accounts(&self) -> &AccountService {
        &self.accounts
    }

    fn with_page<T>(
        &self,
        profile: &str,
        session: &str,
        site: &str,
        action: impl FnOnce() -> Result<T, Error>,
    ) -> Result<T, Error> {
        validate_id(profile)?;
        validate_id(session)?;
        validate_site(site)?;
        if !self.observer.registered_sites().contains(&site) {
            return Err(ErrorKind::Precondition.into());
        }
        let slot = self.slots.slot(profile)?;
        let _guard = slot.lock().map_err(|_| ErrorKind::Internal)?;
        self.accounts.running(profile, session)?;
        action()
    }

    pub fn inspect(&self, profile: &str, session: &str, site: &str) -> Result<Candidate, Error> {
        self.with_page(profile, session, site, || {
            let Observation::Matched {
                subject_ref,
                masked_label,
            } = self.observer.observe(profile, session, site)
            else {
                return Err(ErrorKind::Precondition.into());
            };
            if !valid_subject(&subject_ref)
                || masked_label.trim().is_empty()
                || masked_label.contains(&subject_ref)
                || masked_label.chars().any(char::is_control)
            {
                return Err(ErrorKind::Precondition.into());
            }
            self.accounts.running(profile, session)?;
            let mut pending = self.pending.lock().map_err(|_| ErrorKind::Internal)?;
            let now = self.clock.now();
            pending.retain(|_, candidate| candidate.expires > now);
            let observation_ref = Uuid::new_v4().simple().to_string();
            pending.insert(
                observation_ref.clone(),
                Pending {
                    profile: profile.into(),
                    session: session.into(),
                    site: site.into(),
                    subject: subject_ref,
                    expires: now + TTL,
                },
            );
            Ok(Candidate {
                observation_ref,
                masked_label,
            })
        })
    }

    pub fn bind(&self, account_id: &str, observation_ref: &str) -> Result<SiteAccount, Error> {
        validate_id(account_id)?;
        if observation_ref.is_empty() {
            return Err(ErrorKind::Invalid.into());
        }
        let candidate = self
            .pending
            .lock()
            .map_err(|_| ErrorKind::Internal)?
            .remove(observation_ref)
            .ok_or(ErrorKind::Precondition)?;
        let Pending {
            profile,
            session,
            site,
            subject,
            expires,
        } = candidate;
        self.with_page(&profile, &session, &site, || {
            if self.clock.now() >= expires {
                return Err(ErrorKind::Precondition.into());
            }
            let Observation::Matched { subject_ref, .. } =
                self.observer.observe(&profile, &session, &site)
            else {
                return Err(ErrorKind::Precondition.into());
            };
            if subject_ref != subject || self.clock.now() >= expires {
                return Err(ErrorKind::Precondition.into());
            }
            self.accounts.bind(
                account_id,
                &profile,
                &session,
                &site,
                &subject,
                self.clock.utc_ms()?,
            )
        })
    }

    pub fn verify(&self, id: &str, expected: i64, session: &str) -> Result<SiteAccount, Error> {
        validate_id(session)?;
        if expected <= 0 {
            return Err(ErrorKind::Invalid.into());
        }
        let target = self.accounts.get(id)?;
        target.check_active(expected)?;
        self.with_page(&target.profile_id, session, &target.site_key, || {
            let evidence =
                match self
                    .observer
                    .observe(&target.profile_id, session, &target.site_key)
                {
                    Observation::Matched { subject_ref, .. } => Evidence::Subject(subject_ref),
                    Observation::SignedOut => Evidence::SignedOut,
                    Observation::Unknown => Evidence::Unknown,
                };
            self.accounts
                .verify(id, expected, session, evidence, self.clock.utc_ms()?)
        })
    }
}
