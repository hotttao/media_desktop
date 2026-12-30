//! Load a trusted, independently supplied CookieBridge build. No desktop
//! API for third-party code, no local HTTP endpoint and no account access.
use super::*;
use crate::infra::{LOCAL_GATEWAY, valid_origin};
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

fn validate(m: &Value, platform: Option<&str>) -> io::Result<()> {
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
    // The exception only applies to a registered package. Its content policy
    // and digest are checked again in the private snapshot before use.
    for key in ["host_permissions", "optional_host_permissions"] {
        for host in list(m, key)? {
            if platform == Some(LOCAL_GATEWAY)
                && key == "host_permissions"
                && host == "http://127.0.0.1/*"
            {
                continue;
            }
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

fn checksum(dir: &Path) -> io::Result<String> {
    fn collect(
        base: &Path,
        dir: &Path,
        items: &mut Vec<(String, ring::digest::Digest)>,
    ) -> io::Result<()> {
        for item in fs::read_dir(dir)? {
            let path = item?.path();
            if path.is_dir() {
                collect(base, &path, items)?;
            } else {
                let name = path
                    .strip_prefix(base)
                    .map_err(|_| invalid())?
                    .to_str()
                    .ok_or_else(invalid)?
                    .replace(std::path::MAIN_SEPARATOR, "/");
                items.push((name, digest(&SHA256, &fs::read(path)?)));
            }
        }
        Ok(())
    }
    let mut items = Vec::new();
    collect(dir, dir, &mut items)?;
    items.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hash = ring::digest::Context::new(&SHA256);
    for (path, content) in items {
        hash.update(path.as_bytes());
        hash.update(&[0]);
        hash.update(content.as_ref());
    }
    Ok(hash
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

// Permit one exact same-gateway SaaS route. Raw path segments exclude
// wildcard, query, fragment, dot, encoded and trailing-slash aliases.
fn local_service_source(source: &str) -> bool {
    let Some((service, path)) = source
        .strip_prefix(LOCAL_GATEWAY)
        .and_then(|s| s.strip_prefix("/_saas/"))
        .and_then(|s| s.split_once('/'))
    else {
        return false;
    };
    [service, path].iter().all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_'))
    })
}

// Chrome host match patterns omit ports. Keep both legacy forms and allow
// the bridge subtree to be paired with a single, fixed service endpoint.
fn local_csp(manifest: &Value) -> bool {
    let Some(csp) = manifest["content_security_policy"]["extension_pages"].as_str() else {
        return false;
    };
    let mut rules = csp
        .split(';')
        .map(str::split_ascii_whitespace)
        .filter_map(|mut parts| {
            parts
                .next()?
                .eq_ignore_ascii_case("connect-src")
                .then_some(parts)
        });
    let Some(mut sources) = rules.next() else {
        return false;
    };
    if rules.next().is_some() || sources.next() != Some("'self'") {
        return false;
    }
    match (sources.next(), sources.next(), sources.next()) {
        (Some(LOCAL_GATEWAY), None, None) => true,
        (Some(bridge), service, None) => {
            bridge.strip_suffix("/api/bridge/") == Some(LOCAL_GATEWAY)
                && service.is_none_or(local_service_source)
        }
        _ => false,
    }
}

fn pin(dir: &Path, manifest: &Value, origin: &str, expected: &str) -> io::Result<()> {
    if !valid_origin(origin) || expected.len() != 64 || checksum(dir)? != expected {
        return Err(invalid());
    }
    let config: Value = serde_json::from_slice(&fs::read(dir.join("bridge-config.json"))?)?;
    let host = url::Url::parse(origin).map_err(|_| invalid())?;
    let pattern = format!(
        "{}://{}/*",
        host.scheme(),
        host.host_str().ok_or_else(invalid)?
    );
    if origin == LOCAL_GATEWAY && !local_csp(manifest) {
        return Err(invalid());
    }
    if config != json!({"origin":origin})
        || manifest["host_permissions"] != json!([pattern])
        || !list(manifest, "optional_host_permissions")?.is_empty()
    {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn prepare(
    parent: &Path,
    source: Option<&Path>,
    registration: Option<Registration<'_>>,
) -> io::Result<Package> {
    let source = source.filter(|p| p.is_absolute()).ok_or_else(invalid)?;
    // Check the manifest before copying anything from the configured directory.
    let incoming = source.join("manifest.json");
    let meta = incoming.symlink_metadata()?;
    if !meta.is_file() || meta.len() > 128 * 1024 {
        return Err(invalid());
    }
    let reviewed: Value = serde_json::from_slice(&fs::read(incoming)?)?;
    validate(
        &reviewed,
        registration.map(|(infra, _)| infra.origin.as_str()),
    )?;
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
    let launch_path = dir.path().join("bridge-launch.json");
    if launch_path.try_exists()? {
        return Err(invalid());
    }
    if let Some((infra, _)) = registration {
        pin(dir.path(), &manifest, &infra.origin, &infra.checksum)?;
    } else if dir.path().join("bridge-config.json").try_exists()? {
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
    let mut launch = None;
    if let Some((infra, profile)) = registration
        && let Some(owner) = infra.check_owner(parent, true)?
        && let Some(run) = profile.session_id.as_deref()
        && let Some(active) =
            infra
                .controller
                .register(&profile.profile_id, &profile.display_name, run, &owner)
    {
        fs::File::create_new(launch_path)?
            .write_all(&serde_json::to_vec(&json!({"launch_id":active.id}))?)?;
        launch = Some(active);
    }
    Ok(Package {
        launch,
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
        assert!(prepare(parent.path(), Some(source.path()), None).is_err());
        bad = good.clone();
    }
    assert_eq!(fs::read_dir(parent.path())?.count(), 0);
    Ok(())
}

#[test]
fn digest_covers_nested_files_and_checks_exact_origin() -> crate::AppResult {
    let temp = fixture()?;
    let dir = temp.path();
    let manifest = json!({"host_permissions":["https://127.0.0.1/*"]});
    let origin = "https://127.0.0.1:1234";
    fs::write(
        dir.join("bridge-config.json"),
        json!({"origin":origin}).to_string(),
    )?;
    fs::create_dir(dir.join("js"))?;
    fs::write(dir.join("js/worker.js"), "trusted")?;
    let expected = checksum(dir)?;
    pin(dir, &manifest, origin, &expected)?;
    assert!(pin(dir, &manifest, "https://127.0.0.1:1235", &expected).is_err());
    assert!(
        pin(
            dir,
            &json!({"host_permissions":["https://evil.test/*"]}),
            origin,
            &expected
        )
        .is_err()
    );
    fs::write(dir.join("js/worker.js"), "modified")?;
    assert!(pin(dir, &manifest, origin, &expected).is_err());
    fs::write(dir.join("bridge-launch.json"), "{}")?;
    let parent = tempfile::tempdir()?;
    assert!(prepare(parent.path(), Some(dir), None).is_err());
    Ok(())
}

#[test]
fn local_http_requires_exact_desktop_origin_permissions_and_csp() -> crate::AppResult {
    let source = fixture()?;
    let dir = source.path();
    let mut manifest: Value = serde_json::from_slice(&fs::read(dir.join("manifest.json"))?)?;
    manifest["host_permissions"] = json!(["http://127.0.0.1/*"]);
    let config = dir.join("bridge-config.json");
    fs::write(&config, json!({"origin":LOCAL_GATEWAY}).to_string())?;
    let expected = checksum(dir)?;
    assert!(validate(&manifest, None).is_err());
    assert!(validate(&manifest, Some("http://127.0.0.1:18001")).is_err());
    assert!(validate(&manifest, Some("https://127.0.0.1:18000")).is_err());
    validate(&manifest, Some(LOCAL_GATEWAY))?;
    assert!(pin(dir, &manifest, LOCAL_GATEWAY, &expected).is_err());
    for origin in [LOCAL_GATEWAY, "http://127.0.0.1:18000/api/bridge/"] {
        manifest["content_security_policy"] =
            json!({"extension_pages":format!("default-src 'none'; connect-src 'self' {origin}")});
        pin(dir, &manifest, LOCAL_GATEWAY, &expected)?;
    }
    let bridge = format!("connect-src 'self' {LOCAL_GATEWAY}/api/bridge/");
    let service = format!("{LOCAL_GATEWAY}/_saas/sample-service/catalog");
    manifest["content_security_policy"] = json!({"extension_pages":format!("{bridge} {service}")});
    pin(dir, &manifest, LOCAL_GATEWAY, &expected)?;
    for extra in [
        "http://127.0.0.1:18001/_saas/example/read",
        "http://127.0.0.1:18000/_saas/example/",
        "http://127.0.0.1:18000/_saas//read",
        "http://127.0.0.1:18000/_saas/example/*",
        "http://127.0.0.1:18000/_saas/../read",
        "http://127.0.0.1:18000/_saas/example/%72ead",
        "http://127.0.0.1:18000/_saas/example/read?x",
        "http://127.0.0.1:18000/_saas/example/read#x",
        "http://127.0.0.1:18000/_saas/example/read/extra",
        &format!("{service} {service}"),
    ] {
        let bad =
            json!({"content_security_policy":{"extension_pages":format!("{bridge} {extra}")}});
        assert!(!local_csp(&bad), "{extra}");
    }
    for csp in [
        "connect-src 'self' http://127.0.0.1:18001",
        "connect-src 'self' http://127.0.0.1:18000 https://example.org",
        "connect-src 'self' http://127.0.0.1:*",
        "connect-src *; connect-src 'self' http://127.0.0.1:18000",
    ] {
        let mut bad = manifest.clone();
        bad["content_security_policy"] = json!({"extension_pages":csp});
        assert!(pin(dir, &bad, LOCAL_GATEWAY, &expected).is_err());
    }
    let mut bad = manifest.clone();
    bad["optional_host_permissions"] = json!(["http://127.0.0.1/*"]);
    assert!(validate(&bad, Some(LOCAL_GATEWAY)).is_err());
    assert!(pin(dir, &bad, LOCAL_GATEWAY, &expected).is_err());
    fs::write(
        &config,
        json!({"origin":"http://127.0.0.1:18001"}).to_string(),
    )?;
    assert!(pin(dir, &manifest, LOCAL_GATEWAY, &checksum(dir)?).is_err());
    Ok(())
}
