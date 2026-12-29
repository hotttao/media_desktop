//! Chrome DevTools Protocol over inherited descriptors. No debugging TCP port.
use super::{engine::Engine, extension::Bundle, site::Site};
use browser_lifecycle::ExtensionState;
use profile_service::Profile;
use serde_json::{Value, json};
use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    net::SocketAddr,
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

pub(super) struct Chrome {
    pub(super) route: Option<super::proxy::Active>,
    child: Child,
    writer: ChildStdin,
    replies: Receiver<Value>,
    sequence: u64,
    bundle: Option<Bundle>,
    extension: ExtensionState,
}

const LIMIT: u64 = 4 * 1024 * 1024;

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

#[cfg(not(windows))]
fn pipe_command(launch: &Command) -> io::Result<Command> {
    // Only static descriptor redirections are shell syntax.
    let mut cmd = Command::new("/bin/sh");
    cmd.args([
        "-c",
        r#"exec "$@" 3<&0 4>&1 </dev/null >/dev/null"#,
        "media-desktop",
    ])
    .arg(launch.get_program())
    .args(launch.get_args());
    Ok(cmd)
}

#[cfg(any(windows, test))]
fn windows_arguments(launch: &Command) -> io::Result<String> {
    // Our arguments are fixed flags, file paths and known HTTPS destinations.
    // A quoted argument may not contain quotes or an escaping final backslash.
    let args = launch
        .get_args()
        .map(|value| {
            let text = value
                .to_str()
                .filter(|s| !s.contains(['"', '\n', '\r']) && !s.ends_with('\\'))
                .ok_or_else(|| io::Error::other("invalid browser argument"))?;
            Ok(format!("\"{text}\""))
        })
        .collect::<io::Result<Vec<_>>>()?;
    Ok(args.join(" "))
}

#[cfg(windows)]
fn pipe_command(launch: &Command) -> io::Result<Command> {
    use std::os::windows::process::CommandExt;
    let powershell = super::system_tool(r"WindowsPowerShell\v1.0\powershell.exe")?;
    let mut cmd = Command::new(powershell);
    cmd.creation_flags(0x08000000) // CREATE_NO_WINDOW
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("pipe_windows.ps1"),
        ])
        .env("DESKTOP_BROWSER_PROGRAM", launch.get_program())
        .env("DESKTOP_BROWSER_ARGUMENTS", windows_arguments(launch)?);
    Ok(cmd)
}

#[test]
fn windows_paths_are_data_and_never_injected_into_script() -> io::Result<()> {
    let mut launch = Command::new("chrome.exe");
    launch.args([r"--user-data-dir=C:\本机 文件夹\A & B", "about:blank"]);
    assert_eq!(
        windows_arguments(&launch)?,
        r#""--user-data-dir=C:\本机 文件夹\A & B" "about:blank""#
    );
    launch.arg("\"");
    assert!(windows_arguments(&launch).is_err());
    Ok(())
}

// Chromium applies the last matching rule. Keep implicit loopback bypass
// disabled, except for the pinned gateway of a registered local extension.
fn proxy_bypass(origin: Option<&str>, registered: bool) -> String {
    let mut rules = String::from("--proxy-bypass-list=<-loopback>");
    if registered && origin == Some(crate::infra::LOCAL_GATEWAY) {
        rules.push(';');
        rules.push_str(crate::infra::LOCAL_GATEWAY);
    }
    rules
}

#[test]
fn only_registered_local_bridge_bypasses_the_proxy() {
    let local = Some(crate::infra::LOCAL_GATEWAY);
    assert_eq!(
        proxy_bypass(local, true),
        "--proxy-bypass-list=<-loopback>;http://127.0.0.1:18000"
    );
    for (origin, registered) in [
        (local, false),
        (None, true),
        (Some("https://infra.example"), true),
        (Some("http://localhost:18000"), true),
        (Some("http://127.0.0.1:18084"), true),
    ] {
        assert_eq!(
            proxy_bypass(origin, registered),
            "--proxy-bypass-list=<-loopback>"
        );
    }
}

