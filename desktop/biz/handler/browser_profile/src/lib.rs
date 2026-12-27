//! Authenticated management listener. Health is served on a separate socket.
mod accounts;
mod handler;

use account_verification::Verification;
use accounts::Accounts;
use browser_lifecycle::Lifecycle;
use volo_gen::desktop::site_account::SiteAccountServiceServer;

use handler::Handler;
use profile_service::ProfileService;
use std::{
    io,
    net::Ipv4Addr,
    sync::{Arc, Weak},
    time::Duration,
};
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle, time::timeout};
use volo::{Service, layer::layer_fn, net::DefaultIncoming};
use volo_gen::desktop::browser_profile::BrowserProfileServiceServer;
use volo_grpc::{
    Request, Response, Status,
    body::BoxBody,
    context::ServerContext,
    server::{Router, Server, ServiceBuilder},
};

type ServerResult = Result<(), Box<dyn std::error::Error + Send + Sync>>;

pub struct ManagementServer {
    port: u16,
    credential: Arc<str>,
    stop: oneshot::Sender<()>,
    task: JoinHandle<ServerResult>,
}

impl ManagementServer {
    pub async fn start(service: Arc<ProfileService>, token: String) -> io::Result<Self> {
        Self::listen(service, token, None, None).await
    }

    pub async fn start_full(
        service: Arc<ProfileService>,
        token: String,
        lifecycle: Arc<Lifecycle>,
        accounts: Arc<Verification>,
    ) -> io::Result<Self> {
        Self::listen(service, token, Some(lifecycle), Some(accounts)).await
    }

    async fn listen(
        service: Arc<ProfileService>,
        token: String,
        lifecycle: Option<Arc<Lifecycle>>,
        accounts: Option<Arc<Verification>>,
    ) -> io::Result<Self> {
        if token.len() != 64
            || !token
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid management credential",
            ));
        }

        let credential: Arc<str> = format!("Bearer {token}").into();
        let expected = Arc::downgrade(&credential);
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = socket.local_addr()?.port();
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(async move {
            let profiles = ServiceBuilder::new(BrowserProfileServiceServer::new(Handler(
                service, lifecycle,
            )))
            .build();
            let mut server = Server::new()
                .layer(layer_fn(move |router| AuthenticatedRouter {
                    router,
                    expected: expected.clone(),
                }))
                .add_service(profiles);
            if let Some(workflow) = accounts {
                let session = Accounts(Arc::new(workflow.management_session()));
                server = server.add_service(
                    ServiceBuilder::new(SiteAccountServiceServer::new(session)).build(),
                );
            }
            server
                .run_with_shutdown(DefaultIncoming::from(socket), async {
                    let _ = stopped.await;
                    Ok(())
                })
                .await
        });
        Ok(Self {
            port,
            credential,
            stop,
            task,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub async fn shutdown(mut self) -> ServerResult {
        // Revoke access on existing connections before draining in-flight requests.
        drop(self.credential);
        let _ = self.stop.send(());
        match timeout(Duration::from_secs(5), &mut self.task).await {
            Ok(result) => result?,
            Err(_) => {
                self.task.abort();
                let _ = self.task.await;
                Err(io::Error::new(io::ErrorKind::TimedOut, "management shutdown timed out").into())
            }
        }
    }
}

// Authenticate once, before routing or decoding even a partially sent request.
#[derive(Clone)]
struct AuthenticatedRouter {
    router: Router,
    expected: Weak<str>,
}

impl Service<ServerContext, Request<BoxBody>> for AuthenticatedRouter {
    type Response = Response<BoxBody>;
    type Error = Status;

    async fn call(
        &self,
        cx: &mut ServerContext,
        mut req: Request<BoxBody>,
    ) -> Result<Self::Response, Status> {
        let matches = self.expected.upgrade().is_some_and(|expected| {
            req.metadata()
                .get_all("authorization")
                .iter()
                .map(|value| value.as_bytes())
                .eq([expected.as_bytes()])
        });
        if !matches {
            return Err(Status::unauthenticated("invalid management credential"));
        }
        req.metadata_mut().remove("authorization");
        self.router.call(cx, req).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use volo_grpc::{Code, body::empty_body, metadata::AsciiMetadataValue};

    #[tokio::test]
    async fn duplicate_and_revoked_credentials_are_denied_before_routing() {
        let credential: Arc<str> = "Bearer fixture".into();
        let service = AuthenticatedRouter {
            router: Router::new(),
            expected: Arc::downgrade(&credential),
        };
        let request = || {
            let mut request = Request::new(empty_body());
            request.metadata_mut().insert(
                "authorization",
                AsciiMetadataValue::from_static("Bearer fixture"),
            );
            request
        };
        let mut duplicate = request();
        duplicate.metadata_mut().append(
            "authorization",
            AsciiMetadataValue::from_static("Bearer other"),
        );
        let mut cx = ServerContext::default();
        let result = service.call(&mut cx, duplicate).await;
        assert!(matches!(result, Err(status) if status.code() == Code::Unauthenticated));
        drop(credential);
        let result = service.call(&mut cx, request()).await;
        assert!(matches!(result, Err(status) if status.code() == Code::Unauthenticated));
    }
}
