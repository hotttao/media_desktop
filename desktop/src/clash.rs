//! Discovery keeps only labels and opaque keys. A launch must resolve its
//! selected key again. Never serialize a whole Clash configuration to the UI.
use crate::config::{self, Node};
use profile_service::{Error, ErrorKind, NodeCatalog, NodeReport, SubscriptionAction};
mod subscription;
use ring::digest::{SHA256, digest};
use serde_json::Value;
use std::{
    collections::HashSet,
    env, fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, RwLock},
};

type Labels = Vec<(String, String)>;
const VERGE: &str = "io.github.clash-verge-rev.clash-verge-rev";

pub struct Directory {
    root: PathBuf,
    source: Option<PathBuf>,
    snapshot: RwLock<subscription::Snapshot>,
    refreshing: Mutex<()>,
}

// Contains local endpoint settings; intentionally neither Debug nor Clone.
pub enum Route {
    Listener(Node),
    Managed { core: PathBuf, proxy: Value },
}

fn invalid() -> io::Error {
    io::Error::other("Clash node unavailable")
}

fn verge_config() -> Option<PathBuf> {
    if let Some(path) = env::var_os("MEDIA_DESKTOP_CLASH_CONFIG") {
        return Some(path.into());
    }
    let base = if cfg!(windows) {
        PathBuf::from(env::var_os("APPDATA")?)
    } else if cfg!(target_os = "macos") {
        PathBuf::from(env::var_os("HOME")?).join("Library/Application Support")
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or(PathBuf::from(env::var_os("HOME")?).join(".local/share"))
    };
    Some(base.join(VERGE).join("clash-verge.yaml"))
}

pub fn executable() -> Option<PathBuf> {
    if let Some(program) = env::var_os("MEDIA_DESKTOP_MIHOMO") {
        let p = PathBuf::from(program);
        return (p.is_absolute() && p.is_file()).then_some(p);
    }
    let mut choices = Vec::new();
    if cfg!(windows) {
        if let Some(root) = env::var_os("PROGRAMFILES") {
            choices.push(PathBuf::from(root).join("Clash Verge/verge-mihomo.exe"));
        }
    } else {
        for dir in [
            "/usr/bin",
            "/usr/local/bin",
            "/opt/homebrew/bin",
            "/Applications/Clash Verge.app/Contents/MacOS",
        ] {
            for bin in ["verge-mihomo", "mihomo"] {
                choices.push(Path::new(dir).join(bin));
            }
        }
    }
    choices.into_iter().find(|p| p.is_absolute() && p.is_file())
}

impl Directory {
    pub fn new(root: PathBuf) -> Self {
        Self::at(root, verge_config())
    }
    fn at(root: PathBuf, source: Option<PathBuf>) -> Self {
        Self {
            root,
            source,
            snapshot: RwLock::default(),
            refreshing: Mutex::new(()),
        }
    }
    fn manual(&self) -> io::Result<bool> {
        match self.root.join("nodes.json").symlink_metadata() {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }
    fn read(&self, key: Option<&str>) -> io::Result<(Labels, Option<Route>)> {
        let mut labels = vec![];
        let mut route = None;
        if self.manual()? {
            for node in config::catalog(&self.root)? {
                labels.push((node.node_ref.clone(), node.name.clone()));
                if Some(node.node_ref.as_str()) == key {
                    route = Some(Route::Listener(node));
                }
            }
            return Ok((labels, route));
        }
        let Some(path) = self.source.as_ref() else {
            return Ok((labels, None));
        };
        if !path.is_absolute() {
            return Err(invalid());
        }
        if !path.try_exists()? && env::var_os("MEDIA_DESKTOP_CLASH_CONFIG").is_none() {
            if self
                .snapshot
                .read()
                .map_err(|_| invalid())?
                .labels
                .is_empty()
            {
                return Ok((labels, None));
            }
            return Err(invalid());
        }
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || meta.len() > 16 * 1024 * 1024 {
            return Err(invalid());
        }
        #[derive(serde::Deserialize)]
        struct Inline {
            proxies: Vec<Value>,
        }
        // Do not include YAML errors (which may contain source text) in any error.
        let data: Inline = serde_yaml::from_slice(&fs::read(path)?).map_err(|_| invalid())?;
        let active = live_nodes(path)?;
        let mut names = HashSet::new();
        for row in data.proxies {
            let Some((id, name)) = identify(&row) else {
                continue;
            };
            if active.as_ref().is_some_and(|set| !set.contains(name)) {
                continue;
            }
            if !names.insert(name.to_owned()) || labels.len() >= 4096 {
                return Err(invalid());
            }
            labels.push((id.clone(), name.to_owned()));
            if key == Some(&id) {
                route = Some(Route::Managed {
                    core: executable().ok_or_else(invalid)?,
                    proxy: row,
                });
            }
        }
        Ok((labels, route))
    }

    pub fn resolve(&self, key: &str) -> io::Result<Route> {
        let snapshot = self.snapshot.read().map_err(|_| invalid())?;
        if let Some(route) = self.subscribed_route(&snapshot, key)? {
            return Ok(route);
        }
        let expected = snapshot
            .labels
            .iter()
            .find(|(id, _)| id == key)
            .cloned()
            .ok_or_else(invalid)?;
        drop(snapshot);
        let (labels, route) = self.read(Some(key))?;
        if !labels.contains(&expected) {
            return Err(invalid());
        }
        route.ok_or_else(invalid)
    }
}

impl NodeCatalog for Directory {
    fn refresh(&self) -> Result<Labels, Error> {
        Ok(self.sync(SubscriptionAction::Check)?.nodes)
    }
    fn sync(&self, action: SubscriptionAction) -> Result<NodeReport, Error> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| ErrorKind::Internal)?
            .as_secs();
        self.sync_at(action, now, subscription::download)
    }
    fn keys(&self) -> Result<Vec<String>, Error> {
        Ok(self
            .snapshot
            .read()
            .map_err(|_| ErrorKind::Internal)?
            .labels
            .iter()
            .map(|(id, _)| id.clone())
            .collect())
    }
}

