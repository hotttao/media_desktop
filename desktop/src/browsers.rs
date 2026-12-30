//! The application owns only Chrome instances connected by a private CDP pipe.
mod claim;
mod engine;
mod extension;
pub(crate) mod images;
pub(crate) mod muse;
mod pipe;
mod proxy;
mod site;
#[cfg(test)]
mod tests;

use crate::clash::Directory;
use account_verification::{Observation, SiteObserver};
use browser_lifecycle::{BrowserDriver, ExtensionState, RunState};
use claim::Claim;
use pipe::Chrome;
use profile_service::{Error, ErrorKind, Profile, ProfileService, Proxy};
use site::Site;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[cfg(windows)]
pub(crate) fn system_tool(name: &str) -> std::io::Result<PathBuf> {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("System32").join(name))
        .ok_or_else(|| std::io::Error::other("missing Windows directory"))
}

struct Session {
    id: String,
    claim: Claim,
    browser: Mutex<Option<Chrome>>,
}

pub struct Browsers {
    pub(crate) infra: Option<Arc<crate::infra::Platform>>,
    root: PathBuf,
    nodes: Arc<Directory>,
    service: Arc<ProfileService>,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
}

impl Browsers {
    pub fn new(root: PathBuf, nodes: Arc<Directory>, service: Arc<ProfileService>) -> Self {
        Self {
            infra: None,
            root,
            nodes,
            service,
            sessions: Mutex::default(),
        }
    }
    fn session(&self, id: &str, session: &str) -> Option<Arc<Session>> {
        self.sessions
            .lock()
            .ok()?
            .get(id)
            .filter(|s| s.id == session)
            .cloned()
    }
    fn owned(&self, profile: &Profile) -> Option<Arc<Session>> {
        self.session(&profile.profile_id, profile.session_id.as_deref()?)
    }
}

impl Session {
    fn state(&self, chrome: &mut Option<Chrome>) -> RunState {
        if chrome.as_mut().is_some_and(|c| !c.exited()) {
            RunState::Running
        } else if self.claim.free() {
            RunState::Stopped
        } else {
            RunState::Uncertain
        }
    }
}

