use health_handler::LocalServer;
use std::{env, error::Error};
use tokio::runtime::Builder;

type AppResult = Result<(), Box<dyn Error + Send + Sync>>;

fn main() -> AppResult {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let smoke = match args.as_slice() {
        [] => false,
        [arg] if arg == "--smoke" => true,
        _ => return Err("usage: media-desktop [--smoke]".into()),
    };
    let runtime = Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let server = runtime.block_on(LocalServer::start())?;
    let port = server.port();
    let result = if smoke {
        runtime.block_on(probe(port))
    } else {
        desktop_ui::run(port).map_err(Into::into)
    };
    runtime.block_on(server.shutdown())?;
    result
}

async fn probe(port: u16) -> AppResult {
    let report = health_client::check(port, "").await?;
    println!(
        "Serving media-desktop {} on 127.0.0.1:{port} via Volo gRPC ({:.2} ms)",
        report.version,
        report.elapsed.as_secs_f64() * 1000.0
    );
    Ok(())
}
