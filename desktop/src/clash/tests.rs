use super::*;

#[test]
fn inline_routes_are_stable_revalidated_and_never_replaced_by_position() -> crate::AppResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("clash-verge.yaml");
    let dir = Directory::at(root.path().into(), Some(path.clone()));
    let a = "  - {name: A, type: http, server: a.invalid, port: 80, password: sample}";
    let b = "  - {name: B, type: ss, server: b.invalid, port: 90}";
    fs::write(
        &path,
        format!("proxies:\n{a}\n{b}\nproxy-groups: [{{name: auto}}]"),
    )?;
    let labels = dir.refresh()?;
    assert_eq!(labels.len(), 2);
    assert_eq!(labels[0].1, "A");
    assert!(!format!("{labels:?}").contains("sample"));
    fs::write(&path, format!("proxies:\n{b}\n{a}"))?;
    assert_eq!(dir.refresh()?[1], labels[0]);
    fs::write(&path, "proxies: [broken")?;
    assert!(dir.refresh().is_err());
    assert_eq!(dir.keys()?[1], labels[0].0);
    assert!(dir.resolve(&labels[0].0).is_err());
    fs::write(
        &path,
        format!("proxies:\n{}", a.replace("a.invalid", "c.invalid")),
    )?;
    assert!(dir.resolve(&labels[0].0).is_err());
    assert_ne!(dir.refresh()?[0].0, labels[0].0);
    fs::write(&path, "proxies: []")?;
    assert!(dir.refresh()?.is_empty());
    Ok(())
}

#[test]
#[ignore = "explicitly verify the local Verge installation without exposing configuration"]
fn local_discovery() -> crate::AppResult {
    let root = tempfile::tempdir()?;
    let dir = Directory::at(root.path().into(), verge_config());
    let nodes = dir.refresh()?;
    eprintln!("Available local nodes: {}", nodes.len());
    assert!(!nodes.is_empty());
    for (key, _) in nodes {
        assert!(matches!(dir.resolve(&key)?, Route::Managed { .. }));
    }
    Ok(())
}
#[test]
fn subscription_updates_on_schedule_retries_and_stays_bound_to_source() -> crate::AppResult {
    use SubscriptionAction as Op;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let path = root.join("clash-verge.yaml");
    let profiles = root.join("profiles.yaml");
    fs::write(
        &path,
        "proxies: [{name: Local, type: http, server: local.invalid, port: 80}]",
    )?;
    let config = "current: one\nitems:\n  - {uid: one, type: remote, url: 'https://example.invalid/mock-secret'}";
    fs::write(&profiles, config)?;
    let dir = Directory::at(root.into(), Some(path.clone()));
    let once = |url: &str| {
        assert!(url.ends_with("mock-secret"));
        Ok(b"proxies: [{name: A, type: http, server: a.invalid, port: 80, password: sample-password}]".to_vec())
    };
    let skip = |_: &str| -> io::Result<Vec<u8>> { panic!("unexpected subscription request") };
    let disabled = dir.sync_at(Op::Check, 1, skip)?;
    assert!(disabled.subscription_available);
    assert_eq!(disabled.interval_minutes, 0);
    assert_eq!(disabled.nodes[0].1, "Local");
    let first = dir.sync_at(Op::Hourly, 100, once)?;
    assert_eq!(first.interval_minutes, 60);
    assert_eq!(first.updated_at, 100);
    assert_eq!(first.nodes[0].1, "A");
    assert!(!format!("{first:?}").contains("sample-password"));
    let prefs = fs::read_to_string(root.join("clash-update.json"))?;
    assert!(!prefs.contains("mock-secret") && !prefs.contains("sample-password"));
    assert_eq!(dir.sync_at(Op::Check, 3699, skip)?, first);
    let broken = dir.sync_at(Op::Check, 3700, |_| Ok(b"proxies: []".to_vec()))?;
    assert!(broken.subscription_failed);
    assert_eq!(broken.nodes, first.nodes);
    assert_eq!(dir.sync_at(Op::Check, 3999, skip)?, broken);
    let later = dir.sync_at(Op::Check, 4000, |_| {
        Ok(b"proxies: [{name: B, type: http, server: b.invalid, port: 80}]".to_vec())
    })?;
    assert!(!later.subscription_failed);
    assert_eq!(later.nodes[0].1, "B");
    assert!(dir.resolve(&first.nodes[0].0).is_err());
    assert_eq!(dir.sync_at(Op::Now, 4001, once)?.nodes, first.nodes);
    assert_eq!(dir.sync_at(Op::SixHours, 4100, once)?.interval_minutes, 360);
    assert_eq!(dir.sync_at(Op::Daily, 4200, once)?.interval_minutes, 1440);
    let restart = Directory::at(root.into(), Some(path));
    assert_eq!(restart.sync_at(Op::Check, 4300, once)?.updated_at, 4300);
    fs::write(&profiles, config.replace("mock-secret", "another"))?;
    assert!(dir.resolve(&first.nodes[0].0).is_err());
    assert_eq!(dir.sync_at(Op::Check, 4400, skip)?.interval_minutes, 0);
    fs::write(&profiles, config)?;
    assert_eq!(dir.sync_at(Op::Disable, 4500, skip)?.nodes, disabled.nodes);
    assert_eq!(dir.sync_at(Op::Check, 99999, skip)?, disabled);
    for bad in [
        "http://example.invalid",
        "https://x.invalid/\"bad",
        "https://a@b.invalid",
        "file:///config",
    ] {
        fs::write(
            &profiles,
            config.replace("https://example.invalid/mock-secret", bad),
        )?;
        assert!(!dir.sync_at(Op::Check, 99999, skip)?.subscription_available);
    }
    fs::write(&profiles, config)?;
    fs::write(root.join("nodes.json"), "[]")?;
    assert!(!dir.sync_at(Op::Check, 99999, skip)?.subscription_available);
    assert!(dir.sync_at(Op::Hourly, 99999, skip).is_err());
    Ok(())
}
