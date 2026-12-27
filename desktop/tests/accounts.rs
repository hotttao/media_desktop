//! Real loopback, SQLite and session transitions with controlled page evidence.
use account_client::{Client, ClientError, Observation};
use account_repo::SqliteAccounts;
use account_verification::{Clock, Observation as Seen, SiteObserver, Verification};
use browser_lifecycle::{BrowserDriver, Lifecycle, RunState};
use profile_client::new_id;
use profile_handler::ManagementServer;
use profile_repo::SqliteProfiles;
use profile_service::{Error, ErrorKind, Phase, Profile, ProfileService, Proxy};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

type Failure = Box<dyn std::error::Error + Send + Sync>;

struct StubDriver(Option<String>);
impl BrowserDriver for StubDriver {
    fn engine(&self, _: &Profile) -> browser_lifecycle::BrowserEngine {
        browser_lifecycle::BrowserEngine::Chromium
    }
    fn reserve(&self, _: &Profile) -> Result<(), Error> {
        Err(ErrorKind::Precondition.into())
    }
    fn release(&self, _: &Profile) {}
    fn owns(&self, profile: &Profile) -> bool {
        self.0.is_some() && self.0 == profile.session_id
    }
    fn extension_state(&self, profile: &Profile) -> browser_lifecycle::ExtensionState {
        assert!(self.owns(profile));
        browser_lifecycle::ExtensionState::Ready
    }
    fn launch(&self, _: &Profile, _: &str) -> RunState {
        panic!("no launches in account tests")
    }
    fn open_site(&self, profile: &Profile, site: &str) -> RunState {
        assert!(self.owns(profile));
        assert!(matches!(site, "douyin" | "xiaohongshu" | "extensions"));
        RunState::Running
    }
    fn stop(&self, _: &Profile) -> RunState {
        RunState::Stopped
    }
    fn probe(&self, _: &Profile) -> RunState {
        RunState::Stopped
    }
}

struct Pages {
    identity: AtomicU8,
    base: Instant,
    seconds: AtomicU64,
}

impl Pages {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            identity: AtomicU8::new(1),
            base: Instant::now(),
            seconds: AtomicU64::new(0),
        })
    }
    fn switch(&self, identity: u8) {
        self.identity.store(identity, Ordering::SeqCst);
    }
}

impl SiteObserver for Pages {
    fn observe(&self, _: &str, _: &str, site: &str) -> Seen {
        assert!(matches!(site, "doubao" | "muse"));
        match self.identity.load(Ordering::SeqCst) {
            0 => Seen::SignedOut,
            3 => Seen::Unknown,
            key => Seen::Matched {
                subject_ref: format!("private-{key}"),
                masked_label: format!("***{key}"),
            },
        }
    }
}

impl Clock for Pages {
    fn now(&self) -> Instant {
        self.base + Duration::from_secs(self.seconds.load(Ordering::SeqCst))
    }
    fn utc_ms(&self) -> Result<i64, account_verification::Error> {
        Ok(1_800_000_000_000)
    }
}

struct Fixture {
    profiles: Arc<ProfileService>,
    workflow: Arc<Verification>,
    pages: Arc<Pages>,
}

impl Fixture {
    fn open(root: &Path) -> Result<Self, Failure> {
        let path = root.join("desktop.sqlite3");
        let profiles = Arc::new(ProfileService::new(
            Arc::new(SqliteProfiles::open(&path)?),
            vec![],
        ));
        let pages = Pages::new();
        let workflow = Arc::new(Verification::with_clock(
            Arc::new(SqliteAccounts::open(&path)?),
            pages.clone(),
            pages.clone(),
        ));
        Ok(Self {
            profiles,
            workflow,
            pages,
        })
    }

    async fn serve(&self) -> Result<(ManagementServer, Client), Failure> {
        let token = format!("{}{}", new_id(), new_id());
        let lifecycle = Arc::new(Lifecycle::new(
            self.profiles.clone(),
            Arc::new(StubDriver(None)),
        ));
        let server = ManagementServer::start_full(
            self.profiles.clone(),
            token.clone(),
            lifecycle,
            self.workflow.clone(),
        )
        .await?;
        let client = Client::new(server.port(), token);
        Ok((server, client))
    }

    fn running(&self) -> Result<(String, String), Failure> {
        let profile = new_id();
        let session = new_id();
        self.profiles.create(&profile, "A", Proxy::Direct)?;
        let started = self.profiles.begin_start(&profile, 1, &session)?;
        self.profiles.report(&started, Phase::Running)?;
        Ok((profile, session))
    }
}

