//! Optional managed-browser downloads. Only the active local Verge profile
//! supplies a URL. The scheduler persists a fingerprint and a cadence, never
//! the URL, returned document, provider metadata or upstream credentials.
use super::{Directory, Labels, Route, executable, identify, invalid};
use profile_service::{Error, ErrorKind, NodeReport, SubscriptionAction as Action};
use ring::digest::{SHA256, digest};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
};

const MAX: usize = 8 * 1024 * 1024;
const PREF: &str = "clash-update.json";

#[derive(Default)]
pub(super) struct Snapshot {
    pub labels: Labels,
    cache: Cache,
}

#[derive(Default, Clone)]
struct Cache {
    source: String,
    last_attempt: Option<u64>,
    updated: u64,
    failed: bool,
    nodes: Option<Arc<Download>>,
}
struct Download {
    labels: Labels,
    routes: HashMap<String, Value>,
}

#[derive(Deserialize, serde::Serialize)]
struct Preference {
    source: String,
    minutes: u32,
}

struct Source {
    id: String,
    url: String,
}

impl Source {
    fn load(path: &Path) -> Option<Self> {
        #[derive(Deserialize)]
        struct Profiles {
            current: String,
            items: Vec<Item>,
        }
        #[derive(Deserialize)]
        struct Item {
            uid: String,
            r#type: Option<String>,
            url: Option<String>,
        }
        if !path.is_absolute() || path.file_name()? != "clash-verge.yaml" {
            return None;
        }
        let path = path.with_file_name("profiles.yaml");
        let m = path.symlink_metadata().ok()?;
        if !m.is_file() || m.len() > MAX as u64 {
            return None;
        }
        let config: Profiles = serde_yaml::from_slice(&fs::read(path).ok()?).ok()?;
        let item = config.items.into_iter().find(|p| p.uid == config.current)?;
        if item.r#type.as_deref() != Some("remote") {
            return None;
        }
        let url = item.url?;
        let authority = url
            .strip_prefix("https://")?
            .split(['/', '?', '#'])
            .next()?;
        if authority.is_empty()
            || authority.contains('@')
            || url.len() > 8192
            || url
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\\'))
        {
            return None;
        }
        let hash = digest(&SHA256, format!("{}\n{}", item.uid, url).as_bytes());
        let id = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        Some(Self { id, url })
    }
}

