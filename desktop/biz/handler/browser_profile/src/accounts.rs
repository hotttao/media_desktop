use account_service::{Error, ErrorKind, Observation, SiteAccount};
use account_verification::Verification;
use std::sync::Arc;
use volo_gen::desktop::site_account as wire;
use volo_grpc::{Request, Response, Status};

pub(super) struct Accounts(pub(super) Arc<Verification>);

impl Accounts {
    async fn execute<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&Verification) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, ErrorKind> {
        let verification = Arc::clone(&self.0);
        tokio::task::spawn_blocking(move || operation(&verification))
            .await
            .map_err(|_| ErrorKind::Internal)?
            .map_err(|err| err.kind())
    }
}

impl wire::SiteAccountService for Accounts {
    async fn inspect(
        &self,
        request: Request<wire::InspectRequest>,
    ) -> Result<Response<wire::Candidate>, Status> {
        let req = request.into_inner();
        let candidate = self
            .execute(move |v| {
                v.inspect(
                    req.profile_id.as_str(),
                    req.session_id.as_str(),
                    req.site_key.as_str(),
                )
            })
            .await
            .map_err(status)?;
        Ok(Response::new(wire::Candidate {
            observation_ref: candidate.observation_ref.into(),
            masked_label: candidate.masked_label.into(),
        }))
    }

    async fn bind(
        &self,
        request: Request<wire::BindRequest>,
    ) -> Result<Response<wire::SiteAccount>, Status> {
        let req = request.into_inner();
        self.execute(move |v| v.bind(req.account_id.as_str(), req.observation_ref.as_str()))
            .await
            .map(response)
            .map_err(status)
    }

    async fn get(
        &self,
        request: Request<wire::GetRequest>,
    ) -> Result<Response<wire::SiteAccount>, Status> {
        let req = request.into_inner();
        self.execute(move |v| v.accounts().get(req.account_id.as_str()))
            .await
            .map(response)
            .map_err(status)
    }

    async fn list(
        &self,
        request: Request<wire::ListRequest>,
    ) -> Result<Response<wire::ListResponse>, Status> {
        let req = request.into_inner();
        let accounts = self
            .execute(move |v| v.accounts().list(req.profile_id.as_str()))
            .await
            .map_err(status)?;
        Ok(Response::new(wire::ListResponse {
            accounts: accounts.into_iter().map(encode).collect(),
        }))
    }

    async fn verify(
        &self,
        request: Request<wire::VerifyRequest>,
    ) -> Result<Response<wire::SiteAccount>, Status> {
        let req = request.into_inner();
        self.execute(move |v| {
            v.verify(
                req.account_id.as_str(),
                req.expected_revision,
                req.session_id.as_str(),
            )
        })
        .await
        .map(response)
        .map_err(status)
    }

    async fn unbind(
        &self,
        request: Request<wire::UnbindRequest>,
    ) -> Result<Response<wire::SiteAccount>, Status> {
        let req = request.into_inner();
        self.execute(move |v| {
            v.accounts()
                .unbind(req.account_id.as_str(), req.expected_revision)
        })
        .await
        .map(response)
        .map_err(status)
    }
}

fn status(kind: ErrorKind) -> Status {
    match kind {
        ErrorKind::Invalid => Status::invalid_argument("invalid account input"),
        ErrorKind::NotFound => Status::not_found("account or profile not found"),
        ErrorKind::AlreadyExists => Status::already_exists("account already bound"),
        ErrorKind::Conflict => Status::aborted("account revision conflict"),
        ErrorKind::Precondition => Status::failed_precondition("account precondition failed"),
        ErrorKind::Unavailable => Status::unavailable("account service unavailable"),
        ErrorKind::Internal => Status::internal("account operation failed"),
    }
}

fn response(value: SiteAccount) -> Response<wire::SiteAccount> {
    Response::new(encode(value))
}

fn encode(value: SiteAccount) -> wire::SiteAccount {
    wire::SiteAccount {
        account_id: value.account_id.into(),
        profile_id: value.profile_id.into(),
        site_key: value.site_key.into(),
        revision: value.revision,
        revoked: value.revoked,
        observed_session_id: value.observed_session_id.into(),
        observed_at_ms: value.observed_at_ms,
        last_observation: match value.last_observation {
            Observation::Matched => wire::Observation::OBSERVATION_MATCHED,
            Observation::Mismatch => wire::Observation::OBSERVATION_MISMATCH,
            Observation::SignedOut => wire::Observation::OBSERVATION_SIGNED_OUT,
            Observation::Unknown => wire::Observation::OBSERVATION_UNKNOWN,
        },
    }
}