#[tokio::test]
async fn authenticate_before_all_six_methods_and_scope_candidates_to_listener()
-> Result<(), Failure> {
    let tmp = tempfile::tempdir()?;
    let f = Fixture::open(tmp.path())?;
    let (profile, session) = f.running()?;
    let (server, client) = f.serve().await?;
    let id = new_id();
    for token in [String::new(), "e".repeat(64)] {
        let bad = Client::new(server.port(), token);
        assert_eq!(
            bad.inspect("", "", "").await,
            Err(ClientError::Unauthenticated)
        );
        assert_eq!(bad.list("").await, Err(ClientError::Unauthenticated));
        for result in [
            bad.bind("", "").await,
            bad.get("").await,
            bad.verify("", 0, "").await,
            bad.unbind("", 0).await,
        ] {
            assert_eq!(result, Err(ClientError::Unauthenticated));
        }
    }
    let health = health_handler::LocalServer::start().await?;
    assert_eq!(
        Client::new(health.port(), String::new())
            .list(&profile)
            .await,
        Err(ClientError::Unimplemented)
    );
    health.shutdown().await?;
    assert_eq!(
        client.inspect(&profile, &session, "https://invalid").await,
        Err(ClientError::Invalid)
    );
    assert_eq!(
        client.inspect(&profile, &session, "unknown").await,
        Err(ClientError::Precondition)
    );
    let candidate = client.inspect(&profile, &session, "doubao").await?;
    assert_eq!(candidate.masked_label, "***1");
    assert!(!format!("{candidate:?}").contains(&candidate.observation_ref));
    server.shutdown().await?;
    let (server, client) = f.serve().await?;
    assert_eq!(
        client.bind(&id, &candidate.observation_ref).await,
        Err(ClientError::Precondition)
    );
    let candidate = client.inspect(&profile, &session, "doubao").await?;
    f.pages.seconds.store(120, Ordering::SeqCst);
    assert_eq!(
        client.bind(&id, &candidate.observation_ref).await,
        Err(ClientError::Precondition)
    );
    let candidate = client.inspect(&profile, &session, "doubao").await?;
    f.pages.switch(2);
    assert_eq!(
        client.bind(&id, &candidate.observation_ref).await,
        Err(ClientError::Precondition)
    );
    f.pages.switch(1);
    assert_eq!(
        client.bind(&id, &candidate.observation_ref).await,
        Err(ClientError::Precondition)
    );
    assert_eq!(client.get(&id).await, Err(ClientError::NotFound));
    assert!(client.list(&profile).await?.is_empty());
    server.shutdown().await
}

