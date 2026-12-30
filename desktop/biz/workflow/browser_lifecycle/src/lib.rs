//! Persist admission before starting any browser work. The local gate serializes
//! side effects, while the driver retains a cross-process claim for the session.

pub mod infra;
use profile_domain::validate_id;
use profile_service::{Error, ErrorKind, Phase, Profile, ProfileService};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    Running,
    Stopped,
    ProxyFailed(ProxyFailure),
    Uncertain,
    /// A different desktop holds the claim. Leave its snapshot untouched.
    Busy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyFailure {
    Unavailable,
    Timeout,
    Mismatch,
    Controller,
    TunnelClosed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrowserEngine {
    #[default]
    Unknown,
    Chrome,
    Chromium,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExtensionState {
    #[default]
    Off,
    Pending,
    Ready,
    Unavailable,
    SidePanelOnly,
    CookieBridgeOnly,
}

impl ExtensionState {
    /// Never infer readiness from persisted settings or a session owned by another desktop.
    pub fn observe(profile: &Profile, lifecycle: Option<&Lifecycle>) -> Self {
        if !profile.extensions.enabled() {
            return Self::Off;
        }
        if profile.phase != Phase::Running {
            return Self::Pending;
        }
        let Some(owner) = lifecycle.filter(|owner| owner.context.driver.owns(profile)) else {
            return Self::Unavailable;
        };
        owner.context.driver.extension_state(profile)
    }
}

/// All external operations must have deadlines. The driver verifies the current
/// revision, session and phase again under its claim immediately before spawning.
pub trait BrowserDriver: Send + Sync {
    fn engine(&self, _profile: &Profile) -> BrowserEngine {
        BrowserEngine::Unknown
    }
    fn reserve(&self, profile: &Profile) -> Result<(), Error>;
    fn release(&self, profile: &Profile);
    fn owns(&self, profile: &Profile) -> bool;
    fn launch(&self, profile: &Profile, site: &str) -> RunState;
    fn open_site(&self, profile: &Profile, site: &str) -> RunState;
    fn stop(&self, profile: &Profile) -> RunState;
    fn probe(&self, profile: &Profile) -> RunState;
    /// Return only the observation belonging to the supplied profile and session.
    fn extension_state(&self, _profile: &Profile) -> ExtensionState {
        ExtensionState::Unavailable
    }
}

struct Context {
    closing: AtomicBool,
    failures: Mutex<HashMap<String, (i64, ProxyFailure)>>,
    service: Arc<ProfileService>,
    driver: Arc<dyn BrowserDriver>,
}

pub struct Lifecycle {
    context: Arc<Context>,
    workers: Mutex<Workers>,
}

#[derive(Default)]
struct Workers {
    profiles: HashMap<String, Slot>,
}

#[derive(Default)]
struct Slot {
    gate: Arc<Mutex<()>>,
    jobs: Vec<JoinHandle<()>>,
}

impl Lifecycle {
    pub fn proxy_failure(&self, profile: &Profile) -> Option<ProxyFailure> {
        if profile.phase != Phase::Stopped || profile.proxy == profile_service::Proxy::Direct {
            return None;
        }
        let failures = self.context.failures.lock().ok()?;
        let (revision, reason) = failures.get(&profile.profile_id)?;
        (*revision == profile.revision).then_some(*reason)
    }

    pub fn engine(&self, profile: &Profile) -> BrowserEngine {
        self.context.driver.engine(profile)
    }

    pub fn new(service: Arc<ProfileService>, driver: Arc<dyn BrowserDriver>) -> Self {
        Self {
            context: Arc::new(Context {
                failures: Mutex::default(),
                service,
                driver,
                closing: AtomicBool::new(false),
            }),
            workers: Mutex::default(),
        }
    }

    fn admit(&self) -> Result<MutexGuard<'_, Workers>, Error> {
        let workers = self.workers.lock().map_err(|_| ErrorKind::Internal)?;
        if self.context.closing.load(Ordering::Acquire) {
            return Err(ErrorKind::Unavailable.into());
        }
        Ok(workers)
    }

    pub fn start(&self, id: &str, expected: i64, site: &str) -> Result<Profile, Error> {
        // Image handoffs start with a blank page. Only the in-process image adapter
        // may create and bind the dedicated target on the owned browser pipe.
        let site = if site == "chatgpt" {
            "chatgpt"
        } else {
            validate_site(site)?
        };
        let mut workers = self.admit()?;
        let context = &self.context;
        let mut proposed = context.service.get(id)?;
        proposed.check_write(expected)?;
        if site == "extensions"
            && (!proposed.extensions.enabled() || proposed.proxy != profile_service::Proxy::Direct)
        {
            return Err(ErrorKind::Precondition.into());
        }
        let session = uuid::Uuid::new_v4().simple().to_string();
        proposed.phase = Phase::Starting;
        proposed.revision = expected.checked_add(1).ok_or(ErrorKind::Precondition)?;
        proposed.session_id = Some(session.clone());
        // Acquire before T1 so another desktop cannot recover this reservation
        // as an abandoned start between commit and the first worker instruction.
        context.driver.reserve(&proposed)?;
        let accepted = match context.service.begin_start(id, expected, &session) {
            Ok(profile) => profile,
            Err(err) => {
                context.driver.release(&proposed);
                return Err(err);
            }
        };
        if let Ok(mut failures) = context.failures.lock() {
            failures.remove(id);
        }
        let slot = workers.profiles.entry(id.into()).or_default();
        if let Err(err) = slot.enqueue(context.clone(), accepted.clone(), Some(site)) {
            context.driver.release(&accepted);
            return Err(err);
        }
        Ok(accepted)
    }

    pub fn stop(&self, id: &str, expected: i64, session_id: &str) -> Result<Profile, Error> {
        let mut workers = self.admit()?;
        // Commit T3 even while launch is inside the driver. Only the actual
        // stop waits for the gate; any late T2 then fails its version check.
        let accepted = self.context.service.begin_stop(id, expected, session_id)?;
        let slot = workers.profiles.entry(id.into()).or_default();
        slot.enqueue(self.context.clone(), accepted.clone(), None)?;
        Ok(accepted)
    }

    pub fn open_site(
        &self,
        id: &str,
        expected: i64,
        session_id: &str,
        site: &str,
    ) -> Result<Profile, Error> {
        let site = validate_site(site)?;
        validate_id(id)?;
        validate_id(session_id)?;
        let mut workers = self.admit()?;
        let gate = workers.profiles.entry(id.into()).or_default().gate.clone();
        let _guard = gate.try_lock().map_err(|_| ErrorKind::Unavailable)?;
        drop(workers);
        let context = &self.context;
        let profile = context.service.get(id)?;
        profile.check_session(expected, session_id)?;
        if (site == "extensions" && !profile.extensions.enabled())
            || profile.phase != Phase::Running
            || !context.driver.owns(&profile)
        {
            return Err(ErrorKind::Precondition.into());
        }
        let result = context.driver.open_site(&profile, site);
        if result != RunState::Running {
            context.observe(&profile, result)?;
            return Err(ErrorKind::Unavailable.into());
        }
        context.service.get(id)
    }

    /// Recover interrupted transitions and detect manual exits. Never relaunch.
    pub fn tick(&self) {
        if let Ok(mut workers) = self.admit() {
            workers.profiles.retain(|_, slot| {
                slot.reap();
                !slot.jobs.is_empty() || Arc::strong_count(&slot.gate) > 1
            });
        } else {
            return;
        }
        let profiles = match self.context.service.list() {
            Ok(rows) => rows,
            Err(err) => {
                eprintln!("browser recovery list failed: {err}");
                return;
            }
        };
        for profile in profiles.into_iter().filter(|p| p.session_id.is_some()) {
            let Ok(mut workers) = self.admit() else {
                return;
            };
            let slot = workers
                .profiles
                .entry(profile.profile_id.clone())
                .or_default();
            if !slot.jobs.is_empty() {
                continue;
            }
            let gate = slot.gate.clone();
            let Ok(_guard) = gate.try_lock() else {
                continue;
            };
            drop(workers);
            log_failure(&profile, self.context.process(&profile, None));
        }
    }

    /// Prevent new requests and drain all local effects before stopping our
    /// own sessions. A foreign desktop's running browser is left untouched.
    pub fn shutdown(&self) {
        let mut workers = self.workers.lock().unwrap_or_else(|err| err.into_inner());
        if self.context.closing.swap(true, Ordering::AcqRel) {
            return;
        }
        let slots = std::mem::take(&mut workers.profiles);
        drop(workers);
        // Invalidate in-flight starts before waiting for their external work.
        // Drivers recheck this durable snapshot immediately before spawning.
        if let Ok(profiles) = self.context.service.list() {
            for profile in profiles {
                if profile.phase == Phase::Starting
                    && self.context.driver.owns(&profile)
                    && let Some(session) = &profile.session_id
                {
                    log_failure(
                        &profile,
                        self.context
                            .service
                            .begin_stop(&profile.profile_id, profile.revision, session)
                            .map(|_| ()),
                    );
                }
            }
        }
        for (_, slot) in slots {
            for job in slot.jobs {
                join(job);
            }
            // Synchronous site opens and recovery calls also own this gate.
            drop(slot.gate.lock().unwrap_or_else(|err| err.into_inner()));
        }
        let profiles = match self.context.service.list() {
            Ok(rows) => rows,
            Err(err) => {
                eprintln!("browser shutdown list failed: {err}");
                return;
            }
        };
        for profile in profiles {
            if profile.session_id.is_some() && self.context.driver.owns(&profile) {
                log_failure(&profile, self.context.shutdown_session(&profile));
            }
        }
    }
}

impl Drop for Lifecycle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl Slot {
    fn enqueue(
        &mut self,
        context: Arc<Context>,
        profile: Profile,
        site: Option<&'static str>,
    ) -> Result<(), Error> {
        let gate = self.gate.clone();
        let job = thread::Builder::new()
            .name("browser-lifecycle".into())
            .spawn(move || {
                let _guard = gate.lock().unwrap_or_else(|err| err.into_inner());
                log_failure(&profile, context.process(&profile, site));
            })
            .map_err(|err| Error::with_source(ErrorKind::Unavailable, err))?;
        self.jobs.push(job);
        Ok(())
    }

    fn reap(&mut self) {
        let mut index = 0;
        while index < self.jobs.len() {
            if self.jobs[index].is_finished() {
                join(self.jobs.swap_remove(index));
            } else {
                index += 1;
            }
        }
    }
}

impl Context {
    fn process(&self, snapshot: &Profile, launch_site: Option<&str>) -> Result<(), Error> {
        if self.service.get(&snapshot.profile_id)? != *snapshot {
            return Ok(());
        }
        let result = if let Some(site) = launch_site {
            if self.closing.load(Ordering::Acquire) {
                return Ok(());
            }
            self.driver.launch(snapshot, site)
        } else if snapshot.phase == Phase::Stopping && self.driver.owns(snapshot) {
            self.driver.stop(snapshot)
        } else {
            self.driver.probe(snapshot)
        };
        self.observe(snapshot, result)
    }

    fn observe(&self, snapshot: &Profile, result: RunState) -> Result<(), Error> {
        let observed = match result {
            RunState::Busy => return Ok(()),
            RunState::Stopped | RunState::ProxyFailed(_) => Phase::Stopped,
            RunState::Running if snapshot.phase == Phase::Running => return Ok(()),
            RunState::Running
                if snapshot.phase == Phase::Starting && self.driver.owns(snapshot) =>
            {
                Phase::Running
            }
            _ if snapshot.phase == Phase::Uncertain => return Ok(()),
            _ => Phase::Uncertain,
        };
        if let RunState::ProxyFailed(reason) = result {
            // Readers of the new revision must also observe its failure reason.
            let mut failures = self.failures.lock().unwrap_or_else(|err| err.into_inner());
            let stopped = self.service.report(snapshot, observed)?;
            failures.insert(stopped.profile_id, (stopped.revision, reason));
        } else {
            self.service.report(snapshot, observed)?;
        }
        if observed == Phase::Stopped {
            self.driver.release(snapshot);
        }
        Ok(())
    }

    fn shutdown_session(&self, profile: &Profile) -> Result<(), Error> {
        let session = profile
            .session_id
            .as_deref()
            .ok_or(ErrorKind::Precondition)?;
        let stopping = if profile.phase == Phase::Stopping {
            profile.clone()
        } else {
            self.service
                .begin_stop(&profile.profile_id, profile.revision, session)?
        };
        self.process(&stopping, None)
    }
}

fn validate_site(site: &str) -> Result<&'static str, Error> {
    match site {
        "" => Ok("doubao"),
        "extensions" => Ok("extensions"),
        _ => profile_domain::Shortcuts::known(site).ok_or_else(|| ErrorKind::Invalid.into()),
    }
}

fn join(job: JoinHandle<()>) {
    if job.join().is_err() {
        eprintln!("browser lifecycle worker panicked; pending session will be probed");
    }
}

fn log_failure(profile: &Profile, result: Result<(), Error>) {
    if let Err(err) = result
        && err.kind() != ErrorKind::Conflict
    {
        eprintln!(
            "browser lifecycle {} {:?} failed: {err}",
            profile.profile_id, profile.phase
        );
    }
}
