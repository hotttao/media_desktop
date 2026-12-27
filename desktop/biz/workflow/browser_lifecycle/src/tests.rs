use super::*;
use profile_domain::{Change, Dependencies, Proxy, Repository, Settings};
use std::sync::{Barrier, atomic::AtomicUsize};

const ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const PREVIOUS: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

struct Store {
    row: Mutex<Profile>,
    fail_report: AtomicBool,
}

impl Repository for Store {
    fn insert(&self, _: &Profile) -> Result<(), Error> {
        Err(ErrorKind::AlreadyExists.into())
    }

    fn get(&self, id: &str) -> Result<Profile, Error> {
        if id != ID {
            return Err(ErrorKind::NotFound.into());
        }
        Ok(self.row.lock().map_err(|_| ErrorKind::Internal)?.clone())
    }

    fn list(&self) -> Result<Vec<Profile>, Error> {
        Ok(vec![self.get(ID)?])
    }

    fn change(&self, id: &str, expected: i64, change: Change) -> Result<Profile, Error> {
        assert_eq!(id, ID);
        if matches!(change, Change::Report { .. }) && self.fail_report.swap(false, Ordering::SeqCst)
        {
            return Err(ErrorKind::Unavailable.into());
        }
        let mut row = self.row.lock().map_err(|_| ErrorKind::Internal)?;
        *row = row.clone().apply(
            expected,
            change,
            Dependencies {
                active_binding: false,
                pending_operation: false,
            },
        )?;
        Ok(row.clone())
    }
}

fn service() -> Result<(Arc<ProfileService>, Arc<Store>), Error> {
    let store = Arc::new(Store {
        row: Mutex::new(Profile::new(ID, Settings::new("A", Proxy::Direct, &[])?)?),
        fail_report: AtomicBool::new(false),
    });
    Ok((Arc::new(ProfileService::new(store.clone(), vec![])), store))
}

struct Driver {
    session: Mutex<Option<String>>,
    launches: AtomicUsize,
    stops: AtomicUsize,
    state: Mutex<RunState>,
    launching: Option<Barrier>,
}

impl Driver {
    fn new(state: RunState) -> Self {
        Self {
            session: Mutex::default(),
            launches: AtomicUsize::new(0),
            stops: AtomicUsize::new(0),
            state: Mutex::new(state),
            launching: None,
        }
    }

    fn set_state(&self, state: RunState) {
        *self.state.lock().unwrap_or_else(|err| err.into_inner()) = state;
    }
}

impl BrowserDriver for Driver {
    fn reserve(&self, profile: &Profile) -> Result<(), Error> {
        let mut owner = self.session.lock().map_err(|_| ErrorKind::Internal)?;
        if owner.is_some() {
            return Err(ErrorKind::Unavailable.into());
        }
        *owner = profile.session_id.clone();
        Ok(())
    }

    fn release(&self, profile: &Profile) {
        let mut owner = self.session.lock().unwrap_or_else(|err| err.into_inner());
        if *owner == profile.session_id {
            *owner = None;
        }
    }

    fn owns(&self, profile: &Profile) -> bool {
        *self.session.lock().unwrap_or_else(|err| err.into_inner()) == profile.session_id
    }

    fn launch(&self, profile: &Profile, site: &str) -> RunState {
        assert!(self.owns(profile));
        assert_eq!(site, "doubao");
        self.launches.fetch_add(1, Ordering::SeqCst);
        if let Some(gate) = &self.launching {
            gate.wait();
            gate.wait();
        }
        self.probe(profile)
    }

    fn open_site(&self, profile: &Profile, site: &str) -> RunState {
        assert!(self.owns(profile));
        assert_eq!(site, "muse");
        self.probe(profile)
    }

    fn stop(&self, profile: &Profile) -> RunState {
        assert!(self.owns(profile));
        self.stops.fetch_add(1, Ordering::SeqCst);
        self.set_state(RunState::Stopped);
        RunState::Stopped
    }

    fn probe(&self, _: &Profile) -> RunState {
        *self.state.lock().unwrap_or_else(|err| err.into_inner())
    }
}

// Synchronize on workers instead of relying on timing or sleep.
fn drain(lifecycle: &Lifecycle) -> Result<(), Error> {
    let mut workers = lifecycle.admit()?;
    for slot in workers.profiles.values_mut() {
        for job in slot.jobs.drain(..) {
            job.join().map_err(|_| ErrorKind::Internal)?;
        }
    }
    Ok(())
}

