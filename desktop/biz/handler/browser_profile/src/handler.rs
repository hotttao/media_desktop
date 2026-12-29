use profile_service::{Error, ErrorKind, Extensions, Phase, Profile, ProfileService, Proxy};
use std::sync::Arc;
use volo_gen::desktop::browser_profile as wire;
use volo_grpc::{Request, Response, Status};

use browser_lifecycle::{ExtensionState, Lifecycle};
pub(super) struct Handler(
    pub(super) Arc<ProfileService>,
    pub(super) Option<Arc<Lifecycle>>,
);

impl Handler {
    async fn lifecycle(
        &self,
        operation: impl FnOnce(&Lifecycle) -> Result<Profile, Error> + Send + 'static,
    ) -> Result<Response<wire::BrowserProfile>, Option<ErrorKind>> {
        let driver = self.1.clone().ok_or(None)?;
        tokio::task::spawn_blocking(move || {
            operation(&driver).map(|profile| encode_profile(profile, Some(&driver)))
        })
        .await
        .map_err(|_| Some(ErrorKind::Internal))?
        .map(Response::new)
        .map_err(|err| Some(err.kind()))
    }

    async fn profile(
        &self,
        operation: impl FnOnce(&ProfileService) -> Result<Profile, Error> + Send + 'static,
    ) -> Result<Response<wire::BrowserProfile>, ErrorKind> {
        self.execute(move |service, lifecycle| {
            operation(service).map(|profile| encode_profile(profile, lifecycle))
        })
        .await
    }

