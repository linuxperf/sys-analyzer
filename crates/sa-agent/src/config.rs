use clap::Parser;
use std::time::Duration;

#[derive(Clone, Debug, Parser)]
#[command(version, about = "Connect a sys-analyzer Agent to a Controller")]
pub struct Config {
    #[arg(
        long,
        env = "SA_AGENT_CONTROLLER",
        default_value = "http://127.0.0.1:50051"
    )]
    pub controller: String,

    #[arg(long, env = "SA_AGENT_ID")]
    pub agent_id: Option<String>,

    #[arg(long, env = "SA_AGENT_HEARTBEAT_INTERVAL", default_value = "10s", value_parser = humantime::parse_duration)]
    pub heartbeat_interval: Duration,

    #[arg(long, env = "SA_AGENT_MAX_CONCURRENCY", default_value_t = 8)]
    pub max_concurrency: u32,

    #[arg(long, env = "SA_AGENT_RECONNECT_INITIAL_DELAY", default_value = "1s", value_parser = humantime::parse_duration)]
    pub reconnect_initial_delay: Duration,

    #[arg(long, env = "SA_AGENT_RECONNECT_MAX_DELAY", default_value = "30s", value_parser = humantime::parse_duration)]
    pub reconnect_max_delay: Duration,
}