#[test]
fn start_returns_before_launch_completes_and_stop_fences_late_readiness() -> Result<(), Error> {
    let (service, _) = service()?;
    let driver = Arc::new(Driver {
        launching: Some(Barrier::new(2)),
        ..Driver::new(RunState::Running)
    });
    let lifecycle = Lifecycle::new(service.clone(), driver.clone());
    let starting = lifecycle.start(ID, 1, "")?;
    let gate = driver.launching.as_ref().ok_or(ErrorKind::Internal)?;
    gate.wait();
    let concurrent = lifecycle.start(ID, 1, "doubao");
    let stop = lifecycle.stop(
        ID,
        2,
        starting.session_id.as_deref().ok_or(ErrorKind::Internal)?,
    );
    lifecycle.tick();
    gate.wait();
    drain(&lifecycle)?;
    assert_eq!(starting.phase, Phase::Starting);
    assert_eq!(concurrent.map_err(|e| e.kind()), Err(ErrorKind::Conflict));
    assert_eq!(stop?.phase, Phase::Stopping);
    let settled = service.get(ID)?;
    assert_eq!((settled.phase, settled.revision), (Phase::Stopped, 4));
    assert!(settled.session_id.is_none());
    assert_eq!(driver.launches.load(Ordering::SeqCst), 1);
    assert_eq!(driver.stops.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn a_failed_ready_commit_recovers_by_probing_without_relaunch() -> Result<(), Error> {
    let (service, store) = service()?;
    let driver = Arc::new(Driver::new(RunState::Running));
    let lifecycle = Lifecycle::new(service.clone(), driver.clone());
    assert_eq!(
        lifecycle.start(ID, 1, "invalid").map_err(|e| e.kind()),
        Err(ErrorKind::Invalid)
    );
    store.fail_report.store(true, Ordering::SeqCst);
    let starting = lifecycle.start(ID, 1, "doubao")?;
    drain(&lifecycle)?;
    assert_eq!(service.get(ID)?, starting);
    lifecycle.tick();
    let running = service.get(ID)?;
    assert_eq!(running.phase, Phase::Running);
    let session = running.session_id.as_deref().ok_or(ErrorKind::Internal)?;
    assert_eq!(
        lifecycle
            .open_site(ID, 3, PREVIOUS, "muse")
            .map_err(|e| e.kind()),
        Err(ErrorKind::Precondition)
    );
    assert_eq!(lifecycle.open_site(ID, 3, session, "muse")?, running);
    assert_eq!(driver.launches.load(Ordering::SeqCst), 1);
    driver.set_state(RunState::Stopped);
    lifecycle.tick();
    assert_eq!(service.get(ID)?.phase, Phase::Stopped);
    assert!(!driver.owns(&running));
    Ok(())
}

#[test]
fn interrupted_start_or_stop_preserves_uncertain_session_until_directory_is_free()
-> Result<(), Error> {
    for stopping in [false, true] {
        let (service, _) = service()?;
        service.begin_start(ID, 1, PREVIOUS)?;
        if stopping {
            service.begin_stop(ID, 2, PREVIOUS)?;
        }
        let driver = Arc::new(Driver::new(RunState::Uncertain));
        let recovery = Lifecycle::new(service.clone(), driver.clone());
        recovery.tick();
        let retained = service.get(ID)?;
        assert_eq!(retained.phase, Phase::Uncertain);
        assert_eq!(retained.session_id.as_deref(), Some(PREVIOUS));
        assert_eq!(
            recovery
                .start(ID, retained.revision, "")
                .map_err(|e| e.kind()),
            Err(ErrorKind::Precondition)
        );
        driver.set_state(RunState::Running);
        recovery.tick();
        assert_eq!(service.get(ID)?, retained);
        driver.set_state(RunState::Stopped);
        recovery.tick();
        assert_eq!(service.get(ID)?.phase, Phase::Stopped);
        assert_eq!(driver.launches.load(Ordering::SeqCst), 0);
        assert_eq!(driver.stops.load(Ordering::SeqCst), 0);
    }
    Ok(())
}

#[test]
fn another_desktop_cannot_recover_or_shut_down_a_claimed_session() -> Result<(), Error> {
    let (service, _) = service()?;
    let driver = Arc::new(Driver::new(RunState::Running));
    let owner = Lifecycle::new(service.clone(), driver.clone());
    owner.start(ID, 1, "")?;
    drain(&owner)?;
    let running = service.get(ID)?;
    let visitor = Arc::new(Driver::new(RunState::Busy));
    let other = Lifecycle::new(service.clone(), visitor.clone());
    other.tick();
    other.shutdown();
    assert_eq!(service.get(ID)?, running);
    assert_eq!(visitor.stops.load(Ordering::SeqCst), 0);
    owner.shutdown();
    owner.shutdown();
    assert_eq!(driver.stops.load(Ordering::SeqCst), 1);
    assert_eq!(service.get(ID)?.phase, Phase::Stopped);
    assert_eq!(
        owner.start(ID, 5, "").map_err(|e| e.kind()),
        Err(ErrorKind::Unavailable)
    );
    Ok(())
}
