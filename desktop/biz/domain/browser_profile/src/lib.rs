//! A profile owns its identity permanently, including after retirement.

mod error;
mod shortcuts;
pub use shortcuts::Shortcuts;

pub use error::{Error, ErrorKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Proxy {
    Direct,
    Clash(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Stopped,
    Starting,
    Running,
    Stopping,
    Uncertain,
    Retired,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Extensions {
    pub side_panel: bool,
    pub cookie_bridge: bool,
}

impl Extensions {
    pub fn enabled(self) -> bool {
        self.side_panel || self.cookie_bridge
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub profile_id: String,
    pub display_name: String,
    pub proxy: Proxy,
    pub extensions: Extensions,
    pub shortcuts: Shortcuts,
    pub revision: i64,
    pub phase: Phase,
    pub session_id: Option<String>,
}

pub fn validate_id(id: &str) -> Result<(), Error> {
    if id.len() != 32
        || !id
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err(ErrorKind::Invalid.into());
    }
    Ok(())
}

pub fn validate_node_ref(key: &str) -> Result<(), Error> {
    if !(1..=128).contains(&key.len())
        || !key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err(ErrorKind::Invalid.into());
    }
    Ok(())
}

/// Only writes resolve the node key. A removed node must remain visible on reads.
#[derive(Debug)]
pub struct Settings {
    display_name: String,
    proxy: Proxy,
    extensions: Option<Extensions>,
    shortcuts: Option<Shortcuts>,
}

impl Settings {
    pub fn new(name: &str, proxy: Proxy, nodes: &[String]) -> Result<Self, Error> {
        let name = name.trim();
        if !(1..=80).contains(&name.chars().count()) || name.contains('\0') {
            return Err(ErrorKind::Invalid.into());
        }
        if let Proxy::Clash(key) = &proxy {
            validate_node_ref(key)?;
            if !nodes.contains(key) {
                return Err(ErrorKind::Precondition.into());
            }
        }
        Ok(Self {
            display_name: name.to_owned(),
            proxy,
            extensions: None,
            shortcuts: None,
        })
    }

    pub fn with_shortcuts(mut self, shortcuts: Shortcuts) -> Self {
        self.shortcuts = Some(shortcuts);
        self
    }

    pub fn with_extensions(mut self, extensions: Extensions) -> Self {
        self.extensions = Some(extensions);
        self
    }
}

#[derive(Debug)]
pub enum Change {
    Replace(Settings),
    Retire,
    Start(String),
    Stop(String),
    Report {
        from: Phase,
        session_id: String,
        observed: Phase,
    },
}

pub struct Dependencies {
    pub active_binding: bool,
    pub pending_operation: bool,
}

impl Profile {
    pub fn new(id: &str, settings: Settings) -> Result<Self, Error> {
        validate_id(id)?;
        Ok(Self {
            profile_id: id.to_owned(),
            display_name: settings.display_name,
            proxy: settings.proxy,
            extensions: settings.extensions.unwrap_or_default(),
            shortcuts: settings.shortcuts.unwrap_or_default(),
            revision: 1,
            phase: Phase::Stopped,
            session_id: None,
        })
    }

    pub fn check_revision(&self, expected: i64) -> Result<(), Error> {
        if expected <= 0 {
            return Err(ErrorKind::Invalid.into());
        }
        if self.revision != expected {
            return Err(ErrorKind::Conflict.into());
        }
        Ok(())
    }

    pub fn check_session(&self, expected: i64, session_id: &str) -> Result<(), Error> {
        validate_id(session_id)?;
        self.check_revision(expected)?;
        if self.session_id.as_deref() != Some(session_id) {
            return Err(ErrorKind::Precondition.into());
        }
        Ok(())
    }

    pub fn check_write(&self, expected: i64) -> Result<(), Error> {
        self.check_revision(expected)?;
        if self.phase != Phase::Stopped || self.session_id.is_some() {
            return Err(ErrorKind::Precondition.into());
        }
        Ok(())
    }

    pub fn apply(
        mut self,
        expected: i64,
        change: Change,
        facts: Dependencies,
    ) -> Result<Self, Error> {
        match change {
            Change::Replace(settings) => {
                self.check_write(expected)?;
                if facts.pending_operation && self.proxy != settings.proxy {
                    return Err(ErrorKind::Precondition.into());
                }
                self.display_name = settings.display_name;
                self.proxy = settings.proxy;
                // Resolve omitted settings against the row read in the write transaction.
                if let Some(shortcuts) = settings.shortcuts {
                    self.shortcuts = shortcuts;
                }
                if let Some(extensions) = settings.extensions {
                    self.extensions = extensions;
                }
            }
            Change::Retire => {
                self.check_write(expected)?;
                if facts.active_binding || facts.pending_operation {
                    return Err(ErrorKind::Precondition.into());
                }
                self.phase = Phase::Retired;
            }
            Change::Start(session_id) => {
                validate_id(&session_id)?;
                self.check_write(expected)?;
                self.phase = Phase::Starting;
                self.session_id = Some(session_id);
            }
            Change::Stop(session_id) => {
                self.check_session(expected, &session_id)?;
                if !matches!(
                    self.phase,
                    Phase::Starting | Phase::Running | Phase::Uncertain
                ) {
                    return Err(ErrorKind::Precondition.into());
                }
                self.phase = Phase::Stopping;
            }
            Change::Report {
                from,
                session_id,
                observed,
            } => {
                self.check_session(expected, &session_id)?;
                let allowed = matches!(
                    (from, observed),
                    (Phase::Starting, Phase::Running)
                        | (
                            Phase::Starting | Phase::Running | Phase::Stopping,
                            Phase::Uncertain
                        )
                        | (
                            Phase::Starting | Phase::Running | Phase::Stopping | Phase::Uncertain,
                            Phase::Stopped
                        )
                );
                if self.phase != from || !allowed {
                    return Err(ErrorKind::Precondition.into());
                }
                if observed == Phase::Stopped {
                    self.session_id = None;
                }
                self.phase = observed;
            }
        }
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or(ErrorKind::Precondition)?;
        Ok(self)
    }
}

pub trait Repository: Send + Sync {
    fn insert(&self, profile: &Profile) -> Result<(), Error>;
    fn get(&self, id: &str) -> Result<Profile, Error>;
    fn list(&self) -> Result<Vec<Profile>, Error>;
    /// Load current profile and dependencies, apply the change and persist in one write transaction.
    fn change(&self, id: &str, expected: i64, change: Change) -> Result<Profile, Error>;
}
