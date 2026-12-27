use health_client::{ProbeError, check};
use health_handler::LocalServer;

#[tokio::test]
async fn round_trip_and_shutdown() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let server = LocalServer::start().await?;
    let port = server.port();
    assert_eq!(check(port, "").await?.version, env!("CARGO_PKG_VERSION"));
    assert!(matches!(
        check(port, "other").await,
        Err(ProbeError::UnknownService)
    ));
    server.shutdown().await?;
    assert!(matches!(
        check(port, "").await,
        Err(ProbeError::Transport(_))
    ));
    Ok(())
}
