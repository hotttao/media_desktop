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
    let first = original.client.create(&id, "B", selected.clone()).await?;
    original.server.shutdown().await?;

    fs::write(path, "invalid catalog")?;
    let repaired = start(root.clone()).await?;
    assert!(repaired.nodes.is_empty());
    assert_eq!(repaired.client.get(&id).await?, first);
    assert_eq!(
        repaired.client.update(&id, 1, "B", selected).await,
        Err(ClientError::Precondition)
    );
    let updated = repaired.client.update(&id, 1, "B", Proxy::Direct).await?;
    assert_eq!(updated.revision, 2);
    assert_eq!(updated.proxy, Proxy::Direct);
    assert!(!root.join("profiles").exists());
    repaired.server.shutdown().await?;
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
