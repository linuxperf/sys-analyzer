use clap::Parser;
use sa_controller::{Config, Controller};
use tokio::signal::unix::{SignalKind, signal};
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let controller = Controller::bind(Config::parse()).await?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let shutdown = CancellationToken::new();
    let server = controller.serve_until(shutdown.clone());
    tokio::pin!(server);
    tokio::select! {
        result = &mut server => result,
        _ = interrupt.recv() => {
            shutdown.cancel();
            server.await
        }
    }
}
