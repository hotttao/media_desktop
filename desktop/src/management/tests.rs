use super::*;
use profile_client::{ClientError, Proxy, new_id};
use std::fs;

#[tokio::test]
async fn missing_catalog_preserves_the_old_selection_until_explicit_repair() -> Result<(), AppError>
{
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("app");
    config::prepare(&root)?;
    let path = root.join("nodes.json");
    fs::write(
        &path,
        r#"[{"node_ref":"demo","name":"测试","listener":"127.0.0.1:8088"}]"#,
    )?;
    let original = start(root.clone()).await?;
    let id = new_id();
    let selected = Proxy::Clash("demo".into());
    original.client.refresh_proxy_nodes().await?;
    let first = original.client.create(&id, "B", selected.clone()).await?;
    original.shutdown().await?;

    fs::write(path, "invalid catalog")?;
    let repaired = start(root.clone()).await?;
    assert!(repaired.client.refresh_proxy_nodes().await.is_err());
    assert_eq!(repaired.client.get(&id).await?, first);
    assert_eq!(
        repaired.client.update(&id, 1, "B", selected).await,
        Err(ClientError::Precondition)
    );
    let updated = repaired.client.update(&id, 1, "B", Proxy::Direct).await?;
    assert_eq!(updated.revision, 2);
    assert_eq!(updated.proxy, Proxy::Direct);
    assert!(!root.join("profiles").exists());
    repaired.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn failed_open_keeps_original_file_and_does_not_disable_health() -> Result<(), AppError> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("app");
    let file = config::prepare(&root)?;
    fs::write(&file, b"not a SQLite database")?;
    let health = health_handler::LocalServer::start().await?;
    assert!(start(root).await.is_err());
    assert_eq!(fs::read(file)?, b"not a SQLite database");
    health_client::check(health.port(), "").await?;
    health.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn controller_and_browser_share_one_hot_catalog() -> Result<(), AppError> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("studio");
    config::prepare(&root)?;
    let path = root.join("nodes.json");
    fs::write(&path, "[]")?;
    let app = start(root).await?;
    let client = &app.client;
    let id = new_id();
    let selection = Proxy::Clash("a".into());
    assert!(client.refresh_proxy_nodes().await?.is_empty());
    fs::write(
        &path,
        r#"[{"node_ref":"a","name":"Local A","listener":"127.0.0.1:18022"}]"#,
    )?;
    assert_eq!(
        client.refresh_proxy_nodes().await?,
        [("a".into(), "Local A".into())]
    );
    let profile = client.create(&id, "A", selection.clone()).await?;
    fs::write(&path, "incomplete")?;
    assert!(client.refresh_proxy_nodes().await.is_err());
    let next = client
        .update(&id, profile.revision, "A1", selection.clone())
        .await?;
    fs::write(&path, "[]")?;
    assert!(client.refresh_proxy_nodes().await?.is_empty());
    assert_eq!(client.get(&id).await?, next);
    assert!(client.start(&id, next.revision).await.is_err());
    app.shutdown().await?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires a temporary loopback HTTPS instance, OAuth opener and trusted test Chromium"]
async fn infra_pair_reopen_unbind() -> Result<(), AppError> {
    use infra_view::{Action, Link};
    use profile_client::{Extensions, Phase};
    use tokio::time::{Duration, sleep, timeout};
    let origin = std::env::var("DESKTOP_INFRA_ORIGIN")?;
    assert!(origin.starts_with("https://127.0.0.1:"));
    let temp = tempfile::tempdir()?;
    let app = start(temp.path().join("desktop")).await?;
    let ui = app.infra_client().ok_or("Infra disabled")?;
    let client = &app.client;
    let id = new_id();
    let wait = |test: fn(&infra_view::Snapshot) -> bool| {
        let ui = ui.clone();
        async move {
            timeout(Duration::from_secs(30), async {
                loop {
                    let snapshot = ui.snapshot();
                    if test(&snapshot) {
                        return snapshot;
                    }
                    sleep(Duration::from_millis(160)).await;
                }
            })
            .await
        }
    };
    let result = async {
        ui.dispatch(Action::Login);
        wait(|s| s.username.is_some())
            .await
            .map_err(|_| "desktop login timed out")?;
        client
            .create_with_extensions(
                &id,
                "A",
                Proxy::Direct,
                Extensions {
                    side_panel: false,
                    cookie_bridge: true,
                },
            )
            .await?;
        for first in [true, false] {
            let p = client.get(&id).await?;
            client.open(&id, p.revision, "", "extensions").await?;
            if first {
                let pending = wait(|s| {
                    s.connections
                        .values()
                        .any(|c| matches!(c.link, Link::Pending { .. }))
                })
                .await
                .map_err(|_| "extension did not request pairing")?;
                ui.dispatch(Action::Approve(
                    id.clone(),
                    pending.connections[&id].clone(),
                ));
            }
            let connected = wait(|s| s.connections.values().any(|c| c.link == Link::Connected))
                .await
                .map_err(|_| "extension did not connect")?;
            let p = client.get(&id).await?;
            assert_eq!(p.phase, Phase::Running);
            assert_eq!(p.extension_state, profile_client::ExtensionState::Ready);
            client
                .open(
                    &id,
                    p.revision,
                    p.session_id.as_deref().ok_or("missing session")?,
                    "extensions",
                )
                .await?;
            assert_eq!(ui.snapshot().connections[&id], connected.connections[&id]);
            if !first {
                ui.dispatch(Action::Unbind(
                    id.clone(),
                    connected.connections[&id].clone(),
                ));
                wait(|s| {
                    s.connections.values().any(
                        |c| matches!(c.link,Link::Offline(msg) if msg.starts_with("已解除绑定")),
                    )
                })
                .await
                .map_err(|_| "unbind failed")?;
            }
            client
                .stop(
                    &id,
                    p.revision,
                    p.session_id.as_deref().ok_or("missing session")?,
                )
                .await?;
            timeout(Duration::from_secs(12), async {
                loop {
                    if client.get(&id).await?.phase == Phase::Stopped {
                        return Ok::<_, AppError>(());
                    }
                    sleep(Duration::from_millis(150)).await;
                }
            })
            .await??;
            wait(|s| s.connections.is_empty()).await?;
        }
        ui.dispatch(Action::Logout);
        wait(|s| {
            s.username.is_none() && s.notice.is_some_and(|msg| msg.starts_with("已退出 Infra"))
        })
        .await
        .map_err(|_| "logout failed")?;
        Ok::<_, AppError>(())
    }
    .await;
    app.shutdown().await?;
    result
}
