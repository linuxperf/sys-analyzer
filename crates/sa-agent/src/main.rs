use clap::Parser;
use sa_agent::{Agent, Config};
use tokio::signal::unix::{SignalKind, signal};
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let agent = Agent::new(Config::parse())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let shutdown = CancellationToken::new();
    let runner = agent.run_until(shutdown.clone());
    let signal = async {
        interrupt.recv().await;
        shutdown.cancel();
    };
    tokio::join!(runner, signal);
    Ok(())
}
