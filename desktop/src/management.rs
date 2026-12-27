use crate::{AppError, config};
use profile_client::Client;
use profile_handler::ManagementServer;
use profile_repo::SqliteProfiles;
use profile_service::ProfileService;
use std::{io, path::PathBuf, sync::Arc};

pub struct Management {
    pub server: ManagementServer,
    pub client: Client,
    pub nodes: Vec<(String, String)>,
}

#[cfg(test)]
mod tests;

pub async fn start(root: PathBuf) -> Result<Management, AppError> {
    let (service, nodes) = tokio::task::spawn_blocking(move || -> Result<_, AppError> {
        let db = config::prepare(&root)?;
        let repository = SqliteProfiles::open(&db)?;
        let nodes = config::catalog(&root).unwrap_or_else(|_| {
            eprintln!("无法读取 nodes.json，请检查节点键、名称和本机监听地址。已停用代理选项。");
            Vec::new()
        });
        let keys = nodes.iter().map(|(key, _)| key.clone()).collect();
        Ok((ProfileService::new(Arc::new(repository), keys), nodes))
    })
    .await??;

    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|_| io::Error::other("cannot create a management session"))?;
    let secret: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let server = ManagementServer::start(Arc::new(service), secret.clone()).await?;
    let client = Client::new(server.port(), secret);
    Ok(Management {
        server,
        client,
        nodes,
    })
}
