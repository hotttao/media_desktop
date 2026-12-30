mod browsers;
mod catalog;
mod clash;
mod config;
mod images;
mod infra;
mod management;

use health_handler::LocalServer;
use std::{env, error::Error};
use tokio::runtime::Builder;

type AppError = Box<dyn Error + Send + Sync>;
type AppResult = Result<(), AppError>;

fn main() -> AppResult {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let smoke = match args.as_slice() {
        [] => false,
        [arg] if arg == "--smoke" => true,
        [arg] if arg == "--worker-once" => return catalog::run(),
        [arg] if arg == "--muse-worker" || arg == "--muse-once" => {
            return catalog::muse::run(arg == "--muse-once");
        }
        _ => {
            return Err(
                "usage: media-desktop [--smoke | --worker-once | --muse-worker | --muse-once]"
                    .into(),
            );
        }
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
        run_desktop(&runtime, port)
    };
    runtime.block_on(server.shutdown())?;
    result
}

fn run_desktop(runtime: &tokio::runtime::Runtime, health_port: u16) -> AppResult {
    let boot = config::data_root()
        .map_err(AppError::from)
        .and_then(|root| runtime.block_on(management::start(root)));
    match boot {
        Ok(app) => {
            let result = desktop_ui::run(
                health_port,
                Some(app.client.clone()),
                Some(app.accounts.clone()),
                app.infra_client(),
                app.images.clone(),
            );
            catalog::images::shutdown();
            runtime.block_on(app.shutdown())?;
            result.map_err(Into::into)
        }
        Err(error) => {
            eprintln!("配置管理启动失败，保留本机健康检查。{error}");
            desktop_ui::run(health_port, None, None, None, None).map_err(Into::into)
        }
    }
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
