//! OAuth, origin-pinned transport and installation-local settings.
mod oauth;

use browser_lifecycle::infra::{Controller, Failure, Identity, Session};
use infra_view::Link;
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
    thread::JoinHandle,
};
use uuid::Uuid;

/// The existing development gateway on this machine. Compare before URL
/// parsing so aliases, normalized port numbers and trailing slashes never match.
pub(crate) const LOCAL_GATEWAY: &str = "http://127.0.0.1:18000";

pub struct Platform {
    pub controller: Controller,
    pub origin: String,
    pub checksum: String,
    pub bridge_dir: Option<PathBuf>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct InstalledInfra {
    origin: String,
    cookiebridge_dir: PathBuf,
    cookiebridge_sha256: String,
}

impl InstalledInfra {
    // The data root is private. Only an explicit installation can opt in.
    // Never trust an origin or digest supplied by the extension itself.
    fn read(root: &Path) -> io::Result<Option<Self>> {
        let path = root.join("infra.json");
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid infra.json");
        match path.symlink_metadata() {
            Ok(m) if m.is_file() && m.len() <= 16384 => {}
            Ok(_) => return Err(invalid()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        }
        let pin: Self = serde_json::from_slice(&fs::read(path)?).map_err(|_| invalid())?;
        if !valid_origin(&pin.origin)
            || !pin.cookiebridge_dir.is_absolute()
            || pin.cookiebridge_sha256.len() != 64
            || !pin
                .cookiebridge_sha256
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        {
            return Err(invalid());
        }
        Ok(Some(pin))
    }
}

pub struct Runtime {
    pub platform: std::sync::Arc<Platform>,
    handle: JoinHandle<()>,
}

fn uuid_file(path: &Path) -> io::Result<String> {
    match fs::File::create_new(path) {
        Ok(mut file) => {
            let id = Uuid::new_v4().to_string();
            file.write_all(id.as_bytes())?;
            file.sync_all()?;
            Ok(id)
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let meta = path.symlink_metadata()?;
            if !meta.is_file() || meta.len() != 36 {
                return Err(io::Error::other("invalid desktop installation"));
            }
            Uuid::parse_str(&fs::read_to_string(path)?)
                .map(|id| id.to_string())
                .map_err(io::Error::other)
        }
        Err(e) => Err(e),
    }
}

impl Runtime {
    pub fn start(root: &Path) -> io::Result<Option<Self>> {
        let (origin, checksum, bridge_dir) =
            if let Some(origin) = env::var_os("DESKTOP_INFRA_ORIGIN") {
                let origin = origin
                    .into_string()
                    .ok()
                    .filter(|s| valid_origin(s))
                    .ok_or_else(|| io::Error::other("invalid DESKTOP_INFRA_ORIGIN"))?;
                (
                    origin,
                    env::var("MEDIA_DESKTOP_COOKIEBRIDGE_SHA256").unwrap_or_default(),
                    None,
                )
            } else if let Some(pin) = InstalledInfra::read(root)? {
                (
                    pin.origin,
                    pin.cookiebridge_sha256,
                    Some(pin.cookiebridge_dir),
                )
            } else {
                return Ok(None);
            };
        let installation = uuid_file(&root.join("infra-installation"))?;
        let (controller, handle) = Controller::start(
            origin.clone(),
            Api {
                origin: origin.clone(),
                installation,
            },
        )?;
        Ok(Some(Self {
            platform: std::sync::Arc::new(Platform {
                controller,
                origin,
                checksum,
                bridge_dir,
            }),
            handle,
        }))
    }

