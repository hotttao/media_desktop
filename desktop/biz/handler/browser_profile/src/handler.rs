use profile_service::{Error, ErrorKind, Phase, Profile, ProfileService, Proxy};
use std::sync::Arc;
use volo_gen::desktop::browser_profile as wire;
use volo_grpc::{Request, Response, Status};

use browser_lifecycle::Lifecycle;
pub(super) struct Handler(
    pub(super) Arc<ProfileService>,
    pub(super) Option<Arc<Lifecycle>>,
);

impl Handler {
    async fn lifecycle(
        &self,
        operation: impl FnOnce(&Lifecycle) -> Result<Profile, Error> + Send + 'static,
    ) -> Result<Profile, Option<ErrorKind>> {
        let driver = self.1.clone().ok_or(None)?;
        tokio::task::spawn_blocking(move || operation(&driver))
            .await
            .map_err(|_| Some(ErrorKind::Internal))?
            .map_err(|e| Some(e.kind()))
    }

    async fn execute<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&ProfileService) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, ErrorKind> {
        let service = Arc::clone(&self.0);
        tokio::task::spawn_blocking(move || operation(&service))
            .await
            .map_err(|_| ErrorKind::Internal)?
            .map_err(|err| err.kind())
    }
}

impl wire::BrowserProfileService for Handler {
    async fn create(
        &self,
        request: Request<wire::CreateRequest>,
    ) -> Result<Response<wire::BrowserProfile>, Status> {
        let req = request.into_inner();
        let proxy =
            decode_proxy(req.proxy).ok_or_else(|| Status::invalid_argument("invalid proxy"))?;
        self.execute(move |service| {
            service.create(req.profile_id.as_str(), req.display_name.as_str(), proxy)
        })
        .await
        .map(response)
        .map_err(status)
    }

    async fn get(
        &self,
        request: Request<wire::GetRequest>,
    ) -> Result<Response<wire::BrowserProfile>, Status> {
        let req = request.into_inner();
        self.execute(move |service| service.get(req.profile_id.as_str()))
            .await
            .map(response)
            .map_err(status)
    }

    async fn list(
        &self,
        _: Request<wire::ListRequest>,
    ) -> Result<Response<wire::ListResponse>, Status> {
        let profiles = self.execute(ProfileService::list).await.map_err(status)?;
        Ok(Response::new(wire::ListResponse {
            profiles: profiles.into_iter().map(encode_profile).collect(),
        }))
    }

    async fn update(
        &self,
        request: Request<wire::UpdateRequest>,
    ) -> Result<Response<wire::BrowserProfile>, Status> {
        let req = request.into_inner();
        let proxy =
            decode_proxy(req.proxy).ok_or_else(|| Status::invalid_argument("invalid proxy"))?;
        self.execute(move |service| {
            service.update(
                req.profile_id.as_str(),
                req.expected_revision,
                req.display_name.as_str(),
                proxy,
            )
        })
        .await
        .map(response)
        .map_err(status)
    }

    async fn delete(
        &self,
        request: Request<wire::DeleteRequest>,
    ) -> Result<Response<wire::BrowserProfile>, Status> {
        let req = request.into_inner();
        self.execute(move |service| service.delete(req.profile_id.as_str(), req.expected_revision))
            .await
            .map(response)
            .map_err(status)
    }

    async fn start(
        &self,
        request: Request<wire::StartRequest>,
    ) -> Result<Response<wire::BrowserProfile>, Status> {
        let req = request.into_inner();
        self.lifecycle(move |driver| {
            driver.start(
                req.profile_id.as_str(),
                req.expected_revision,
                req.site_key.as_str(),
            )
        })
        .await
        .map(response)
        .map_err(lifecycle_status)
    }

