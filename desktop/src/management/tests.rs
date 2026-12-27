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