    async fn execute<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&ProfileService, Option<&Lifecycle>) -> Result<T, Error> + Send + 'static,
    ) -> Result<Response<T>, ErrorKind> {
        let service = Arc::clone(&self.0);
        let lifecycle = self.1.clone();
        tokio::task::spawn_blocking(move || operation(&service, lifecycle.as_deref()))
            .await
            .map_err(|_| ErrorKind::Internal)?
            .map(Response::new)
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
        self.profile(move |service| {
            service.create_configured(
                req.profile_id.as_str(),
                req.display_name.as_str(),
                proxy,
                req.extensions.map(decode_extensions).unwrap_or_default(),
                req.shortcuts
                    .map(decode_shortcuts)
                    .transpose()?
                    .unwrap_or_default(),
            )
        })
        .await
        .map_err(status)
    }

    async fn get(
        &self,
        request: Request<wire::GetRequest>,
    ) -> Result<Response<wire::BrowserProfile>, Status> {
        let req = request.into_inner();
        self.profile(move |service| service.get(req.profile_id.as_str()))
            .await
            .map_err(status)
    }

    async fn list(
        &self,
        _: Request<wire::ListRequest>,
    ) -> Result<Response<wire::ListResponse>, Status> {
        self.execute(|service, lifecycle| {
            Ok(wire::ListResponse {
                profiles: service
                    .list()?
                    .into_iter()
                    .map(|profile| encode_profile(profile, lifecycle))
                    .collect(),
            })
        })
        .await
        .map_err(status)
    }

    async fn refresh_proxy_nodes(
        &self,
        request: Request<wire::RefreshProxyNodesRequest>,
    ) -> Result<Response<wire::RefreshProxyNodesResponse>, Status> {
        use profile_service::SubscriptionAction as Op;
        use wire::SubscriptionAction as Raw;
        let action = match request.into_inner().action {
            Raw::SUBSCRIPTION_ACTION_CHECK => Op::Check,
            Raw::SUBSCRIPTION_ACTION_DISABLE => Op::Disable,
            Raw::SUBSCRIPTION_ACTION_HOURLY => Op::Hourly,
            Raw::SUBSCRIPTION_ACTION_SIX_HOURS => Op::SixHours,
            Raw::SUBSCRIPTION_ACTION_DAILY => Op::Daily,
            Raw::SUBSCRIPTION_ACTION_NOW => Op::Now,
            _ => return Err(Status::invalid_argument("invalid subscription action")),
        };
        self.execute(move |service, _| {
            let report = service.sync_proxy_nodes(action)?;
            let nodes = report
                .nodes
                .into_iter()
                .map(|(key, name)| wire::ProxyNode {
                    node_ref: key.into(),
                    display_name: name.into(),
                })
                .collect();
            Ok(wire::RefreshProxyNodesResponse {
                nodes,
                subscription_available: report.subscription_available,
                interval_minutes: report.interval_minutes,
                subscription_failed: report.subscription_failed,
                updated_at: report.updated_at,
            })
        })
        .await
        .map_err(status)
    }

    async fn update(
        &self,
        request: Request<wire::UpdateRequest>,
    ) -> Result<Response<wire::BrowserProfile>, Status> {
        let req = request.into_inner();
        let proxy =
            decode_proxy(req.proxy).ok_or_else(|| Status::invalid_argument("invalid proxy"))?;
        self.profile(move |service| {
            service.update_configured(
                req.profile_id.as_str(),
                req.expected_revision,
                req.display_name.as_str(),
                proxy,
                req.extensions.map(decode_extensions),
                req.shortcuts.map(decode_shortcuts).transpose()?,
            )
        })
        .await
        .map_err(status)
    }

    async fn delete(
        &self,
        request: Request<wire::DeleteRequest>,
    ) -> Result<Response<wire::BrowserProfile>, Status> {
        let req = request.into_inner();
        self.profile(move |service| service.delete(req.profile_id.as_str(), req.expected_revision))
            .await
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

fn decode_shortcuts(value: wire::SiteShortcuts) -> Result<profile_service::Shortcuts, Error> {
    profile_service::Shortcuts::from_keys(value.site_keys.iter().map(|s| s.as_str()))
}

fn decode_extensions(value: wire::Extensions) -> Extensions {
    Extensions {
        side_panel: value.side_panel,
        cookie_bridge: value.cookie_bridge,
    }
}

fn encode_profile(profile: Profile, lifecycle: Option<&Lifecycle>) -> wire::BrowserProfile {
    use browser_lifecycle::{BrowserEngine, ProxyFailure};
    let proxy_failure = match lifecycle.and_then(|owner| owner.proxy_failure(&profile)) {
        None => wire::ProxyFailure::PROXY_FAILURE_NONE,
        Some(ProxyFailure::Unavailable) => wire::ProxyFailure::PROXY_FAILURE_UNAVAILABLE,
        Some(ProxyFailure::Timeout) => wire::ProxyFailure::PROXY_FAILURE_TIMEOUT,
        Some(ProxyFailure::Mismatch) => wire::ProxyFailure::PROXY_FAILURE_MISMATCH,
        Some(ProxyFailure::Controller) => wire::ProxyFailure::PROXY_FAILURE_CONTROLLER,
        Some(ProxyFailure::TunnelClosed) => wire::ProxyFailure::PROXY_FAILURE_TUNNEL_CLOSED,
    };
    let engine = match lifecycle
        .map(|owner| owner.engine(&profile))
        .unwrap_or_default()
    {
        BrowserEngine::Unknown => wire::BrowserEngine::BROWSER_ENGINE_UNKNOWN,
        BrowserEngine::Chrome => wire::BrowserEngine::BROWSER_ENGINE_CHROME,
        BrowserEngine::Chromium => wire::BrowserEngine::BROWSER_ENGINE_CHROMIUM,
    };
    let extension_state = match ExtensionState::observe(&profile, lifecycle) {
        ExtensionState::Off => wire::ExtensionState::EXTENSION_STATE_OFF,
        ExtensionState::Pending => wire::ExtensionState::EXTENSION_STATE_PENDING,
        ExtensionState::Ready => wire::ExtensionState::EXTENSION_STATE_READY,
        ExtensionState::SidePanelOnly => wire::ExtensionState::EXTENSION_STATE_SIDE_PANEL_ONLY,
        ExtensionState::CookieBridgeOnly => {
            wire::ExtensionState::EXTENSION_STATE_COOKIE_BRIDGE_ONLY
        }
        ExtensionState::Unavailable => wire::ExtensionState::EXTENSION_STATE_UNAVAILABLE,
    };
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
        shortcuts: Some(wire::SiteShortcuts {
            site_keys: profile.shortcuts.keys().map(Into::into).collect(),
        }),
        extensions: Some(wire::Extensions {
            side_panel: profile.extensions.side_panel,
            cookie_bridge: profile.extensions.cookie_bridge,
        }),
        extension_state,
        proxy_failure,
        engine,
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