fn identify(row: &Value) -> Option<(String, &str)> {
    let name = row["name"].as_str()?;
    let kind = row["type"].as_str()?;
    let server = row["server"].as_str()?;
    let port = row["port"]
        .as_u64()
        .or_else(|| row["port"].as_str()?.parse().ok())?;
    if name.trim().is_empty()
        || name.len() > 512
        || name.chars().any(char::is_control)
        || server.is_empty()
        || !(1..=65535).contains(&port)
        || !matches!(
            kind,
            "vmess"
                | "vless"
                | "ss"
                | "ssr"
                | "trojan"
                | "hysteria"
                | "hysteria2"
                | "tuic"
                | "http"
                | "socks5"
                | "anytls"
                | "snell"
                | "mieru"
                | "wireguard"
        )
        || ["dialer-proxy", "interface-name", "routing-mark"]
            .iter()
            .any(|k| row.get(k).is_some())
    {
        return None;
    }
    let tuple = serde_json::to_vec(&(name, kind, server, port)).ok()?;
    let hash = digest(&SHA256, &tuple);
    let suffix: String = hash.as_ref()[..16]
        .iter()
        .map(|n| format!("{n:02x}"))
        .collect();
    Some((format!("verge-{suffix}"), name))
}

#[cfg(unix)]
fn live_nodes(path: &Path) -> io::Result<Option<HashSet<String>>> {
    use std::{
        os::unix::fs::FileTypeExt,
        process::{Command, Stdio},
    };
    let endpoint = path.with_file_name("verge-mihomo.sock");
    if !endpoint.try_exists()? {
        return Ok(None);
    }
    if !endpoint.symlink_metadata()?.file_type().is_socket() {
        return Err(invalid());
    }
    let response = Command::new("/usr/bin/curl")
        .env_clear()
        .args([
            "--disable",
            "--noproxy",
            "*",
            "--silent",
            "--fail",
            "--max-time",
            "1",
            "--max-filesize",
            "8388608",
            "--unix-socket",
        ])
        .arg(endpoint)
        .arg("http://localhost/proxies")
        .stderr(Stdio::null())
        .output()?;
    if !response.status.success() {
        return Err(invalid());
    }
    let body: Value = serde_json::from_slice(&response.stdout).map_err(|_| invalid())?;
    Ok(Some(
        body["proxies"]
            .as_object()
            .ok_or_else(invalid)?
            .iter()
            .filter(|(_, item)| item.get("all").is_none())
            .map(|(name, _)| name.clone())
            .collect(),
    ))
}

#[cfg(not(unix))]
fn live_nodes(_: &Path) -> io::Result<Option<HashSet<String>>> {
    Ok(None)
}

#[cfg(test)]
mod tests;
