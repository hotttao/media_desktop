//! In-process presentation port. Private site and device credentials never cross it.
use std::{future::Future, path::PathBuf, pin::Pin, sync::Arc};

pub type Result<T> = std::result::Result<T, &'static str>;
#[derive(Clone)]
pub struct Photo {
    pub key: String,
    pub path: PathBuf,
    pub pixels: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
    pub description: String,
}
#[derive(Clone, PartialEq, Eq)]
pub struct Version {
    pub id: String,
    pub revision: i64,
}
#[derive(Clone)]
pub struct Draft {
    pub version: Version,
    pub from_queue: bool,
    pub handed_off: bool,
    pub isolated: bool,
    pub prompt: String,
    pub references: Vec<Photo>,
    pub selected: Option<Photo>,
    pub delivered: Option<String>,
}
pub enum Command {
    Load,
    Claim,
    Import(Option<PathBuf>),
    Save {
        version: Option<Version>,
        prompt: String,
        references: Vec<String>,
    },
    Open {
        version: Version,
        browser_revision: i64,
        new_page: bool,
    },
    Select(Version, String),
    Deliver(Version),
    Abandon(Version),
}
#[derive(Clone)]
pub enum Reply {
    Loaded(Option<Draft>, &'static str),
    Imported(Option<Photo>),
}
pub type Pending = Pin<Box<dyn Future<Output = Result<Reply>> + Send>>;
pub trait Port: Send + Sync {
    fn run(&self, profile: String, command: Command) -> Pending;
}
pub type Client = Arc<dyn Port>;
