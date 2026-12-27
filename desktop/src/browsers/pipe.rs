//! Chrome DevTools Protocol over inherited descriptors. No debugging TCP port.
use super::site::Site;
use serde_json::{Value, json};
use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

pub(super) struct Chrome {
    child: Child,
    writer: ChildStdin,
    replies: Receiver<Value>,
    sequence: u64,
}

const LIMIT: u64 = 4 * 1024 * 1024;

fn executable() -> io::Result<PathBuf> {
    let path = env::var_os("MEDIA_DESKTOP_CHROME")
        .map(PathBuf::from)
        .or_else(|| {
            [
                "/usr/bin/google-chrome",
                "/usr/bin/google-chrome-stable",
                "/usr/bin/chromium",
                "/usr/bin/chromium-browser",
            ]
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
        })
        .filter(|p| p.is_absolute() && p.is_file());
    path.ok_or_else(|| io::Error::other("Chrome not installed"))
}

fn read_replies(reader: impl Read, replies: mpsc::SyncSender<Value>) {
    let mut stream = BufReader::new(reader);
    loop {
        let mut bytes = Vec::new();
        if stream
            .by_ref()
            .take(LIMIT)
            .read_until(0, &mut bytes)
            .is_err()
            || bytes.pop() != Some(0)
        {
            break;
        }
        let Ok(reply) = serde_json::from_slice::<Value>(&bytes) else {
            break;
        };
        if reply.get("id").is_some() && replies.send(reply).is_err() {
            break;
        }
    }
}

impl Chrome {
    pub fn launch(dir: &Path, proxy: Option<SocketAddr>, url: &str) -> io::Result<Self> {
        let mut dir_flag = std::ffi::OsString::from("--user-data-dir=");
        dir_flag.push(dir);
        // Only the static descriptor redirections are interpreted by /bin/sh.
        // Executable and browser arguments are separate literal argv entries.
        let mut cmd = Command::new("/bin/sh");
        cmd.args([
            "-c",
            r#"exec "$@" 3<&0 4>&1 </dev/null >/dev/null"#,
            "media-desktop",
        ])
        .arg(executable()?)
        .arg(dir_flag)
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-mode",
            "--disable-background-networking",
            "--disable-sync",
            "--remote-debugging-pipe",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        for (key, _) in env::vars_os() {
            if key.to_string_lossy().starts_with("MEDIA_") || key == "CATALOG_WORKER_TOKEN" {
                cmd.env_remove(key);
            }
        }
        match proxy {
            Some(address) => {
                cmd.arg(format!("--proxy-server=http://{address}")).args([
                    "--proxy-bypass-list=<-loopback>",
                    "--disable-quic",
                    "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
                ]);
            }
            None => {
                cmd.arg("--no-proxy-server");
            }
        }
        let mut child = cmd.arg(url).spawn()?;
        let reader = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("missing Chrome reply pipe"))?;
        let writer = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("missing Chrome command pipe"))?;
        let (tx, replies) = mpsc::sync_channel(16);
        thread::Builder::new()
            .name("chrome-replies".into())
            .spawn(move || read_replies(reader, tx))?;
        Ok(Self {
            child,
            writer,
            replies,
            sequence: 0,
        })
    }

    pub fn exited(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }
    pub fn ready(&mut self) -> bool {
        self.call(
            "Browser.getVersion",
            json!({}),
            None,
            Duration::from_secs(12),
        )
        .is_some_and(|v| v["product"].is_string())
            && !self.exited()
    }

    pub fn close(&mut self) {
        if self.exited() {
            return;
        }
        let _ = self.call("Browser.close", json!({}), None, Duration::from_secs(2));
        let end = Instant::now() + Duration::from_secs(4);
        while !self.exited() && Instant::now() < end {
            thread::sleep(Duration::from_millis(50));
        }
    }

    pub(super) fn request(
        &mut self,
        method: &str,
        params: Value,
        session: Option<&str>,
    ) -> Option<Value> {
        self.call(method, params, session, Duration::from_millis(900))
    }

    fn call(
        &mut self,
        method: &str,
        params: Value,
        session: Option<&str>,
        limit: Duration,
    ) -> Option<Value> {
        self.sequence = self.sequence.checked_add(1)?;
        let id = self.sequence;
        let mut frame = json!({"id":id,"method":method,"params":params});
        if let Some(sid) = session {
            frame["sessionId"] = json!(sid)
        }
        let mut bytes = serde_json::to_vec(&frame).ok()?;
        bytes.push(0);
        self.writer.write_all(&bytes).ok()?;
        let end = Instant::now() + limit;
        while let Ok(reply) = self
            .replies
            .recv_timeout(end.checked_duration_since(Instant::now())?)
        {
            if reply["id"] == id {
                return reply.get("result").cloned();
            }
        }
        None
    }

    pub fn pages(&mut self, site: Site) -> Option<Vec<String>> {
        let list = self.request("Target.getTargets", json!({}), None)?;
        Some(
            list["targetInfos"]
                .as_array()?
                .iter()
                .filter(|t| {
                    t["type"] == "page" && t["url"].as_str().is_some_and(|url| site.contains(url))
                })
                .filter_map(|t| t["targetId"].as_str().map(String::from))
                .collect(),
        )
    }

    pub fn open(&mut self, site: Site) -> bool {
        let Some(pages) = self.pages(site) else {
            return false;
        };
        if let Some(id) = pages.first() {
            self.request("Target.activateTarget", json!({"targetId":id}), None)
                .is_some()
        } else {
            self.request("Target.createTarget", json!({"url":site.url()}), None)
                .is_some()
        }
    }
}
