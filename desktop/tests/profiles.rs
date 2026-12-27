//! P1 acceptance, using actual Volo listeners and independent on-disk connections.
use std::{fs, path::Path, sync::Arc};

use profile_client::{Client, ClientError, ExtensionState, Extensions, Phase, Proxy, new_id};
use profile_handler::ManagementServer;
use profile_repo::SqliteProfiles;
use profile_service::ProfileService;

type TestError = Box<dyn std::error::Error + Send + Sync>;

fn service(root: &Path) -> Result<Arc<ProfileService>, TestError> {
    let repo = SqliteProfiles::open(&root.join("desktop.sqlite3"))?;
    Ok(Arc::new(ProfileService::new(
        Arc::new(repo),
        vec!["test-node".to_owned()],
    )))
}

async fn open(root: &Path) -> Result<(ManagementServer, Client), TestError> {
    let token = format!("{}{}", new_id(), new_id());
    let server = ManagementServer::start(service(root)?, token.clone()).await?;
    let client = Client::new(server.port(), token);
    Ok((server, client))
}

#[tokio::test]
async fn authorization_is_checked_before_all_management_methods() -> Result<(), TestError> {
    let tmp = tempfile::tempdir()?;
    assert!(
        ManagementServer::start(service(tmp.path())?, String::new())
            .await
            .is_err()
    );
    let (server, valid) = open(tmp.path()).await?;
    let health = health_handler::LocalServer::start().await?;
    assert_ne!(health.port(), server.port());
    health_client::check(health.port(), "").await?;
    let id = new_id();
    for token in [String::new(), "e".repeat(64)] {
        let client = Client::new(server.port(), token);
        assert_eq!(client.list().await, Err(ClientError::Unauthenticated));
        for outcome in [
            client.create(&id, "A", Proxy::Direct).await,
            client.get(&id).await,
            client.update(&id, 1, "B", Proxy::Direct).await,
            client.delete(&id, 1).await,
            client.start(&id, 1).await,
            client.open(&id, 1, &new_id(), "doubao").await,
            client.stop(&id, 1, &new_id()).await,
        ] {
            assert_eq!(outcome, Err(ClientError::Unauthenticated));
        }
    }
    let probe = Client::new(health.port(), String::new());
    assert_eq!(probe.list().await, Err(ClientError::Unimplemented));
    assert!(valid.list().await?.is_empty());
    assert_eq!(valid.start(&id, 1).await, Err(ClientError::Unimplemented));
    assert_eq!(
        valid.stop(&id, 1, &new_id()).await,
        Err(ClientError::Unimplemented)
    );
    server.shutdown().await?;
    assert!(valid.list().await.is_err());
    health_client::check(health.port(), "").await?;
    health.shutdown().await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn persist_conflict_and_retire_without_touching_browser_data() -> Result<(), TestError> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let a = new_id();
    let b = new_id();
    let (server, client) = open(root).await?;
    let direct = client.create(&a, " A ", Proxy::Direct).await?;
    let proxy = Proxy::Clash("test-node".into());
    let proxied = client.create(&b, "B", proxy.clone()).await?;
    assert_eq!(direct.display_name, "A");
    assert_eq!(direct.revision, 1);
    assert_eq!(direct.phase, Phase::Stopped);
    assert_eq!(direct.session_id, None);
    assert_eq!(direct.extensions, Extensions::default());
    assert_eq!(direct.extension_state, ExtensionState::Off);
    assert_eq!(proxied.proxy, proxy);
    assert_eq!(
        client.create(&a, "A", Proxy::Direct).await,
        Err(ClientError::AlreadyExists)
    );
    assert_eq!(
        client
            .update(&b, 1, "B", Proxy::Clash("unknown".into()))
            .await,
        Err(ClientError::Precondition)
    );
    assert_eq!(client.get("bad").await, Err(ClientError::Invalid));
    assert_eq!(client.get(&new_id()).await, Err(ClientError::NotFound));
    assert!(!root.join("profiles").exists());
    server.shutdown().await?;

    let (server, first) = open(root).await?;
    let (other, second) = open(root).await?;
    assert_eq!(first.list().await?, [direct, proxied.clone()]);
    let panel = Extensions {
        side_panel: true,
        cookie_bridge: false,
    };
    let (x, y) = tokio::join!(
        first.update_with_extensions(&a, 1, "A1", proxy, panel),
        second.update(&a, 1, "A2", Proxy::Direct)
    );
    let winner = match (x, y) {
        (Ok(p), Err(ClientError::Conflict)) | (Err(ClientError::Conflict), Ok(p)) => p,
        pair => panic!("expected exactly one committed update, got {pair:?}"),
    };
    assert_eq!(winner.revision, 2);
    assert_eq!(winner.extensions.side_panel, winner.display_name == "A1");
    assert_eq!(first.get(&a).await?, winner);
    assert_eq!(second.delete(&a, 1).await, Err(ClientError::Conflict));
    let data = root.join("profiles").join(&a);
    fs::create_dir_all(&data)?;
    let marker = data.join("test-marker");
    fs::write(&marker, b"preserve")?;
    let retired = first.delete(&a, 2).await?;
    assert_eq!(retired.phase, Phase::Retired);
    assert_eq!(retired.revision, 3);
    assert_eq!(second.get(&a).await?, retired);
    assert_eq!(second.list().await?, [proxied]);
    assert_eq!(
        second.create(&a, "again", Proxy::Direct).await,
        Err(ClientError::AlreadyExists)
    );
    assert_eq!(fs::read(marker)?, b"preserve");
    server.shutdown().await?;
    other.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn extension_combinations_survive_legacy_updates_and_reopen_until_explicitly_cleared()
-> Result<(), TestError> {
    let tmp = tempfile::tempdir()?;
    let (server, client) = open(tmp.path()).await?;
    let mut expected = Vec::new();
    for (index, (side_panel, cookie_bridge)) in
        [(false, false), (false, true), (true, false), (true, true)]
            .into_iter()
            .enumerate()
    {
        let id = new_id();
        let extensions = Extensions {
            side_panel,
            cookie_bridge,
        };
        let saved = client
            .create_with_extensions(&id, "new", Proxy::Direct, extensions)
            .await?;
        assert_eq!(saved.extensions, extensions);
        assert_eq!(
            saved.extension_state,
            if side_panel || cookie_bridge {
                ExtensionState::Pending
            } else {
                ExtensionState::Off
            }
        );
        let renamed = client
            .update(&id, 1, &format!("profile-{index}"), Proxy::Direct)
            .await?;
        assert_eq!(renamed.extensions, saved.extensions);
        assert_eq!(renamed.extension_state, saved.extension_state);
        assert_eq!(renamed.revision, 2);
        assert_eq!(
            client
                .update_with_extensions(&id, 1, "expired", Proxy::Direct, Extensions::default())
                .await,
            Err(ClientError::Conflict)
        );
        expected.push(renamed);
    }
    server.shutdown().await?;

    let (server, client) = open(tmp.path()).await?;
    assert_eq!(client.list().await?, expected);
    for saved in expected {
        let id = &saved.profile_id;
        assert_eq!(client.get(id).await?, saved);
        let cleared = client
            .update_with_extensions(id, 2, "clear", Proxy::Direct, Extensions::default())
            .await?;
        assert_eq!(cleared.extensions, Extensions::default());
        assert_eq!(cleared.extension_state, ExtensionState::Off);
        assert_eq!(client.get(id).await?, cleared);
    }
    server.shutdown().await
}