fn preference(root: &Path, source: &str) -> u32 {
    let path = root.join(PREF);
    if !path
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() < 1024)
    {
        return 0;
    }
    match fs::read(path)
        .ok()
        .and_then(|v| serde_json::from_slice::<Preference>(&v).ok())
    {
        Some(p) if p.source == source && matches!(p.minutes, 60 | 360 | 1440) => p.minutes,
        _ => 0,
    }
}
fn save(root: &Path, source: &str, minutes: u32) -> io::Result<()> {
    let tmp = root.join(format!(".clash-{}", uuid::Uuid::new_v4().simple()));
    let bytes = serde_json::to_vec(&Preference {
        source: source.to_owned(),
        minutes,
    })?;
    let mut file = fs::File::create_new(&tmp)?;
    let result = file.write_all(&bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(error) = result.and_then(|_| fs::rename(&tmp, root.join(PREF))) {
        let _ = fs::remove_file(tmp);
        return Err(error);
    }
    Ok(())
}

// Use curl's stdin config, so the process list never contains the secret URL.
// No shell, cookies, curlrc, proxy environment, insecure TLS or redirects.
pub(super) fn download(url: &str) -> io::Result<Vec<u8>> {
    #[cfg(windows)]
    let mut cmd = Command::new(crate::browsers::system_tool("curl.exe")?);
    #[cfg(not(windows))]
    let mut cmd = Command::new("/usr/bin/curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .env_clear()
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--noproxy",
            "*",
            "--globoff",
            "--proto",
            "=https",
            "--connect-timeout",
            "6",
            "--max-time",
            "15",
            "--max-filesize",
            "8388608",
            "--user-agent",
            "Clash/MediaDesktop",
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let output = (|| {
        writeln!(child.stdin.take().ok_or_else(invalid)?, "url = \"{url}\"")?;
        let mut data = Vec::new();
        child
            .stdout
            .take()
            .ok_or_else(invalid)?
            .take((MAX + 1) as u64)
            .read_to_end(&mut data)?;
        if data.len() > MAX || data.is_empty() {
            return Err(invalid());
        }
        Ok(data)
    })();
    if output.is_err() {
        let _ = child.kill();
    }
    if !child.wait()?.success() {
        return Err(invalid());
    }
    output
}

fn parse(bytes: &[u8]) -> io::Result<Download> {
    #[derive(Deserialize)]
    struct Document {
        proxies: Vec<Value>,
    }
    if bytes.len() > MAX {
        return Err(invalid());
    }
    let doc: Document = serde_yaml::from_slice(bytes).map_err(|_| invalid())?;
    let mut labels = Vec::new();
    let mut names = HashSet::new();
    let mut routes = HashMap::new();
    for row in doc.proxies {
        let Some((id, name)) = identify(&row) else {
            continue;
        };
        if !names.insert(name.to_owned()) || labels.len() >= 4096 {
            return Err(invalid());
        }
        labels.push((id.clone(), name.to_owned()));
        routes.insert(id, row);
    }
    if routes.is_empty() {
        return Err(invalid());
    }
    Ok(Download { labels, routes })
}

impl Directory {
    fn current_source(&self) -> Option<Source> {
        if self.manual().ok()? {
            return None;
        }
        Source::load(self.source.as_deref()?)
    }
    pub(super) fn sync_at(
        &self,
        action: Action,
        now: u64,
        fetch: impl FnOnce(&str) -> io::Result<Vec<u8>>,
    ) -> Result<NodeReport, Error> {
        let _gate = self
            .refreshing
            .try_lock()
            .map_err(|_| ErrorKind::Unavailable)?;
        let mut report = NodeReport::default();
        let mut cache = Cache::default();
        if let Some(source) = self.current_source() {
            report.subscription_available = true;
            let minutes = match action {
                Action::Check | Action::Now => preference(&self.root, &source.id),
                Action::Disable => 0,
                Action::Hourly => 60,
                Action::SixHours => 360,
                Action::Daily => 1440,
            };
            if !matches!(action, Action::Check | Action::Now) {
                save(&self.root, &source.id, minutes).map_err(|_| ErrorKind::Unavailable)?;
            }
            report.interval_minutes = minutes;
            if minutes > 0 {
                cache = self
                    .snapshot
                    .read()
                    .map_err(|_| ErrorKind::Internal)?
                    .cache
                    .clone();
                if cache.source != source.id {
                    cache = Cache {
                        source: source.id.clone(),
                        ..Cache::default()
                    };
                }
                let wait = if cache.failed {
                    300
                } else {
                    u64::from(minutes) * 60
                };
                if action != Action::Check
                    || cache
                        .last_attempt
                        .is_none_or(|t| now < t || now - t >= wait)
                {
                    cache.last_attempt = Some(now);
                    match fetch(&source.url).and_then(|bytes| parse(&bytes)) {
                        Ok(data) => {
                            cache.nodes = Some(Arc::new(data));
                            cache.updated = now;
                            cache.failed = false;
                        }
                        Err(_) => cache.failed = true,
                    }
                    if self.current_source().is_none_or(|s| s.id != source.id)
                        || preference(&self.root, &source.id) != minutes
                    {
                        return Err(ErrorKind::Unavailable.into());
                    }
                }
                report.subscription_failed = cache.failed;
                report.updated_at = cache.updated;
            } else if action == Action::Now {
                return Err(ErrorKind::Precondition.into());
            }
        } else if action != Action::Check {
            return Err(ErrorKind::Precondition.into());
        }
        report.nodes = match &cache.nodes {
            Some(data) => data.labels.clone(),
            None => self.read(None).map_err(|_| ErrorKind::Unavailable)?.0,
        };
        *self.snapshot.write().map_err(|_| ErrorKind::Internal)? = Snapshot {
            labels: report.nodes.clone(),
            cache,
        };
        Ok(report)
    }

    pub(super) fn subscribed_route(
        &self,
        snapshot: &Snapshot,
        key: &str,
    ) -> io::Result<Option<Route>> {
        let Some(nodes) = &snapshot.cache.nodes else {
            return Ok(None);
        };
        if self
            .current_source()
            .is_none_or(|s| s.id != snapshot.cache.source)
            || preference(&self.root, &snapshot.cache.source) == 0
        {
            return Err(invalid());
        }
        let proxy = nodes.routes.get(key).ok_or_else(invalid)?.clone();
        Ok(Some(Route::Managed {
            core: executable().ok_or_else(invalid)?,
            proxy,
        }))
    }
}
