//! The UI only sees owned snapshots and stable errors. Writes are never retried.
use std::{
    net::{Ipv4Addr, SocketAddr},
    time::Duration,
};
use volo_gen::desktop::browser_profile as wire;
use volo_grpc::{Code, Request, Response, Status, metadata::AsciiMetadataValue};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SubscriptionAction {
    #[default]
    Check,
    Disable,
    Hourly,
    SixHours,
    Daily,
    Now,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NodeReport {
    pub nodes: Vec<(String, String)>,
    pub subscription: SubscriptionStatus,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SubscriptionStatus {
    pub available: bool,
    pub interval_minutes: u32,
    pub subscription_failed: bool,
    pub updated_at: u64,
}

pub type Shortcuts = std::collections::BTreeSet<String>;

pub fn default_shortcuts() -> Shortcuts {
    ["doubao", "muse", "douyin", "xiaohongshu"]
        .into_iter()
        .map(String::from)
        .collect()
}

fn encode_shortcuts(keys: Shortcuts) -> wire::SiteShortcuts {
    wire::SiteShortcuts {
        site_keys: keys.into_iter().map(Into::into).collect(),
    }
}

/// Allocate once per draft. Keep the ID across timeouts and reconciliation.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Profile {
    pub profile_id: String,
    pub display_name: String,
    pub proxy: Proxy,
    pub proxy_failure: Option<ProxyFailure>,
    pub extensions: Extensions,
    pub shortcuts: Shortcuts,
    pub extension_state: ExtensionState,
    pub engine: BrowserEngine,
    pub revision: i64,
    pub phase: Phase,
    pub session_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProxyFailure {
    Unavailable,
    Timeout,
    Mismatch,
    Controller,
    TunnelClosed,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Extensions {
    pub side_panel: bool,
    pub cookie_bridge: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BrowserEngine {
    #[default]
    Unknown,
    Chrome,
    Chromium,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ExtensionState {
    #[default]
    Off,
    Pending,
    Ready,
    Unavailable,
    SidePanelOnly,
    CookieBridgeOnly,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Proxy {
    Direct,
    Clash(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Stopped,
    Starting,
    Running,
    Stopping,
    Uncertain,
    Retired,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ClientError {
    #[error("invalid profile input")]
    Invalid,
    #[error("profile not found")]
    NotFound,
    #[error("profile already exists")]
    AlreadyExists,
    #[error("profile revision conflict")]
    Conflict,
    #[error("profile precondition failed")]
    Precondition,
    #[error("management service unavailable")]
    Unavailable,
    #[error("invalid management credential")]
    Unauthenticated,
    #[error("management permission denied")]
    PermissionDenied,
    #[error("operation not implemented")]
    Unimplemented,
    #[error("management request timed out")]
    Timeout,
    #[error("management request failed")]
    Internal,
}

#[derive(Clone)]
pub struct Client {
    rpc: wire::BrowserProfileServiceClient,
    authorization: Option<AsciiMetadataValue>,
}

impl Client {
    pub fn new(port: u16, token: String) -> Self {
        let rpc = wire::BrowserProfileServiceClientBuilder::new("media-desktop-management")
            .address(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
            .build();
        let authorization = if token.is_empty() {
            None
        } else {
            AsciiMetadataValue::from_str(&format!("Bearer {token}"))
                .ok()
                .map(|mut value| {
                    value.set_sensitive(true);
                    value
                })
        };
        Self { rpc, authorization }
    }

    fn request<T>(&self, body: T) -> Request<T> {
        let mut request = Request::new(body);
        if let Some(value) = &self.authorization {
            request
                .metadata_mut()
                .insert("authorization", value.clone());
        }
        request
    }

    pub async fn create(
        &self,
        profile_id: &str,
        display_name: &str,
        proxy: Proxy,
    ) -> Result<Profile, ClientError> {
        self.create_configured(profile_id, display_name, proxy, None, None)
            .await
    }

    pub async fn create_with_extensions(
        &self,
        profile_id: &str,
        display_name: &str,
        proxy: Proxy,
        extensions: Extensions,
    ) -> Result<Profile, ClientError> {
        self.create_configured(profile_id, display_name, proxy, Some(extensions), None)
            .await
    }

    pub async fn create_configured(
        &self,
        profile_id: &str,
        display_name: &str,
        proxy: Proxy,
        extensions: Option<Extensions>,
        shortcuts: Option<Shortcuts>,
    ) -> Result<Profile, ClientError> {
        let request = self.request(wire::CreateRequest {
            profile_id: profile_id.to_owned().into(),
            display_name: display_name.to_owned().into(),
            proxy: Some(encode_proxy(proxy)),
            extensions: extensions.map(encode_extensions),
            shortcuts: shortcuts.map(encode_shortcuts),
        });
        decode_profile(call(self.rpc.create(request)).await?)
    }

    pub async fn get(&self, profile_id: &str) -> Result<Profile, ClientError> {
        let request = self.request(wire::GetRequest {
            profile_id: profile_id.to_owned().into(),
        });
        decode_profile(call(self.rpc.get(request)).await?)
    }

    pub async fn list(&self) -> Result<Vec<Profile>, ClientError> {
        let request = self.request(wire::ListRequest {});
        call(self.rpc.list(request))
            .await?
            .profiles
            .into_iter()
            .map(decode_profile)
            .collect()
    }

    pub async fn refresh_proxy_nodes(&self) -> Result<Vec<(String, String)>, ClientError> {
        Ok(self
            .sync_proxy_nodes(SubscriptionAction::Check)
            .await?
            .nodes)
    }

    pub async fn sync_proxy_nodes(
        &self,
        action: SubscriptionAction,
    ) -> Result<NodeReport, ClientError> {
        use wire::SubscriptionAction as Raw;
        let action = match action {
            SubscriptionAction::Check => Raw::SUBSCRIPTION_ACTION_CHECK,
            SubscriptionAction::Disable => Raw::SUBSCRIPTION_ACTION_DISABLE,
            SubscriptionAction::Hourly => Raw::SUBSCRIPTION_ACTION_HOURLY,
            SubscriptionAction::SixHours => Raw::SUBSCRIPTION_ACTION_SIX_HOURS,
            SubscriptionAction::Daily => Raw::SUBSCRIPTION_ACTION_DAILY,
            SubscriptionAction::Now => Raw::SUBSCRIPTION_ACTION_NOW,
        };
        let request = self.request(wire::RefreshProxyNodesRequest { action });
        let response = timed_call(
            self.rpc.refresh_proxy_nodes(request),
            Duration::from_secs(23),
        )
        .await?;
        let nodes = response
            .nodes
            .into_iter()
            .map(|node| (node.node_ref.to_string(), node.display_name.to_string()))
            .collect();
        Ok(NodeReport {
            nodes,
            subscription: SubscriptionStatus {
                available: response.subscription_available,
                interval_minutes: response.interval_minutes,
                subscription_failed: response.subscription_failed,
                updated_at: response.updated_at,
            },
        })
    }

    pub async fn update(
        &self,
        profile_id: &str,
        expected_revision: i64,
        display_name: &str,
        proxy: Proxy,
    ) -> Result<Profile, ClientError> {
        self.update_configured(
            profile_id,
            expected_revision,
            display_name,
            proxy,
            None,
            None,
        )
        .await
    }

    pub async fn update_with_extensions(
        &self,
        profile_id: &str,
        expected_revision: i64,
        display_name: &str,
        proxy: Proxy,
        extensions: Extensions,
    ) -> Result<Profile, ClientError> {
        self.update_configured(
            profile_id,
            expected_revision,
            display_name,
            proxy,
            Some(extensions),
            None,
        )
        .await
    }

    pub async fn update_configured(
        &self,
        profile_id: &str,
        expected_revision: i64,
        display_name: &str,
        proxy: Proxy,
        extensions: Option<Extensions>,
        shortcuts: Option<Shortcuts>,
    ) -> Result<Profile, ClientError> {
        let request = self.request(wire::UpdateRequest {
            profile_id: profile_id.to_owned().into(),
            expected_revision,
            display_name: display_name.to_owned().into(),
            proxy: Some(encode_proxy(proxy)),
            extensions: extensions.map(encode_extensions),
            shortcuts: shortcuts.map(encode_shortcuts),
        });
        decode_profile(call(self.rpc.update(request)).await?)
    }

    pub async fn delete(
        &self,
        profile_id: &str,
        expected_revision: i64,
    ) -> Result<Profile, ClientError> {
        let request = self.request(wire::DeleteRequest {
            profile_id: profile_id.to_owned().into(),
            expected_revision,
        });
        decode_profile(call(self.rpc.delete(request)).await?)
    }

    pub async fn start(
        &self,
        profile_id: &str,
        expected_revision: i64,
    ) -> Result<Profile, ClientError> {
        self.open(profile_id, expected_revision, "", "doubao").await
    }

    pub async fn open(
        &self,
        profile_id: &str,
        expected_revision: i64,
        session_id: &str,
        site: &str,
    ) -> Result<Profile, ClientError> {
        if !session_id.is_empty() {
            let request = self.request(wire::OpenSiteRequest {
                profile_id: profile_id.to_owned().into(),
                expected_revision,
                session_id: session_id.to_owned().into(),
                site_key: site.to_owned().into(),
            });
            return decode_profile(call(self.rpc.open_site(request)).await?);
        }
        let request = self.request(wire::StartRequest {
            profile_id: profile_id.to_owned().into(),
            expected_revision,
            site_key: site.to_owned().into(),
        });
        decode_profile(call(self.rpc.start(request)).await?)
    }

    pub async fn stop(
        &self,
        profile_id: &str,
        expected_revision: i64,
        session_id: &str,
    ) -> Result<Profile, ClientError> {
        let request = self.request(wire::StopRequest {
            profile_id: profile_id.to_owned().into(),
            expected_revision,
            session_id: session_id.to_owned().into(),
        });
        decode_profile(call(self.rpc.stop(request)).await?)
    }
}

async fn call<T>(rpc: impl Future<Output = Result<Response<T>, Status>>) -> Result<T, ClientError> {
    timed_call(rpc, Duration::from_secs(3)).await
}

async fn timed_call<T>(
    rpc: impl Future<Output = Result<Response<T>, Status>>,
    timeout: Duration,
) -> Result<T, ClientError> {
    tokio::time::timeout(timeout, rpc)
        .await
        .map_err(|_| ClientError::Timeout)?
        .map(Response::into_inner)
        .map_err(|status| match status.code() {
            Code::InvalidArgument => ClientError::Invalid,
            Code::NotFound => ClientError::NotFound,
            Code::AlreadyExists => ClientError::AlreadyExists,
            Code::Aborted => ClientError::Conflict,
            Code::FailedPrecondition => ClientError::Precondition,
            Code::Unavailable | Code::Unknown | Code::Cancelled => ClientError::Unavailable,
            Code::Unauthenticated => ClientError::Unauthenticated,
            Code::PermissionDenied => ClientError::PermissionDenied,
            Code::Unimplemented => ClientError::Unimplemented,
            Code::DeadlineExceeded => ClientError::Timeout,
            _ => ClientError::Internal,
        })
}

fn encode_extensions(value: Extensions) -> wire::Extensions {
    wire::Extensions {
        side_panel: value.side_panel,
        cookie_bridge: value.cookie_bridge,
    }
}

fn encode_proxy(proxy: Proxy) -> wire::ProxySelection {
    match proxy {
        Proxy::Direct => wire::ProxySelection {
            mode: wire::ProxyMode::PROXY_MODE_DIRECT,
            node_ref: Default::default(),
        },
        Proxy::Clash(node) => wire::ProxySelection {
            mode: wire::ProxyMode::PROXY_MODE_CLASH,
            node_ref: node.into(),
        },
    }
}

fn decode_profile(value: wire::BrowserProfile) -> Result<Profile, ClientError> {
    let selection = value.proxy.ok_or(ClientError::Internal)?;
    let proxy = match selection.mode {
        wire::ProxyMode::PROXY_MODE_DIRECT if selection.node_ref.is_empty() => Proxy::Direct,
        wire::ProxyMode::PROXY_MODE_CLASH if !selection.node_ref.is_empty() => {
            Proxy::Clash(selection.node_ref.to_string())
        }
        _ => return Err(ClientError::Internal),
    };
    let phase = match value.phase {
        wire::Phase::PHASE_STOPPED => Phase::Stopped,
        wire::Phase::PHASE_STARTING => Phase::Starting,
        wire::Phase::PHASE_RUNNING => Phase::Running,
        wire::Phase::PHASE_STOPPING => Phase::Stopping,
        wire::Phase::PHASE_UNCERTAIN => Phase::Uncertain,
        wire::Phase::PHASE_RETIRED => Phase::Retired,
        _ => return Err(ClientError::Internal),
    };
    let session_id = (!value.session_id.is_empty()).then(|| value.session_id.to_string());
    if session_id.is_some() == matches!(phase, Phase::Stopped | Phase::Retired) {
        return Err(ClientError::Internal);
    }
    let extensions = value.extensions.unwrap_or_default();
    let extensions = Extensions {
        side_panel: extensions.side_panel,
        cookie_bridge: extensions.cookie_bridge,
    };
    let enabled = extensions.side_panel || extensions.cookie_bridge;
    let both_running = extensions.side_panel && extensions.cookie_bridge && phase == Phase::Running;
    let extension_state = match value.extension_state {
        wire::ExtensionState::EXTENSION_STATE_SIDE_PANEL_ONLY if both_running => {
            ExtensionState::SidePanelOnly
        }
        wire::ExtensionState::EXTENSION_STATE_COOKIE_BRIDGE_ONLY if both_running => {
            ExtensionState::CookieBridgeOnly
        }
        wire::ExtensionState::EXTENSION_STATE_OFF if !enabled => ExtensionState::Off,
        wire::ExtensionState::EXTENSION_STATE_PENDING if enabled => ExtensionState::Pending,
        wire::ExtensionState::EXTENSION_STATE_READY if enabled && phase == Phase::Running => {
            ExtensionState::Ready
        }
        wire::ExtensionState::EXTENSION_STATE_UNAVAILABLE if enabled => ExtensionState::Unavailable,
        _ => return Err(ClientError::Internal),
    };
    let proxy_failure = match value.proxy_failure {
        wire::ProxyFailure::PROXY_FAILURE_NONE => None,
        wire::ProxyFailure::PROXY_FAILURE_UNAVAILABLE => Some(ProxyFailure::Unavailable),
        wire::ProxyFailure::PROXY_FAILURE_TIMEOUT => Some(ProxyFailure::Timeout),
        wire::ProxyFailure::PROXY_FAILURE_MISMATCH => Some(ProxyFailure::Mismatch),
        wire::ProxyFailure::PROXY_FAILURE_CONTROLLER => Some(ProxyFailure::Controller),
        wire::ProxyFailure::PROXY_FAILURE_TUNNEL_CLOSED => Some(ProxyFailure::TunnelClosed),
        _ => return Err(ClientError::Internal),
    };
    if proxy_failure.is_some() && (phase != Phase::Stopped || proxy == Proxy::Direct) {
        return Err(ClientError::Internal);
    }
    Ok(Profile {
        proxy_failure,
        shortcuts: value
            .shortcuts
            .map(|sites| sites.site_keys.into_iter().map(|s| s.to_string()).collect())
            .unwrap_or_else(default_shortcuts),
        extensions,
        extension_state,
        engine: match value.engine {
            wire::BrowserEngine::BROWSER_ENGINE_CHROME => BrowserEngine::Chrome,
            wire::BrowserEngine::BROWSER_ENGINE_CHROMIUM => BrowserEngine::Chromium,
            _ => BrowserEngine::Unknown,
        },
        profile_id: value.profile_id.to_string(),
        display_name: value.display_name.to_string(),
        proxy,
        revision: value.revision,
        phase,
        session_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn request_debug_redacts_credentials() {
        let token = "abc9".repeat(16);
        let client = Client::new(1, token.clone());
        let request = client.clone().request(wire::ListRequest {});
        assert!(
            request
                .metadata()
                .get("authorization")
                .is_some_and(AsciiMetadataValue::is_sensitive)
        );
        assert!(!format!("{request:?}").contains(&token));
        let anonymous = Client::new(1, String::new()).request(wire::ListRequest {});
        assert!(anonymous.metadata().get("authorization").is_none());
    }

    #[test]
    fn legacy_replies_default_to_off_and_invalid_readiness_is_rejected() -> Result<(), ClientError>
    {
        let mut reply = wire::BrowserProfile {
            profile_id: new_id().into(),
            display_name: "legacy".into(),
            revision: 1,
            proxy: Some(encode_proxy(Proxy::Direct)),
            phase: wire::Phase::PHASE_STOPPED,
            ..Default::default()
        };
        let legacy = decode_profile(reply.clone())?;
        assert_eq!(legacy.engine, BrowserEngine::Unknown);
        assert_eq!(legacy.extensions, Extensions::default());
        assert_eq!(legacy.extension_state, ExtensionState::Off);
        reply.extension_state = wire::ExtensionState::from(99);
        assert_eq!(decode_profile(reply.clone()), Err(ClientError::Internal));
        reply.extensions = Some(encode_extensions(Extensions {
            side_panel: true,
            cookie_bridge: false,
        }));
        reply.extension_state = wire::ExtensionState::EXTENSION_STATE_READY;
        assert_eq!(decode_profile(reply.clone()), Err(ClientError::Internal));
        reply.phase = wire::Phase::PHASE_RUNNING;
        reply.session_id = new_id().into();
        reply.extension_state = wire::ExtensionState::EXTENSION_STATE_SIDE_PANEL_ONLY;
        assert_eq!(decode_profile(reply.clone()), Err(ClientError::Internal));
        reply.extensions = Some(encode_extensions(Extensions {
            side_panel: true,
            cookie_bridge: true,
        }));
        assert_eq!(
            decode_profile(reply.clone())?.extension_state,
            ExtensionState::SidePanelOnly
        );
        reply.extension_state = wire::ExtensionState::EXTENSION_STATE_COOKIE_BRIDGE_ONLY;
        assert_eq!(
            decode_profile(reply)?.extension_state,
            ExtensionState::CookieBridgeOnly
        );
        Ok(())
    }

    #[test]
    fn malformed_replies_are_not_rendered_as_stopped_or_direct() {
        let mut reply = wire::BrowserProfile {
            profile_id: new_id().into(),
            display_name: "example".into(),
            revision: 1,
            phase: wire::Phase::PHASE_STOPPED,
            ..Default::default()
        };
        assert_eq!(decode_profile(reply.clone()), Err(ClientError::Internal));
        reply.proxy = Some(encode_proxy(Proxy::Direct));
        reply.phase = wire::Phase::from(99);
        assert_eq!(decode_profile(reply.clone()), Err(ClientError::Internal));
        reply.phase = wire::Phase::PHASE_RUNNING;
        assert_eq!(decode_profile(reply), Err(ClientError::Internal));
    }
}
