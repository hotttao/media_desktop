//! Outbound adapter. Views receive owned values and stable errors only.
use std::{
    net::{Ipv4Addr, SocketAddr},
    time::{Duration, Instant},
};
use volo_gen::desktop::health::{CheckRequest, HealthServiceClientBuilder};
use volo_grpc::Code;

#[derive(Clone, Debug)]
pub struct Report {
    pub version: String,
    pub elapsed: Duration,
}

#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    #[error("local RPC timed out")]
    Timeout,
    #[error("unknown service")]
    UnknownService,
    #[error("local RPC is not serving")]
    NotServing,
    #[error("local RPC unavailable")]
    Transport(#[source] Box<dyn std::error::Error + Send + Sync>),
}

pub async fn check(port: u16, service: &str) -> Result<Report, ProbeError> {
    let started = Instant::now();
    let client = HealthServiceClientBuilder::new("media-desktop")
        .address(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
        .build();
    let request = CheckRequest {
        service: service.to_owned().into(),
    };
    let reply = tokio::time::timeout(Duration::from_secs(3), client.check(request))
        .await
        .map_err(|_| ProbeError::Timeout)?
        .map_err(|status| match status.code() {
            Code::NotFound => ProbeError::UnknownService,
            _ => ProbeError::Transport(Box::new(status)),
        })?
        .into_inner();
    if !reply.serving {
        return Err(ProbeError::NotServing);
    }
    Ok(Report {
        version: reply.version.to_string(),
        elapsed: started.elapsed(),
    })
}
