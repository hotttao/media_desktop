//! Two separate extensions; neither can claim the other's launch state.
mod bridge;

use base64::{Engine, engine::general_purpose::STANDARD};
use browser_lifecycle::ExtensionState;
use profile_service::Extensions;
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};
use std::{
    fs, io,
    path::Path,
    thread,
    time::{Duration, Instant},
};
// This directory is generated under the private, exclusively claimed profile.
// Only a successful create can yield ownership for cleanup.
struct LaunchDir(std::path::PathBuf);

impl LaunchDir {
    fn new(parent: &Path) -> io::Result<Self> {
        let path = parent.join(format!(
            ".media-extension-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for LaunchDir {
    fn drop(&mut self) {
        if fs::remove_dir_all(&self.0).is_err() {
            eprintln!("扩展临时目录清理失败");
        }
    }
}

use super::pipe::Chrome;

const ID: &str = "hnanmodghfbpofjkjhiobankdlpkiokj";
const VERSION: &str = "1.1.0";
const MANIFEST: &str = include_str!("../../extension/manifest.json");
const ASSETS: &[(&str, &[u8])] = &[
    (
        "background.js",
        include_bytes!("../../extension/background.js"),
    ),
    ("panel.html", include_bytes!("../../extension/panel.html")),
    ("muse.js", include_bytes!("../../extension/muse.js")),
    (
        "muse-page.js",
        include_bytes!("../../extension/muse-page.js"),
    ),
    (
        "muse-panel.js",
        include_bytes!("../../extension/muse-panel.js"),
    ),
    ("panel.js", include_bytes!("../../extension/panel.js")),
    ("panel.css", include_bytes!("../../extension/panel.css")),
    ("status.html", include_bytes!("../../extension/status.html")),
    ("status.js", include_bytes!("../../extension/status.js")),
    ("icon.png", include_bytes!("../../extension/icon.png")),
];

fn extension_id(manifest: &Value) -> io::Result<String> {
    let key = STANDARD
        .decode(manifest["key"].as_str().unwrap_or_default())
        .map_err(|_| io::Error::other("invalid extension key"))?;
    if key.is_empty() {
        return Err(io::Error::other("missing extension key"));
    }
    Ok(digest(&SHA256, &key).as_ref()[..16]
        .iter()
        .flat_map(|b| [b >> 4, b & 15])
        .map(|n| char::from(b'a' + n))
        .collect())
}

type Registration<'a> = (&'a crate::infra::Platform, &'a profile_service::Profile);
struct Package {
    launch: Option<browser_lifecycle::infra::Launch>,
    dir: LaunchDir,
    id: String,
    version: String,
    nonce: String,
    page: &'static str,
}

pub(super) struct Bundle {
    choice: Extensions,
    panel: Option<Package>,
    bridge: Option<Package>,
}

impl Bundle {
    pub fn prepare(
        dir: &Path,
        name: &str,
        choice: Extensions,
        supported: bool,
        source: Option<&Path>,
        registration: Option<Registration<'_>>,
    ) -> Self {
        let can_load = supported && dir.to_str().is_some_and(|s| !s.contains(','));
        let panel = if can_load && choice.side_panel {
            Package::panel(dir, name).ok()
        } else {
            None
        };
        let bridge = if can_load && choice.cookie_bridge {
            bridge::prepare(dir, source, registration).ok()
        } else {
            None
        };
        Self {
            choice,
            panel,
            bridge,
        }
    }

    pub fn registered_bridge(&self) -> bool {
        self.bridge.as_ref().is_some_and(|pkg| pkg.launch.is_some())
    }

    pub fn flag(&self) -> Option<String> {
        let paths = self
            .panel
            .iter()
            .chain(&self.bridge)
            .map(|p| p.dir.path().to_string_lossy())
            .collect::<Vec<_>>();
        (!paths.is_empty()).then(|| format!("--load-extension={}", paths.join(",")))
    }

    pub fn verify(&mut self, browser: &mut Chrome) -> ExtensionState {
        let p = self.panel.as_ref().is_some_and(|p| p.verify(browser));
        let b = self.bridge.as_ref().is_some_and(|p| p.verify(browser));
        if !b && let Some(package) = &mut self.bridge {
            package.launch.take();
        }
        self.state(p, b)
    }

    fn state(&self, panel: bool, bridge: bool) -> ExtensionState {
        match (panel, bridge) {
            (false, false) if !self.choice.enabled() => ExtensionState::Off,
            (true, false) if self.choice.cookie_bridge => ExtensionState::SidePanelOnly,
            (false, true) if self.choice.side_panel => ExtensionState::CookieBridgeOnly,
            (false, false) => ExtensionState::Unavailable,
            _ => ExtensionState::Ready,
        }
    }
}

impl Package {
    fn panel(parent: &Path, name: &str) -> io::Result<Self> {
        let dir = LaunchDir::new(parent)?;
        let nonce = uuid::Uuid::new_v4().simple().to_string();
        let settings = json!({"profileName":name, "nonce":nonce});
        for &(file, bytes) in ASSETS {
            fs::write(dir.path().join(file), bytes)?;
        }
        fs::write(dir.path().join("manifest.json"), MANIFEST)?;
        fs::write(
            dir.path().join("config.js"),
            format!("globalThis.MEDIA_DESKTOP = Object.freeze({settings});\n"),
        )?;
        Ok(Self {
            dir,
            launch: None,
            nonce,
            id: ID.into(),
            version: VERSION.into(),
            page: "status.html",
        })
    }

    fn accepts(&self, reply: &Value) -> bool {
        reply["id"] == self.id
            && reply["version"] == self.version
            && reply["nonce"] == self.nonce
            && (self.id != ID || reply["sidePanel"] == true)
    }

    // Browser.getVersion may succeed before the unpacked extension has been
    // registered. An early navigation can land on an error page indefinitely.
    // Retry with a new private target, never reload or inspect a site tab.
    fn verify(&self, browser: &mut Chrome) -> bool {
        let url = format!("chrome-extension://{}/{}", self.id, self.page);
        for _ in 0..3 {
            let Some(tab) = browser.request(
                "Target.createTarget",
                json!({"url":url,"background":true}),
                None,
            ) else {
                return false;
            };
            let Some(id) = tab["targetId"].as_str() else {
                return false;
            };
            let verified = self.check(browser, id, &url);
            let _ = browser.request("Target.closeTarget", json!({"targetId":id}), None);
            if let Some(result) = verified {
                return result;
            }
            thread::sleep(Duration::from_millis(80));
        }
        false
    }

    fn check(&self, browser: &mut Chrome, id: &str, url: &str) -> Option<bool> {
        let session = browser.request(
            "Target.attachToTarget",
            json!({"targetId":id,"flatten":true}),
            None,
        )?;
        let sid = session["sessionId"].as_str()?;
        let data = if self.id == ID {
            "globalThis.mediaProbe"
        } else {
            "({id:chrome.runtime.id,version:chrome.runtime.getManifest().version,nonce:document.title})"
        };
        let expression = format!(
            "location.href === '{url}' && document.readyState === 'complete' && globalThis.chrome?.runtime?.id && {data} || null"
        );
        let deadline = Instant::now() + Duration::from_millis(520);
        while Instant::now() < deadline {
            if let Some(probe) = browser.request(
                "Runtime.evaluate",
                json!({
                    "expression":expression,"returnByValue":true,"awaitPromise":true,"timeout":600
                }),
                Some(sid),
            ) {
                let reply = &probe["result"]["value"];
                if reply.is_object() {
                    return Some(self.accepts(reply));
                }
            }
            thread::sleep(Duration::from_millis(50));
        }
        None
    }
}

#[cfg(test)]
mod smoke;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_identity_and_permission_budget_are_fixed() -> crate::AppResult {
        let manifest: Value = serde_json::from_str(MANIFEST)?;
        assert_eq!(extension_id(&manifest)?, ID);
        assert_eq!(manifest["version"], VERSION);
        assert_eq!(
            manifest["permissions"],
            json!(["storage", "sidePanel", "scripting"])
        );
        assert_eq!(
            manifest["optional_host_permissions"],
            json!(["https://muse.ai/*"])
        );
        for k in [
            "host_permissions",
            "content_scripts",
            "externally_connectable",
            "web_accessible_resources",
        ] {
            assert!(manifest.get(k).is_none());
        }
        Ok(())
    }

    #[test]
    fn isolated_launch_and_proof_are_bound_to_each_package() -> crate::AppResult {
        let tmp = tempfile::tempdir()?;
        let src = bridge::fixture()?;
        let name = "A\";\n示例";
        let both = Extensions {
            side_panel: true,
            cookie_bridge: true,
        };
        let make = |choice, supported| {
            Bundle::prepare(tmp.path(), name, choice, supported, Some(src.path()), None)
        };
        assert!(make(both, false).flag().is_none());
        assert!(make(Extensions::default(), true).flag().is_none());
        let bundle = make(both, true);
        let panel = bundle.panel.as_ref().ok_or("panel")?;
        let other = bundle.bridge.as_ref().ok_or("bridge")?;
        assert_ne!(panel.id, other.id);
        assert_eq!(bundle.state(true, false), ExtensionState::SidePanelOnly);
        assert_eq!(bundle.state(false, true), ExtensionState::CookieBridgeOnly);
        assert_eq!(bundle.state(false, false), ExtensionState::Unavailable);
        assert!(bundle.flag().is_some_and(|f| f.contains(',')));
        let config = fs::read_to_string(panel.dir.path().join("config.js"))?;
        assert!(config.contains(&serde_json::to_string(name)?));
        let reply = json!({"id":ID,"version":VERSION,"nonce":panel.nonce,"sidePanel":true});
        assert!(panel.accepts(&reply));
        assert!(!other.accepts(&reply));
        for key in ["id", "version", "nonce", "sidePanel"] {
            let mut wrong = reply.clone();
            wrong[key] = Value::Null;
            assert!(!panel.accepts(&wrong));
        }
        assert!(!Package::panel(tmp.path(), name)?.accepts(&reply));
        drop(bundle);
        assert_eq!(fs::read_dir(tmp.path())?.count(), 0);
        Ok(())
    }
}
