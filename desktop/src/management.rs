use crate::{AppError, browsers::Browsers, config};
use account_repo::SqliteAccounts;
use account_verification::Verification;
use browser_lifecycle::Lifecycle;
use profile_client::Client;
use profile_handler::ManagementServer;
use profile_repo::SqliteProfiles;
use profile_service::ProfileService;
use std::{io, path::PathBuf, sync::Arc};

pub struct Management {
    server: ManagementServer,
    pub accounts: account_client::Client,
    stop: tokio::sync::oneshot::Sender<()>,
    watcher: tokio::task::JoinHandle<()>,
    pub client: Client,
}

impl Management {
    pub async fn shutdown(self) -> Result<(), AppError> {
        let stopped = self.server.shutdown().await;
        let _ = self.stop.send(());
        self.watcher.await?;
        stopped?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;

pub async fn start(root: PathBuf) -> Result<Management, AppError> {
    let (service, driver, accounts) =
        tokio::task::spawn_blocking(move || -> Result<_, AppError> {
            let db = config::prepare(&root)?;
            let repository = SqliteProfiles::open(&db)?;
            let nodes = Arc::new(crate::clash::Directory::new(root.clone()));
            let service = Arc::new(ProfileService::with_catalog(
                Arc::new(repository),
                nodes.clone(),
            ));
            let driver = Arc::new(Browsers::new(root, nodes, service.clone()));
            let accounts = Arc::new(Verification::new(
                Arc::new(SqliteAccounts::open(&db)?),
                driver.clone(),
            ));
            Ok((service, driver, accounts))
        })
        .await??;

    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|_| io::Error::other("cannot create a management session"))?;
    let secret: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let lifecycle = Arc::new(Lifecycle::new(service.clone(), driver));
    let server =
        ManagementServer::start_full(service, secret.clone(), lifecycle.clone(), accounts).await?;
    let accounts = account_client::Client::new(server.port(), secret.clone());
    let client = Client::new(server.port(), secret);
    let (stop, mut shutdown) = tokio::sync::oneshot::channel();
    let watcher = tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = &mut shutdown => break,
                _ = interval.tick() => {
                    let next=lifecycle.clone();
                    if tokio::task::spawn_blocking(move || next.tick()).await.is_err() {
                        eprintln!("浏览器状态检查异常");
                    }
                }
            }
        }
        if tokio::task::spawn_blocking(move || lifecycle.shutdown())
            .await
            .is_err()
        {
            eprintln!("浏览器退出时需要复查");
        }
    });
    Ok(Management {
        server,
        client,
        accounts,
        stop,
        watcher,
    })
}
