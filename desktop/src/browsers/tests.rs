use super::*;
#[test]
fn trusted_sites_have_exact_origins() {
    let Some(site) = Site::from_key("doubao") else {
        panic!("missing site")
    };
    assert!(site.contains(site.url()));
    for url in [
        "https://www.doubao.com.attacker.test/",
        "https://www.doubao.com@attacker.test/",
        "http://www.doubao.com/chat/",
        "https://www.doubao.com:444/",
    ] {
        assert!(!site.contains(url));
    }
    for key in [
        "doubao",
        "muse",
        "douyin",
        "xiaohongshu",
        "kuaishou",
        "bilibili",
        "weibo",
        "tieba",
        "zhihu",
    ] {
        let Some(site) = Site::from_key(key) else {
            panic!("unregistered {key}")
        };
        assert_eq!(site.key, key);
        assert_eq!(site.origin, format!("https://{}", site.host));
        assert!(site.contains(site.url()));
    }
    assert!(Site::from_key("file:///").is_none());
}

#[cfg(unix)]
#[test]
fn claims_are_exclusive_and_skip_unknown_or_linked_directories() -> Result<(), crate::AppError> {
    use std::{fs, os::unix::fs::symlink};
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let a = profile_client::new_id();
    let b = profile_client::new_id();
    let c = profile_client::new_id();
    let d = profile_client::new_id();
    let first = Claim::acquire(root, &a)?;
    let second = Claim::acquire(root, &b)?;
    assert_ne!(first.dir, second.dir);
    assert!(Claim::acquire(root, &a).is_err());
    assert!(Claim::acquire(root, "../ordinary").is_err());
    fs::create_dir(root.join("profiles").join(&c))?;
    assert!(Claim::acquire(root, &c).is_err());
    symlink(&second.dir, root.join("profiles").join(&d))?;
    assert!(Claim::acquire(root, &d).is_err());
    assert!(first.free());
    symlink("other-host-1234", first.dir.join("SingletonLock"))?;
    assert!(!first.free());
    drop(first);
    assert!(!Claim::acquire(root, &a)?.free());
    Ok(())
}

#[cfg(unix)]
#[test]
fn orphaned_sessions_require_both_locks_to_be_free() -> Result<(), crate::AppError> {
    use crate::config;
    use profile_service::Phase;
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("app");
    let db = config::prepare(&root)?;
    let service = Arc::new(ProfileService::new(
        Arc::new(profile_repo::SqliteProfiles::open(&db)?),
        vec![],
    ));
    let id = profile_client::new_id();
    let sid = profile_client::new_id();
    service.create(&id, "Demo", Proxy::Direct)?;
    let claim = Claim::acquire(&root, &id)?;
    let pending = service.begin_start(&id, 1, &sid)?;
    let driver = Arc::new(Browsers::new(
        root.clone(),
        Arc::new(Directory::new(root)),
        service.clone(),
    ));
    let workflow = browser_lifecycle::Lifecycle::new(service.clone(), driver);
    workflow.tick();
    assert_eq!(service.get(&id)?, pending);
    let chrome_lock = claim.dir.join("SingletonLock");
    symlink("unknown-machine-1234", &chrome_lock)?;
    drop(claim);
    workflow.tick();
    let blocked = service.get(&id)?;
    assert_eq!(blocked.phase, Phase::Uncertain);
    assert_eq!(blocked.session_id, Some(sid));
    std::fs::remove_file(chrome_lock)?;
    workflow.tick();
    let stopped = service.get(&id)?;
    assert_eq!(stopped.phase, Phase::Stopped);
    assert!(stopped.session_id.is_none());
    Ok(())
}

#[tokio::test]
async fn no_browser_launch_on_unverified_proxy_and_no_arbitrary_navigation()
-> Result<(), crate::AppError> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("app");
    crate::config::prepare(&root)?;
    std::fs::write(
        root.join("nodes.json"),
        r#"[{"node_ref":"proxy","name":"Fixture","listener":"127.0.0.1:18101"}]"#,
    )?;
    let app = crate::management::start(root.clone()).await?;
    let id = profile_client::new_id();
    let client = &app.client;
    client.refresh_proxy_nodes().await?;
    client
        .create(&id, "测试", profile_client::Proxy::Clash("proxy".into()))
        .await?;
    assert_eq!(
        client.open(&id, 1, "", "https://www.doubao.com").await,
        Err(profile_client::ClientError::Invalid)
    );
    assert!(!root.join("profiles").exists());
    let start = client.open(&id, 1, "", "doubao").await?;
    assert_eq!(start.phase, profile_client::Phase::Starting);
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while client.get(&id).await?.phase != profile_client::Phase::Stopped {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        Ok::<_, profile_client::ClientError>(())
    })
    .await??;
    let stopped = client.get(&id).await?;
    assert_eq!(stopped.revision, 3);
    assert_eq!(
        stopped.proxy_failure,
        Some(profile_client::ProxyFailure::Controller)
    );
    assert_eq!(client.list().await?[0], stopped);
    let repaired = client
        .update(&id, 3, "修复", profile_client::Proxy::Direct)
        .await?;
    assert!(repaired.proxy_failure.is_none());
    assert!(!root.join("profiles").join(id).join("Default").exists());
    app.shutdown().await
}
