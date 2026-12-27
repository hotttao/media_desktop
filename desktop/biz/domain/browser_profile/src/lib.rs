//! A profile owns its identity permanently, including after retirement.

mod error;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub profile_id: String,
    pub display_name: String,
    pub proxy: Proxy,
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
        })
    }
}

#[derive(Debug)]
pub enum Change {
    Replace(Settings),
    Retire,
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
            revision: 1,
            phase: Phase::Stopped,
            session_id: None,
        })
    }

    pub fn check_write(&self, expected: i64) -> Result<(), Error> {
        if self.revision != expected {
            return Err(ErrorKind::Conflict.into());
        }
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
        self.check_write(expected)?;
        match change {
            Change::Replace(settings) => {
                if facts.pending_operation && self.proxy != settings.proxy {
                    return Err(ErrorKind::Precondition.into());
                }
                self.display_name = settings.display_name;
                self.proxy = settings.proxy;
            }
            Change::Retire => {
                if facts.active_binding || facts.pending_operation {
                    return Err(ErrorKind::Precondition.into());
                }
                self.phase = Phase::Retired;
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
