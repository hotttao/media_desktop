//! P1 acceptance, using actual Volo listeners and independent on-disk connections.
use std::{fs, path::Path, sync::Arc};

use profile_client::{Client, ClientError, ExtensionState, Extensions, Phase, Proxy, new_id};
use profile_handler::ManagementServer;
use profile_repo::SqliteProfiles;
use profile_service::{Error, ErrorKind, NodeCatalog, ProfileService};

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
        assert_eq!(
            client.refresh_proxy_nodes().await,
            Err(ClientError::Unauthenticated)
        );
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
    assert_eq!(
        valid.refresh_proxy_nodes().await?,
        [("test-node".to_owned(), "test-node".to_owned())]
    );
    assert_eq!(
        valid
            .sync_proxy_nodes(profile_client::SubscriptionAction::Hourly)
            .await,
        Err(ClientError::Precondition)
    );
    assert!(
        !valid
            .sync_proxy_nodes(profile_client::SubscriptionAction::Check)
            .await?
            .subscription
            .available
    );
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
    assert_eq!(proxied.proxy_failure, None);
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

#[derive(Default)]
struct CatalogState {
    source: Option<Vec<(String, String)>>,
    active: Option<Vec<(String, String)>>,
}

#[derive(Default)]
struct Catalog(std::sync::Mutex<CatalogState>);

impl NodeCatalog for Catalog {
    fn refresh(&self) -> Result<Vec<(String, String)>, Error> {
        let mut state = self.0.lock().map_err(|_| ErrorKind::Internal)?;
        let fresh = state.source.clone().ok_or(ErrorKind::Unavailable)?;
        state.active = Some(fresh.clone());
        Ok(fresh)
    }

    fn keys(&self) -> Result<Vec<String>, Error> {
        let state = self.0.lock().map_err(|_| ErrorKind::Internal)?;
        let active = state.active.as_ref().ok_or(ErrorKind::Unavailable)?;
        Ok(active.iter().map(|(key, _)| key.clone()).collect())
    }
}

#[tokio::test]
async fn refresh_changes_future_choices_without_rewriting_profiles() -> Result<(), TestError> {
    let tmp = tempfile::tempdir()?;
    let repo = SqliteProfiles::open(&tmp.path().join("desktop.sqlite3"))?;
    let catalog = Arc::new(Catalog::default());
    let service = Arc::new(ProfileService::with_catalog(
        Arc::new(repo),
        catalog.clone(),
    ));
    let token = format!("{}{}", new_id(), new_id());
    let server = ManagementServer::start(service.clone(), token.clone()).await?;
    let client = Client::new(server.port(), token);
    let id = new_id();
    let first = ("one".to_owned(), "节点一".to_owned());
    let second = ("two".to_owned(), "节点二".to_owned());
    let set_source = |source| -> Result<(), Error> {
        catalog.0.lock().map_err(|_| ErrorKind::Internal)?.source = source;
        Ok(())
    };
    set_source(Some(vec![first.clone(), second.clone()]))?;
    let proxy = Proxy::Clash(first.0.clone());
    assert_eq!(
        client.create(&id, "A", proxy.clone()).await,
        Err(ClientError::Unavailable)
    );
    let direct = client.create(&new_id(), "B", Proxy::Direct).await?;
    service.begin_start(&direct.profile_id, direct.revision, &new_id())?;
    assert_eq!(
        client.refresh_proxy_nodes().await?,
        [first.clone(), second.clone()]
    );
    let saved = client.create(&id, "A", proxy.clone()).await?;
    set_source(Some(vec![second.clone(), first.clone()]))?;
    assert_eq!(client.refresh_proxy_nodes().await?, [second.clone(), first]);
    set_source(None)?;
    assert_eq!(
        client.refresh_proxy_nodes().await,
        Err(ClientError::Unavailable)
    );
    assert_eq!(client.get(&id).await?, saved);
    let starting = service.begin_start(&id, saved.revision, &new_id())?;
    let running = service.report(&starting, profile_service::Phase::Running)?;
    set_source(Some(vec![]))?;
    assert!(client.refresh_proxy_nodes().await?.is_empty());
    let current = client.get(&id).await?;
    assert_eq!(current.phase, Phase::Running);
    assert_eq!(current.revision, running.revision);
    assert_eq!(current.proxy, proxy);
    let stopped = service.report(&running, profile_service::Phase::Stopped)?;
    let rev = stopped.revision;
    assert_eq!(
        service
            .begin_start(&id, rev, &new_id())
            .map_err(|e| e.kind()),
        Err(ErrorKind::Precondition)
    );
    assert_eq!(
        client.update(&id, rev, "A", proxy).await,
        Err(ClientError::Precondition)
    );
    set_source(Some(vec![second.clone()]))?;
    assert_eq!(
        client.refresh_proxy_nodes().await?.as_slice(),
        std::slice::from_ref(&second)
    );
    let repaired = client.update(&id, rev, "A", Proxy::Clash(second.0)).await?;
    assert_eq!(repaired.revision, rev + 1);
    server.shutdown().await
}