impl BrowserDriver for Browsers {
    fn engine(&self, profile: &Profile) -> browser_lifecycle::BrowserEngine {
        use browser_lifecycle::BrowserEngine;
        let id = &profile.profile_id;
        if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
            return BrowserEngine::Unknown;
        }
        let dir = self.root.join("profiles").join(id);
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return BrowserEngine::Unknown;
        }
        match engine::read_marker(&dir.join(".media-engine")) {
            Ok(Some(true)) => BrowserEngine::Chromium,
            Ok(Some(false)) => BrowserEngine::Chrome,
            _ => BrowserEngine::Unknown,
        }
    }

    fn reserve(&self, p: &Profile) -> Result<(), Error> {
        let id = p.session_id.clone().ok_or(ErrorKind::Precondition)?;
        let mut sessions = self.sessions.lock().map_err(|_| ErrorKind::Internal)?;
        if sessions.contains_key(&p.profile_id) {
            return Err(ErrorKind::Unavailable.into());
        }
        let claim = Claim::acquire(&self.root, &p.profile_id)?;
        if !claim.free() {
            return Err(ErrorKind::Precondition.into());
        }
        if let Some(infra) = &self.infra {
            infra
                .check_owner(&claim.dir, false)
                .map_err(|_| ErrorKind::Precondition)?;
        }
        sessions.insert(
            p.profile_id.clone(),
            Arc::new(Session {
                id,
                claim,
                browser: Mutex::new(None),
            }),
        );
        Ok(())
    }
    fn release(&self, p: &Profile) {
        if let Ok(mut sessions) = self.sessions.lock()
            && sessions
                .get(&p.profile_id)
                .is_some_and(|s| Some(&s.id) == p.session_id.as_ref())
        {
            sessions.remove(&p.profile_id);
        }
    }
    fn owns(&self, p: &Profile) -> bool {
        self.owned(p).is_some()
    }

    fn extension_state(&self, p: &Profile) -> ExtensionState {
        let Some(session) = self.owned(p) else {
            return ExtensionState::Unavailable;
        };
        let Ok(slot) = session.browser.try_lock() else {
            return ExtensionState::Pending;
        };
        slot.as_ref()
            .map_or(ExtensionState::Unavailable, Chrome::extension_state)
    }

    fn launch(&self, p: &Profile, key: &str) -> RunState {
        let Some(session) = self.owned(p) else {
            return RunState::Uncertain;
        };
        let Ok(mut slot) = session.browser.lock() else {
            return RunState::Uncertain;
        };
        if slot.is_some() || !session.claim.free() {
            return RunState::Uncertain;
        }
        let Some(site) = Site::from_key(key) else {
            return RunState::Stopped;
        };
        let route = match &p.proxy {
            Proxy::Direct => None,
            Proxy::Clash(key) => {
                match self
                    .nodes
                    .resolve(key)
                    .map_err(|_| browser_lifecycle::ProxyFailure::Unavailable)
                    .and_then(|candidate| proxy::connect(&self.root, candidate, site))
                {
                    Ok(active) => Some(active),
                    Err(reason) => {
                        eprintln!(
                            "浏览器 {} 代理核对失败（{reason:?}），已中止启动",
                            p.profile_id
                        );
                        return RunState::ProxyFailed(reason);
                    }
                }
            }
        };
        let proxy = route.as_ref().map(|r| r.listener);
        if !self
            .service
            .get(&p.profile_id)
            .is_ok_and(|snapshot| snapshot == *p)
        {
            return RunState::Stopped;
        }
        match Chrome::launch(
            &session.claim.dir,
            proxy,
            if key == "chatgpt" {
                "about:blank"
            } else {
                site.url()
            },
            p,
            self.infra.as_deref(),
            &self.service,
        ) {
            Ok(mut chrome) => {
                chrome.route = route;
                // Chromium may replace an internal startup URL with its new-tab page.
                let ready = chrome.ready() && (key != "extensions" || chrome.open(site));
                if !ready {
                    chrome.close();
                }
                *slot = Some(chrome);
                if ready {
                    return RunState::Running;
                }
                eprintln!("浏览器 {} 未能建立控制管道", p.profile_id);
            }
            Err(e) => eprintln!("浏览器 {} 启动失败 ({:?})", p.profile_id, e.kind()),
        }
        match session.state(&mut slot) {
            RunState::Stopped => RunState::Stopped,
            _ => RunState::Uncertain,
        }
    }

    fn open_site(&self, p: &Profile, key: &str) -> RunState {
        let Some(session) = self.owned(p) else {
            return RunState::Busy;
        };
        let Ok(mut slot) = session.browser.try_lock() else {
            return RunState::Busy;
        };
        if self
            .infra
            .as_ref()
            .is_some_and(|i| i.check_owner(&session.claim.dir, false).is_err())
        {
            return RunState::Busy;
        }
        if let Some(chrome) = slot.as_mut()
            && let Some(site) = Site::from_key(key)
            && chrome.open(site)
        {
            return RunState::Running;
        }
        match session.state(&mut slot) {
            RunState::Stopped => RunState::Stopped,
            _ => RunState::Busy,
        }
    }

    fn stop(&self, p: &Profile) -> RunState {
        let Some(session) = self.owned(p) else {
            return RunState::Busy;
        };
        let Ok(mut slot) = session.browser.lock() else {
            return RunState::Uncertain;
        };
        if let Some(chrome) = slot.as_mut() {
            chrome.close();
        }
        if session.state(&mut slot) == RunState::Stopped {
            RunState::Stopped
        } else {
            RunState::Uncertain
        }
    }

    fn probe(&self, p: &Profile) -> RunState {
        if let Some(session) = self.owned(p) {
            let Ok(mut slot) = session.browser.try_lock() else {
                return RunState::Busy;
            };
            return session.state(&mut slot);
        }
        match Claim::acquire(&self.root, &p.profile_id) {
            Ok(claim) if claim.free() => RunState::Stopped,
            Err(e) if e.kind() == ErrorKind::Unavailable => RunState::Busy,
            _ => RunState::Uncertain,
        }
    }
}

impl SiteObserver for Browsers {
    fn observe(&self, id: &str, sid: &str, key: &str) -> Observation {
        let (Some(session), Some(site)) = (self.session(id, sid), Site::from_key(key)) else {
            return Observation::Unknown;
        };
        let Ok(mut slot) = session.browser.try_lock() else {
            return Observation::Unknown;
        };
        if self
            .infra
            .as_ref()
            .is_some_and(|i| i.check_owner(&session.claim.dir, false).is_err())
        {
            return Observation::Unknown;
        }
        slot.as_mut()
            .and_then(|chrome| site.observe(chrome))
            .unwrap_or(Observation::Unknown)
    }
}