    async fn open_site(
        &self,
        request: Request<wire::OpenSiteRequest>,
    ) -> Result<Response<wire::BrowserProfile>, Status> {
        let req = request.into_inner();
        self.lifecycle(move |driver| {
            driver.open_site(
                req.profile_id.as_str(),
                req.expected_revision,
                req.session_id.as_str(),
                req.site_key.as_str(),
            )
        })
        .await
        .map(response)
        .map_err(lifecycle_status)
    }

    async fn stop(
        &self,
        request: Request<wire::StopRequest>,
    ) -> Result<Response<wire::BrowserProfile>, Status> {
        let req = request.into_inner();
        self.lifecycle(move |driver| {
            driver.stop(
                req.profile_id.as_str(),
                req.expected_revision,
                req.session_id.as_str(),
            )
        })
        .await
        .map(response)
        .map_err(lifecycle_status)
    }
}

fn lifecycle_status(kind: Option<ErrorKind>) -> Status {
    kind.map(status)
        .unwrap_or_else(|| Status::unimplemented("browser lifecycle unavailable"))
}
fn status(kind: ErrorKind) -> Status {
    match kind {
        ErrorKind::Invalid => Status::invalid_argument("invalid profile input"),
        ErrorKind::NotFound => Status::not_found("profile not found"),
        ErrorKind::AlreadyExists => Status::already_exists("profile already exists"),
        ErrorKind::Conflict => Status::aborted("profile revision conflict"),
        ErrorKind::Precondition => Status::failed_precondition("profile precondition failed"),
        ErrorKind::Unavailable => Status::unavailable("profile storage unavailable"),
        ErrorKind::Internal => Status::internal("profile operation failed"),
    }
}

fn decode_proxy(value: Option<wire::ProxySelection>) -> Option<Proxy> {
    let value = value?;
    match value.mode {
        wire::ProxyMode::PROXY_MODE_DIRECT if value.node_ref.is_empty() => Some(Proxy::Direct),
        wire::ProxyMode::PROXY_MODE_CLASH if !value.node_ref.is_empty() => {
            Some(Proxy::Clash(value.node_ref.to_string()))
        }
        _ => None,
    }
}

fn response(profile: Profile) -> Response<wire::BrowserProfile> {
    Response::new(encode_profile(profile))
}

fn encode_profile(profile: Profile) -> wire::BrowserProfile {
    let proxy = match profile.proxy {
        Proxy::Direct => wire::ProxySelection {
            mode: wire::ProxyMode::PROXY_MODE_DIRECT,
            node_ref: Default::default(),
        },
        Proxy::Clash(node) => wire::ProxySelection {
            mode: wire::ProxyMode::PROXY_MODE_CLASH,
            node_ref: node.into(),
        },
    };
    wire::BrowserProfile {
        profile_id: profile.profile_id.into(),
        display_name: profile.display_name.into(),
        proxy: Some(proxy),
        revision: profile.revision,
        phase: match profile.phase {
            Phase::Stopped => wire::Phase::PHASE_STOPPED,
            Phase::Starting => wire::Phase::PHASE_STARTING,
            Phase::Running => wire::Phase::PHASE_RUNNING,
            Phase::Stopping => wire::Phase::PHASE_STOPPING,
            Phase::Uncertain => wire::Phase::PHASE_UNCERTAIN,
            Phase::Retired => wire::Phase::PHASE_RETIRED,
        },
        session_id: profile.session_id.unwrap_or_default().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_proxy_cannot_fall_back_to_direct() {
        assert_eq!(decode_proxy(None), None);
        for (mode, node) in [
            (wire::ProxyMode::PROXY_MODE_UNSPECIFIED, ""),
            (wire::ProxyMode::from(300), "node"),
            (wire::ProxyMode::PROXY_MODE_DIRECT, "node"),
            (wire::ProxyMode::PROXY_MODE_CLASH, ""),
        ] {
            assert_eq!(
                decode_proxy(Some(wire::ProxySelection {
                    mode,
                    node_ref: node.into(),
                })),
                None
            );
        }
    }
}
