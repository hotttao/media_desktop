//! Load a trusted, independently supplied CookieBridge build. No desktop
//! API for third-party code, no local HTTP endpoint and no account access.
use super::*;
use std::io::Read;

const FALLBACK_KEY: &str = include_str!("bridge.pub");
const PROBE: &str = "media-desktop-check.html";

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "unsupported CookieBridge package",
    )
}

fn list<'a>(m: &'a Value, key: &str) -> io::Result<&'a [Value]> {
    match m.get(key) {
        Some(Value::Array(values)) => Ok(values),
        None => Ok(&[]),
        _ => Err(invalid()),
    }
}

fn validate(m: &Value) -> io::Result<()> {
    if m["manifest_version"] != 3
        || !m["name"]
            .as_str()
            .is_some_and(|name| name == "CookieBridge" || name.starts_with("CookieBridge "))
        || !m["action"]["default_popup"].is_string()
        || [
            "content_scripts",
            "externally_connectable",
            "web_accessible_resources",
            "devtools_page",
            "side_panel",
            "chrome_settings_overrides",
            "chrome_url_overrides",
            "update_url",
            "declarative_net_request",
        ]
        .iter()
        .any(|key| m.get(key).is_some())
    {
        return Err(invalid());
    }
    for key in ["permissions", "optional_permissions"] {
        if list(m, key)?
            .iter()
            .any(|p| !matches!(p.as_str(), Some("storage" | "alarms" | "identity")))
        {
            return Err(invalid());
        }
    }
    // Permit an explicit HTTPS platform origin, never a broad match, a legacy
    // local receiver or site-wide permission. No permission for session data.
    for key in ["host_permissions", "optional_host_permissions"] {
        for host in list(m, key)? {
            let origin = host
                .as_str()
                .and_then(|s| s.strip_prefix("https://"))
                .and_then(|s| s.strip_suffix("/*"))
                .ok_or_else(invalid)?;
            if !origin.contains('.')
                || !origin
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.'))
            {
                return Err(invalid());
            }
        }
    }
    Ok(())
}

// A private snapshot prevents an update in the source tree from changing a
// running instance. Do not follow links, copy special files or recurse freely.
struct Budget {
    files: usize,
    bytes: u64,
}

impl Budget {
    fn copy(&mut self, source: &Path, dest: &Path, depth: u8) -> io::Result<()> {
        if depth > 8 || !source.symlink_metadata()?.is_dir() {
            return Err(invalid());
        }
        for item in fs::read_dir(source)? {
            let item = item?;
            self.files = self.files.checked_sub(1).ok_or_else(invalid)?;
            let name = item.file_name();
            let text = name.to_str().ok_or_else(invalid)?;
            if text.starts_with('.') || text == "_metadata" || text == "tests" {
                continue;
            }
            let target = dest.join(&name);
            let ty = item.file_type()?;
            if ty.is_dir() {
                fs::create_dir(&target)?;
                self.copy(&item.path(), &target, depth + 1)?;
            } else if ty.is_file() {
                let mut from = fs::File::open(item.path())?.take(self.bytes + 1);
                let mut to = fs::File::create_new(target)?;
                self.bytes = self
                    .bytes
                    .checked_sub(io::copy(&mut from, &mut to)?)
                    .ok_or_else(invalid)?;
            } else {
                return Err(invalid());
            }
        }
        Ok(())
    }
}

pub(super) fn prepare(parent: &Path, source: Option<&Path>) -> io::Result<Package> {
    let source = source.filter(|p| p.is_absolute()).ok_or_else(invalid)?;
    // Check the manifest before copying anything from the configured directory.
    let incoming = source.join("manifest.json");
    let meta = incoming.symlink_metadata()?;
    if !meta.is_file() || meta.len() > 128 * 1024 {
        return Err(invalid());
    }
    let reviewed: Value = serde_json::from_slice(&fs::read(incoming)?)?;
    validate(&reviewed)?;
    let dir = LaunchDir::new(parent)?;
    if dir
        .path()
        .canonicalize()?
        .starts_with(source.canonicalize()?)
    {
        return Err(invalid());
    }
    Budget {
        files: 512,
        bytes: 16 * 1024 * 1024,
    }
    .copy(source, dir.path(), 0)?;
    let path = dir.path().join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path)?)?;
    if manifest != reviewed {
        return Err(invalid());
    }
    if manifest.get("key").is_none() {
        manifest["key"] = json!(FALLBACK_KEY.trim());
    }
    let id = extension_id(&manifest)?;
    if id == ID {
        return Err(invalid());
    }
    let version = manifest["version"].as_str().ok_or_else(invalid)?.to_owned();
    let popup = manifest["action"]["default_popup"]
        .as_str()
        .ok_or_else(invalid)?;
    if !Path::new(popup)
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
        || !dir.path().join(popup).is_file()
    {
        return Err(invalid());
    }
    fs::write(path, serde_json::to_vec(&manifest)?)?;
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    use std::io::Write;
    let mut probe = fs::File::create_new(dir.path().join(PROBE))?;
    write!(probe, "<!doctype html><title>{nonce}</title>")?;
    Ok(Package {
        dir,
        id,
        version,
        nonce,
        page: PROBE,
    })
}

#[cfg(test)]
pub(super) fn fixture() -> io::Result<tempfile::TempDir> {
    let temp = tempfile::tempdir()?;
    fs::write(
        temp.path().join("popup.html"),
        "<!doctype html><title>Fixture</title>",
    )?;
    fs::write(
        temp.path().join("manifest.json"),
        serde_json::to_vec(&json!({
            "manifest_version":3, "version":"0.0.1", "name":"CookieBridge Test",
            "action":{"default_popup":"popup.html"}
        }))?,
    )?;
    Ok(temp)
}

#[test]
fn rejects_legacy_access_and_conflicting_ids() -> crate::AppResult {
    let source = fixture()?;
    let parent = tempfile::tempdir()?;
    let path = source.path().join("manifest.json");
    let good: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let mut bad = good.clone();
    for (key, value) in [
        ("permissions", json!(["storage", "cookies"])),
        ("optional_permissions", json!(["debugger"])),
        ("host_permissions", json!(["http://127.0.0.1/*"])),
        ("optional_host_permissions", json!(["https://*/*"])),
        ("content_scripts", json!([])),
        (
            "key",
            serde_json::from_str::<Value>(MANIFEST)?["key"].clone(),
        ),
    ] {
        bad[key] = value;
        fs::write(&path, serde_json::to_vec(&bad)?)?;
        assert!(prepare(parent.path(), Some(source.path())).is_err());
        bad = good.clone();
    }
    assert_eq!(fs::read_dir(parent.path())?.count(), 0);
    Ok(())
}