#[tokio::test]
async fn observations_never_replace_the_target_and_unbind_retains_history() -> Result<(), Failure> {
    let tmp = tempfile::tempdir()?;
    let f = Fixture::open(tmp.path())?;
    let (profile, session) = f.running()?;
    let (server, client) = f.serve().await?;
    let id = new_id();
    let candidate = client.inspect(&profile, &session, "muse").await?;
    let muse = client.bind(&new_id(), &candidate.observation_ref).await?;
    let candidate = client.inspect(&profile, &session, "doubao").await?;
    let mut account = client.bind(&id, &candidate.observation_ref).await?;
    assert_eq!(client.get(&id).await?, account);
    assert_eq!(account.last_observation, Observation::Matched);
    assert_eq!(account.revision, 1);
    assert_eq!(
        client.list(&profile).await?,
        [account.clone(), muse.clone()]
    );
    assert_eq!(client.unbind(&id, 1).await, Err(ClientError::Precondition));
    for (identity, expected) in [
        (2, Observation::Mismatch),
        (0, Observation::SignedOut),
        (3, Observation::Unknown),
        (1, Observation::Matched),
    ] {
        f.pages.switch(identity);
        account = client.verify(&id, account.revision, &session).await?;
        assert_eq!(account.last_observation, expected);
    }
    assert_eq!(
        client.verify(&id, 1, &session).await,
        Err(ClientError::Conflict)
    );
    let stopped = f
        .profiles
        .report(&f.profiles.get(&profile)?, Phase::Stopped)?;
    let next = new_id();
    let starting = f.profiles.begin_start(&profile, stopped.revision, &next)?;
    let running = f.profiles.report(&starting, Phase::Running)?;
    assert_eq!(client.get(&id).await?.observed_session_id, session);
    assert_eq!(
        client.verify(&id, account.revision, &session).await,
        Err(ClientError::Precondition)
    );
    account = client.verify(&id, account.revision, &next).await?;
    assert_eq!(account.observed_session_id, next);
    let stopped = f.profiles.report(&running, Phase::Stopped)?;
    let removed = client.unbind(&id, account.revision).await?;
    assert!(removed.revoked);
    assert_eq!(removed.observed_session_id, next);
    assert_eq!(
        client.unbind(&id, removed.revision).await,
        Err(ClientError::Precondition)
    );
    assert_eq!(client.list(&profile).await?, std::slice::from_ref(&muse));
    let blocked = f.profiles.delete(&profile, stopped.revision);
    assert!(matches!(blocked,Err(error) if error.kind()==ErrorKind::Precondition));
    client.unbind(&muse.account_id, 1).await?;
    f.profiles.delete(&profile, stopped.revision)?;
    server.shutdown().await?;
    drop(f);
    let (server, client) = Fixture::open(tmp.path())?.serve().await?;
    assert_eq!(client.get(&id).await?, removed);
    assert!(client.list(&profile).await?.is_empty());
    server.shutdown().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_bindings_respect_both_unique_keys() -> Result<(), Failure> {
    let tmp = tempfile::tempdir()?;
    let a = Fixture::open(tmp.path())?;
    let b = Fixture::open(tmp.path())?;
    let (pa, sa) = a.running()?;
    let (pb, sb) = b.running()?;
    let (first, one) = a.serve().await?;
    let (second, two) = b.serve().await?;
    let ca = one.inspect(&pa, &sa, "doubao").await?;
    let cb = two.inspect(&pb, &sb, "doubao").await?;
    let ia = new_id();
    let ib = new_id();
    let (x, y) = tokio::join!(
        one.bind(&ia, &ca.observation_ref),
        two.bind(&ib, &cb.observation_ref)
    );
    let (profile, session) = match (x, y) {
        (Ok(_), Err(ClientError::AlreadyExists)) => (&pa, &sa),
        (Err(ClientError::AlreadyExists), Ok(_)) => (&pb, &sb),
        _ => panic!("expected one binding across both connections"),
    };
    a.pages.switch(2);
    let candidate = one.inspect(profile, session, "doubao").await?;
    assert_eq!(
        one.bind(&new_id(), &candidate.observation_ref).await,
        Err(ClientError::AlreadyExists)
    );
    assert_eq!(one.list(&pa).await?.len() + two.list(&pb).await?.len(), 1);
    first.shutdown().await?;
    second.shutdown().await
}

#[tokio::test]
async fn extensions_follow_the_owned_session_and_login_only_sites_cannot_be_inspected()
-> Result<(), Failure> {
    use profile_client::{
        Client as Profiles, ClientError as ProfileError, ExtensionState, Extensions, Proxy as Exit,
    };
    let tmp = tempfile::tempdir()?;
    let f = Fixture::open(tmp.path())?;
    let id = new_id();
    let session = new_id();
    let token = format!("{}{}", new_id(), new_id());
    let owner = Arc::new(StubDriver(Some(session.clone())));
    let server = ManagementServer::start_full(
        f.profiles.clone(),
        token.clone(),
        Arc::new(Lifecycle::new(f.profiles.clone(), owner)),
        f.workflow.clone(),
    )
    .await?;
    let profiles = Profiles::new(server.port(), token.clone());
    let accounts = Client::new(server.port(), token);
    let extensions = Extensions {
        side_panel: true,
        cookie_bridge: true,
    };
    profiles
        .create_with_extensions(&id, "local", Exit::Direct, extensions)
        .await?;
    let starting = f.profiles.begin_start(&id, 1, &session)?;
    assert_eq!(
        profiles.get(&id).await?.extension_state,
        ExtensionState::Pending
    );
    let running = f.profiles.report(&starting, Phase::Running)?;
    let observed = profiles.get(&id).await?;
    assert_eq!(observed.engine, profile_client::BrowserEngine::Chromium);
    assert_eq!(
        profiles
            .open(&id, observed.revision, &session, "extensions")
            .await?,
        observed
    );
    assert_eq!(observed.extension_state, ExtensionState::Ready);
    assert_eq!(observed.revision, running.revision);
    assert_eq!(
        profiles.list().await?.as_slice(),
        std::slice::from_ref(&observed)
    );
    assert_eq!(
        profiles
            .update_with_extensions(&id, 3, "local", Exit::Direct, Extensions::default())
            .await,
        Err(ProfileError::Precondition)
    );
    for site in ["douyin", "xiaohongshu"] {
        assert_eq!(profiles.open(&id, 3, &session, site).await?, observed);
        assert_eq!(
            accounts.inspect(&id, &session, site).await,
            Err(ClientError::Precondition)
        );
    }
    assert_eq!(
        profiles.open(&id, 3, &session, "https://invalid").await,
        Err(ProfileError::Invalid)
    );
    let stopped = f.profiles.report(&running, Phase::Stopped)?;
    let after_stop = profiles.get(&id).await?;
    assert_eq!(after_stop.extension_state, ExtensionState::Pending);
    assert_eq!(after_stop.extensions, extensions);
    let next = f.profiles.begin_start(&id, stopped.revision, &new_id())?;
    f.profiles.report(&next, Phase::Running)?;
    assert_eq!(
        profiles.get(&id).await?.extension_state,
        ExtensionState::Unavailable
    );
    server.shutdown().await
}
