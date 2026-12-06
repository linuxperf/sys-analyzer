use clap::Parser;
use std::{net::SocketAddr, time::Duration};

#[derive(Clone, Debug, Parser)]
#[command(version, about = "Track sys-analyzer Agents")]
pub struct Config {
    #[arg(
        long,
        env = "SA_CONTROLLER_REST_LISTEN",
        default_value = "127.0.0.1:8080"
    )]
    pub rest_listen: SocketAddr,

    #[arg(
        long,
        env = "SA_CONTROLLER_GRPC_LISTEN",
        default_value = "127.0.0.1:50051"
    )]
    pub grpc_listen: SocketAddr,

    #[arg(long, env = "SA_CONTROLLER_HEARTBEAT_TIMEOUT", default_value = "30s", value_parser = humantime::parse_duration)]
    pub heartbeat_timeout: Duration,

    #[arg(long, env = "SA_CONTROLLER_MAX_AGENTS", default_value_t = 1000)]
    pub max_agents: usize,
}