impl Chrome {
    pub fn launch(
        dir: &Path,
        proxy: Option<SocketAddr>,
        url: &str,
        profile: &Profile,
        infra: Option<&crate::infra::Platform>,
        service: &profile_service::ProfileService,
    ) -> io::Result<Self> {
        let source = infra
            .and_then(|platform| platform.bridge_dir.clone())
            .or_else(|| env::var_os("MEDIA_DESKTOP_COOKIEBRIDGE_DIR").map(std::path::PathBuf::from))
            .or_else(|| Some(env::current_exe().ok()?.parent()?.join("cookiebridge")));
        Self::launch_with_source(
            dir,
            proxy,
            url,
            profile,
            source.as_deref(),
            infra,
            Some(service),
        )
    }

    pub(super) fn launch_with_source(
        dir: &Path,
        proxy: Option<SocketAddr>,
        url: &str,
        profile: &Profile,
        source: Option<&Path>,
        infra: Option<&crate::infra::Platform>,
        service: Option<&profile_service::ProfileService>,
    ) -> io::Result<Self> {
        let engine = Engine::select(dir)?;
        let bundle = profile.extensions.enabled().then(|| {
            Bundle::prepare(
                dir,
                &profile.display_name,
                profile.extensions,
                engine.chromium,
                source,
                infra.map(|i| (i, profile)),
            )
        });
        if let Some(infra) = infra {
            infra.check_owner(dir, false)?;
        }
        let extension = if bundle.is_some() {
            ExtensionState::Pending
        } else {
            ExtensionState::Off
        };
        let mut dir_flag = std::ffi::OsString::from("--user-data-dir=");
        dir_flag.push(dir);
        let mut launch = Command::new(&engine.program);
        launch.arg(dir_flag).args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-mode",
            "--disable-background-networking",
            "--disable-sync",
            "--remote-debugging-pipe",
        ]);
        if let Some(flag) = bundle.as_ref().and_then(Bundle::flag) {
            launch.arg(flag);
        }
        match proxy {
            Some(address) => {
                launch
                    .arg(format!("--proxy-server=http://{address}"))
                    .arg(proxy_bypass(
                        infra.map(|platform| platform.origin.as_str()),
                        bundle.as_ref().is_some_and(Bundle::registered_bridge),
                    ))
                    .args([
                        "--disable-quic",
                        "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
                    ]);
            }
            None => {
                launch.arg("--no-proxy-server");
            }
        }
        launch.arg(url);
        let mut cmd = pipe_command(&launch)?;
        for (key, _) in env::vars_os() {
            if key
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("MEDIA_")
                || key.eq_ignore_ascii_case("CATALOG_WORKER_TOKEN")
            {
                cmd.env_remove(key);
            }
        }
        // Registration may have waited for HTTPS after the driver's first
        // revision check. Dropping an obsolete bundle also closes its launch.
        if let Some(service) = service
            && !service
                .get(&profile.profile_id)
                .is_ok_and(|current| current == *profile)
        {
            return Err(io::Error::other("browser launch superseded"));
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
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
            route: None,
            writer,
            replies,
            sequence: 0,
            extension,
            bundle,
        })
    }

    pub fn exited(&mut self) -> bool {
        if self.route.as_mut().is_some_and(|r| !r.alive()) {
            // Never switch to a different proxy after losing an owned listener.
            self.route.take();
            if !matches!(self.child.try_wait(), Ok(Some(_))) {
                let _ = self.call("Browser.close", json!({}), None, Duration::from_secs(1));
            }
        }
        let exited = matches!(self.child.try_wait(), Ok(Some(_)));
        if exited {
            // End the platform launch even if a lingering profile lock delays release.
            self.bundle.take();
        }
        exited
    }
    pub fn extension_state(&self) -> ExtensionState {
        self.extension
    }
    pub fn ready(&mut self) -> bool {
        let ready = self
            .call(
                "Browser.getVersion",
                json!({}),
                None,
                Duration::from_secs(12),
            )
            .is_some_and(|v| v["product"].is_string())
            && !self.exited();
        if ready && let Some(mut bundle) = self.bundle.take() {
            self.extension = bundle.verify(self);
            self.bundle = Some(bundle);
        }
        ready && !self.exited()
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

    pub(super) fn call(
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