#[tokio::test]
async fn tunnel_failure_is_scoped_to_the_stopped_revision() -> Result<(), TestError> {
    use account_verification::{Observation, SiteObserver, Verification};
    use browser_lifecycle::{BrowserDriver, Lifecycle, ProxyFailure, RunState};
    use profile_service::Profile;
    use std::time::Duration;

    struct Disconnected;
    impl BrowserDriver for Disconnected {
        fn reserve(&self, _: &Profile) -> Result<(), Error> {
            Ok(())
        }
        fn release(&self, _: &Profile) {}
        fn owns(&self, _: &Profile) -> bool {
            true
        }
        fn launch(&self, _: &Profile, _: &str) -> RunState {
            RunState::ProxyFailed(ProxyFailure::TunnelClosed)
        }
        fn open_site(&self, _: &Profile, _: &str) -> RunState {
            panic!("no browser")
        }
        fn stop(&self, _: &Profile) -> RunState {
            RunState::Stopped
        }
        fn probe(&self, _: &Profile) -> RunState {
            RunState::Stopped
        }
    }
    impl SiteObserver for Disconnected {
        fn observe(&self, _: &str, _: &str, _: &str) -> Observation {
            panic!("no browser")
        }
    }

    let tmp = tempfile::tempdir()?;
    let profiles = service(tmp.path())?;
    let driver = Arc::new(Disconnected);
    let lifecycle = Arc::new(Lifecycle::new(profiles.clone(), driver.clone()));
    let accounts = account_repo::SqliteAccounts::open(&tmp.path().join("desktop.sqlite3"))?;
    let token = format!("{}{}", new_id(), new_id());
    let server = ManagementServer::start_full(
        profiles,
        token.clone(),
        lifecycle.clone(),
        Arc::new(Verification::new(Arc::new(accounts), driver)),
    )
    .await?;
    let client = Client::new(server.port(), token);
    let id = new_id();
    let node = Proxy::Clash("test-node".into());
    client.create(&id, "A", node.clone()).await?;
    client.open(&id, 1, "", "doubao").await?;
    let stopped = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let p = client.get(&id).await?;
            if p.phase == Phase::Stopped {
                return Ok::<_, ClientError>(p);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await??;
    assert_eq!(
        stopped.proxy_failure,
        Some(profile_client::ProxyFailure::TunnelClosed)
    );
    assert_eq!(stopped.proxy, node);
    assert!(
        client
            .update(&id, stopped.revision, "B", node)
            .await?
            .proxy_failure
            .is_none()
    );
    lifecycle.shutdown();
    server.shutdown().await
}

#[tokio::test]
async fn home_shortcuts_are_independent_and_empty_survives_restart() -> Result<(), TestError> {
    let tmp = tempfile::tempdir()?;
    let (server, client) = open(tmp.path()).await?;
    let a = new_id();
    let b = new_id();
    let choices = profile_client::Shortcuts::from(["weibo".into(), "zhihu".into()]);
    let ext = Extensions {
        side_panel: false,
        cookie_bridge: true,
    };
    let first = client
        .create_configured(&a, "A", Proxy::Direct, Some(ext), Some(choices.clone()))
        .await?;
    assert_eq!(first.shortcuts, choices);
    let other = client.create(&b, "B", Proxy::Direct).await?;
    assert_eq!(other.shortcuts, profile_client::default_shortcuts());
    // Older clients omit shortcuts even when they write other fields.
    let renamed = client.update(&a, 1, "New A", Proxy::Direct).await?;
    assert_eq!(renamed.shortcuts, choices);
    assert_eq!(renamed.extensions, ext);
    let updated = client
        .update_with_extensions(&a, 2, "New A", Proxy::Direct, Extensions::default())
        .await?;
    assert_eq!(updated.shortcuts, choices);
    let invalid = profile_client::Shortcuts::from(["file:///tmp/unknown".into()]);
    assert_eq!(
        client
            .update_configured(&b, 1, "B", Proxy::Direct, None, Some(invalid))
            .await,
        Err(ClientError::Invalid)
    );
    let cleared = client
        .update_configured(&b, 1, "B", Proxy::Direct, None, Some(Default::default()))
        .await?;
    assert!(cleared.shortcuts.is_empty());
    assert_eq!(
        client
            .update_configured(&b, 1, "B", Proxy::Direct, None, Some(choices))
            .await,
        Err(ClientError::Conflict)
    );
    server.shutdown().await?;
    let (server, client) = open(tmp.path()).await?;
    assert_eq!(client.get(&a).await?, updated);
    assert_eq!(client.get(&b).await?, cleared);
    server.shutdown().await?;
    Ok(())
}
