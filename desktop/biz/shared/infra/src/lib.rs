//! Immutable presentation data. Neither the token nor the PKCE verifier crosses this port.
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Waiting,
    Pending { request: String, code: String },
    Connected,
    Offline(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    pub launch: String,
    pub link: Link,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub origin: String,
    pub username: Option<String>,
    pub authorizing: bool,
    pub revoking: bool,
    pub notice: Option<&'static str>,
    pub connections: HashMap<String, Connection>,
}

#[derive(Clone, Debug)]
pub enum Action {
    Login,
    Cancel,
    Logout,
    Approve(String, Connection),
    Reject(String, Connection),
    Unbind(String, Connection),
}

pub trait Port: Send + Sync {
    fn snapshot(&self) -> Snapshot;
    fn dispatch(&self, action: Action);
}

pub type Client = Arc<dyn Port>;
