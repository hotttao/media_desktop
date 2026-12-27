//! The UI only sees owned snapshots and stable errors. Writes are never retried.
use std::{
    net::{Ipv4Addr, SocketAddr},
    time::Duration,
};
use volo_gen::desktop::site_account as wire;
use volo_grpc::{Code, Request, Response, Status, metadata::AsciiMetadataValue};

#[derive(Clone, Eq, PartialEq)]
pub struct Candidate {
    pub observation_ref: String,
    pub masked_label: String,
}

impl std::fmt::Debug for Candidate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Candidate").finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct SiteAccount {
    pub account_id: String,
    pub profile_id: String,
    pub site_key: String,
    pub revision: i64,
    pub revoked: bool,
    pub observed_session_id: String,
    pub last_observation: Observation,
    pub observed_at_ms: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Observation {
    Matched,
    SignedOut,
    Mismatch,
    Unknown,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ClientError {
    #[error("invalid site account input")]
    Invalid,
    #[error("site account not found")]
    NotFound,
    #[error("site account already exists")]
    AlreadyExists,
    #[error("site account revision conflict")]
    Conflict,
    #[error("site account precondition failed")]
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
    rpc: wire::SiteAccountServiceClient,
    authorization: Option<AsciiMetadataValue>,
}

impl Client {
    pub fn new(port: u16, token: String) -> Self {
        let rpc = wire::SiteAccountServiceClientBuilder::new("media-desktop-management")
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

    pub async fn inspect(
        &self,
        profile_id: &str,
        session_id: &str,
        site_key: &str,
    ) -> Result<Candidate, ClientError> {
        let request = self.request(wire::InspectRequest {
            profile_id: profile_id.to_owned().into(),
            session_id: session_id.to_owned().into(),
            site_key: site_key.to_owned().into(),
        });
        let result = call(self.rpc.inspect(request)).await?;
        if result.observation_ref.is_empty() || result.masked_label.is_empty() {
            return Err(ClientError::Internal);
        }
        Ok(Candidate {
            observation_ref: result.observation_ref.to_string(),
            masked_label: result.masked_label.to_string(),
        })
    }

    pub async fn bind(
        &self,
        account_id: &str,
        observation_ref: &str,
    ) -> Result<SiteAccount, ClientError> {
        let request = self.request(wire::BindRequest {
            account_id: account_id.to_owned().into(),
            observation_ref: observation_ref.to_owned().into(),
        });
        decode(call(self.rpc.bind(request)).await?)
    }

    pub async fn get(&self, account_id: &str) -> Result<SiteAccount, ClientError> {
        let request = self.request(wire::GetRequest {
            account_id: account_id.to_owned().into(),
        });
        decode(call(self.rpc.get(request)).await?)
    }

    pub async fn list(&self, profile_id: &str) -> Result<Vec<SiteAccount>, ClientError> {
        let request = self.request(wire::ListRequest {
            profile_id: profile_id.to_owned().into(),
        });
        call(self.rpc.list(request))
            .await?
            .accounts
            .into_iter()
            .map(decode)
            .collect()
    }

    pub async fn verify(
        &self,
        account_id: &str,
        expected_revision: i64,
        session_id: &str,
    ) -> Result<SiteAccount, ClientError> {
        let request = self.request(wire::VerifyRequest {
            account_id: account_id.to_owned().into(),
            expected_revision,
            session_id: session_id.to_owned().into(),
        });
        decode(call(self.rpc.verify(request)).await?)
    }

    pub async fn unbind(
        &self,
        account_id: &str,
        expected_revision: i64,
    ) -> Result<SiteAccount, ClientError> {
        let request = self.request(wire::UnbindRequest {
            account_id: account_id.to_owned().into(),
            expected_revision,
        });
        decode(call(self.rpc.unbind(request)).await?)
    }
}

async fn call<T>(rpc: impl Future<Output = Result<Response<T>, Status>>) -> Result<T, ClientError> {
    tokio::time::timeout(Duration::from_secs(10), rpc)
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

fn decode(account: wire::SiteAccount) -> Result<SiteAccount, ClientError> {
    Ok(SiteAccount {
        account_id: account.account_id.to_string(),
        profile_id: account.profile_id.to_string(),
        site_key: account.site_key.to_string(),
        revision: account.revision,
        revoked: account.revoked,
        observed_session_id: account.observed_session_id.to_string(),
        observed_at_ms: account.observed_at_ms,
        last_observation: match account.last_observation {
            wire::Observation::OBSERVATION_MATCHED => Observation::Matched,
            wire::Observation::OBSERVATION_MISMATCH => Observation::Mismatch,
            wire::Observation::OBSERVATION_SIGNED_OUT => Observation::SignedOut,
            wire::Observation::OBSERVATION_UNKNOWN => Observation::Unknown,
            _ => return Err(ClientError::Internal),
        },
    })
}