    pub fn stop(self) {
        self.platform.controller.shutdown();
        let _ = self.handle.join();
    }
}

pub(crate) fn valid_origin(s: &str) -> bool {
    if s == LOCAL_GATEWAY {
        return true;
    }
    let Ok(url) = url::Url::parse(s) else {
        return false;
    };
    url.scheme() == "https"
        && url.origin().ascii_serialization() == s
        && url.port() != Some(0)
        && url.host_str().is_some_and(|h| {
            h.contains('.')
                && h.split('.').all(|label| {
                    !label.is_empty()
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
        })
}

impl Platform {
    // Keep this association after logout/unbind. Removing a binding does not
    // remove the original user's cookies from the Chrome data directory.
    pub fn check_owner(&self, dir: &Path, claim: bool) -> io::Result<Option<String>> {
        let Some(owner) = self.controller.owner() else {
            return Ok(None);
        };
        check_marker(dir, &self.origin, &owner, claim)?;
        Ok(Some(owner))
    }
}

fn check_marker(dir: &Path, origin: &str, owner: &str, claim: bool) -> io::Result<()> {
    let path = dir.join(".media-infra-owner");
    let expected = ring::digest::digest(
        &ring::digest::SHA256,
        format!("{origin}\0{owner}").as_bytes(),
    );
    match path.symlink_metadata() {
        Ok(m) if m.is_file() && m.len() == 32 && fs::read(&path)? == expected.as_ref() => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if claim {
                let mut file = fs::File::create_new(&path)?;
                file.write_all(expected.as_ref())?;
                file.sync_all()?;
            }
            Ok(())
        }
        _ => Err(io::Error::other("profile belongs to another account")),
    }
}

struct Api {
    origin: String,
    installation: String,
}

fn field(data: &Value, k: &str) -> Result<String, Failure> {
    data[k]
        .as_str()
        .filter(|v| !v.is_empty() && v.len() <= 2048 && !v.chars().any(char::is_control))
        .map(String::from)
        .ok_or(Failure::Rejected)
}

impl Api {
    fn post(&self, method: &str, token: Option<&str>, body: Value) -> Result<Value, Failure> {
        // All secrets travel over stdin. Ignore .curlrc, proxies and redirections.
        #[cfg(windows)]
        let program = crate::browsers::system_tool("curl.exe").map_err(|_| Failure::Offline)?;
        #[cfg(not(windows))]
        let program = "/usr/bin/curl";
        let mut cmd = Command::new(program);
        cmd.env_clear().arg("--disable");
        let protocol = if self.origin == LOCAL_GATEWAY {
            "=http"
        } else {
            if let Some(ca) = env::var_os("CURL_CA_BUNDLE") {
                cmd.arg("--cacert").arg(ca);
            }
            "=https"
        };
        let mut input = String::new();
        if let Some(t) = token {
            if !t
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))
            {
                return Err(Failure::Rejected);
            }
            input.push_str(&format!("header = \"Authorization: Bearer {t}\"\n"));
        }
        input.push_str(&format!("data-binary = {}\n", json!(body.to_string())));
        let mut child = cmd
            .args([
                "--silent",
                "--noproxy",
                "*",
                "--proto",
                protocol,
                "--no-location",
                "--max-redirs",
                "0",
                "--connect-timeout",
                "2",
                "--max-time",
                "5",
                "--max-filesize",
                "65536",
                "--write-out",
                "\n%{http_code}",
                "--header",
                "Content-Type: application/json",
                "--config",
                "-",
                "--url",
                &format!("{}/api/desktop/{method}", self.origin),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Failure::Offline)?;
        let sent = child
            .stdin
            .take()
            .is_some_and(|mut s| s.write_all(input.as_bytes()).is_ok());
        let reply = child.wait_with_output().map_err(|_| Failure::Offline)?;
        if !sent || !reply.status.success() {
            return Err(Failure::Offline);
        }
        let Some(data) = reply.stdout.strip_suffix(b"\n200") else {
            return Err(if reply.stdout.ends_with(b"\n401") {
                Failure::Unauthorized
            } else if reply.stdout.iter().rev().nth(2) == Some(&b'5') {
                Failure::Offline
            } else {
                Failure::Rejected
            });
        };
        serde_json::from_slice(data).map_err(|_| Failure::Rejected)
    }

    fn expect_status(
        &self,
        method: &str,
        token: &str,
        body: Value,
        expected: &str,
    ) -> Result<(), Failure> {
        (self.post(method, Some(token), body)?["status"] == expected)
            .then_some(())
            .ok_or(Failure::Rejected)
    }
}

impl Identity for Api {
    fn login(&self, cancel: &AtomicBool) -> Result<Session, Failure> {
        self.authorize(cancel)
    }
    fn logout(&self, token: &str) -> Result<(), Failure> {
        self.expect_status("logout", token, json!({}), "revoked")
    }
    fn launch(&self, token: &str, id: &str, name: &str, run: &str) -> Result<String, Failure> {
        let run = Uuid::parse_str(run)
            .map_err(|_| Failure::Rejected)?
            .to_string();
        let body = json!({
            "installation_id":self.installation,
            "run_id":run,
            "profile_id":id,
            "profile_name":name,
        });
        let reply = self.post("launch", Some(token), body)?;
        if reply["status"] != "waiting" {
            return Err(Failure::Rejected);
        }
        field(&reply, "launch_id")
    }
    fn status(&self, token: &str, launch: &str) -> Result<Link, Failure> {
        let value = self.post("status", Some(token), json!({"launch_id":launch}))?;
        match value["status"].as_str() {
            Some("waiting") => Ok(Link::Waiting),
            Some("pending") => Ok(Link::Pending {
                request: field(&value, "request_id")?,
                code: field(&value, "pair_code")?,
            }),
            Some("connected") => Ok(Link::Connected),
            _ => Err(Failure::Rejected),
        }
    }
    fn approve(&self, token: &str, launch: &str, request: &str, code: &str) -> Result<(), Failure> {
        self.expect_status(
            "approve",
            token,
            json!({"launch_id":launch,"request_id":request,"pair_code":code}),
            "approved",
        )
    }
    fn close(&self, token: &str, launch: &str, unbind: bool) -> Result<(), Failure> {
        self.expect_status(
            if unbind { "unbind" } else { "close" },
            token,
            json!({"launch_id":launch}),
            "closed",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_infra_requires_a_complete_trusted_pin() -> crate::AppResult {
        let root = tempfile::tempdir()?;
        let path = root.path().join("infra.json");
        assert!(InstalledInfra::read(root.path())?.is_none());
        let settings = json!({
            "origin": LOCAL_GATEWAY, "cookiebridge_dir": root.path().join("cookiebridge"),
            "cookiebridge_sha256": "a".repeat(64),
        });
        fs::write(&path, settings.to_string())?;
        let pin = InstalledInfra::read(root.path())?.ok_or("missing settings")?;
        assert_eq!(pin.origin, LOCAL_GATEWAY);
        assert_eq!(pin.cookiebridge_dir, root.path().join("cookiebridge"));
        for (key, value) in [
            ("origin", "http://localhost:18000"),
            ("cookiebridge_dir", "relative/path"),
            ("cookiebridge_sha256", "unspecified"),
            ("token", "unexpected"),
        ] {
            let mut bad = settings.clone();
            bad[key] = json!(value);
            fs::write(&path, bad.to_string())?;
            assert!(InstalledInfra::read(root.path()).is_err());
        }
        Ok(())
    }

    #[test]
    fn origin_and_installation_are_pinned_to_one_private_root() -> io::Result<()> {
        assert!(valid_origin(LOCAL_GATEWAY));
        assert!(valid_origin("https://127.0.0.1:8443"));
        assert!(valid_origin("https://infra.example"));
        for url in [
            "http://infra.example",
            "http://localhost:18000",
            "http://127.0.0.1:18001",
            "http://127.0.0.1:018000",
            "http://127.1:18000",
            "http://127.0.0.1:18000/",
            "http://127.0.0.1:18000@infra.example",
            "http://127.0.0.1:18000#test",
            "http://127.0.0.1:18000?x",
            "https://user@infra.example",
            "https://infra.example/",
            "https://infra.example:443",
            "https://infra.example#test",
            "https://*.example",
            "https://127.1",
        ] {
            assert!(!valid_origin(url));
        }
        let a = tempfile::tempdir()?;
        let b = tempfile::tempdir()?;
        let one = uuid_file(&a.path().join("installation"))?;
        assert_eq!(one, uuid_file(&a.path().join("installation"))?);
        assert_ne!(one, uuid_file(&b.path().join("installation"))?);
        check_marker(a.path(), "https://infra.example", "p", true)?;
        check_marker(a.path(), "https://infra.example", "p", true)?;
        assert!(check_marker(a.path(), "https://infra.example", "q", false).is_err());
        assert!(check_marker(a.path(), "https://other.example", "p", false).is_err());
        check_marker(b.path(), "https://infra.example", "q", true)
    }
}
