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
