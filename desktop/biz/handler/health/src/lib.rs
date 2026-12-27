//! The only inbound transport in the prototype. Never listen outside loopback.
use std::{io, net::Ipv4Addr};
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle};
use volo::net::DefaultIncoming;
use volo_gen::desktop::health::{CheckRequest, CheckResponse, HealthService, HealthServiceServer};
use volo_grpc::{
    Request, Response, Status,
    server::{Server, ServiceBuilder},
};

struct Handler;

impl HealthService for Handler {
    async fn check(
        &self,
        request: Request<CheckRequest>,
    ) -> Result<Response<CheckResponse>, Status> {
        let version = health_service::check(request.into_inner().service.as_str())
            .map_err(|_| Status::not_found("unknown service"))?;
        Ok(Response::new(CheckResponse {
            serving: true,
            version: version.into(),
        }))
    }
}

type ServerResult = Result<(), Box<dyn std::error::Error + Send + Sync>>;

pub struct LocalServer {
    port: u16,
    stop: oneshot::Sender<()>,
    task: JoinHandle<ServerResult>,
}

impl LocalServer {
    pub async fn start() -> io::Result<Self> {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = socket.local_addr()?.port();
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(async move {
            let service = ServiceBuilder::new(HealthServiceServer::new(Handler)).build();
            Server::new()
                .add_service(service)
                .run_with_shutdown(DefaultIncoming::from(socket), async {
                    let _ = stopped.await;
                    Ok(())
                })
                .await
        });
        Ok(Self { port, stop, task })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub async fn shutdown(self) -> ServerResult {
        let _ = self.stop.send(());
        self.task.await?
    }
}
