mod agents;
mod config;
mod rest;
mod session;

pub use config::Config;

use agents::Agents;
use anyhow::{Context, ensure};
use parking_lot::Mutex;
use sa_proto::{SESSION_MESSAGE_LIMIT, agent_service_server::AgentServiceServer};
use session::Sessions;
use std::{io, net::SocketAddr, sync::Arc, time::Duration};
use tokio::net::TcpListener;
use tokio_stream::wrappers::TcpListenerStream;
use tokio_util::sync::CancellationToken;
use tonic::transport::Server;

type AgentStore = Arc<Mutex<Agents>>;

pub struct Controller {
    rest: TcpListener,
    grpc: TcpListener,
    agents: AgentStore,
    heartbeat_timeout: Duration,
}

impl Controller {
    pub async fn bind(config: Config) -> anyhow::Result<Self> {
        ensure!(
            !config.heartbeat_timeout.is_zero(),
            "heartbeat timeout must be positive"
        );
        let rest = TcpListener::bind(config.rest_listen)
            .await
            .context("bind REST listener")?;
        let grpc = TcpListener::bind(config.grpc_listen)
            .await
            .context("bind gRPC listener")?;
        let agents = Arc::new(Mutex::new(Agents::new(config.max_agents)));
        Ok(Self {
            rest,
            grpc,
            agents,
            heartbeat_timeout: config.heartbeat_timeout,
        })
    }

    pub fn rest_addr(&self) -> io::Result<SocketAddr> {
        self.rest.local_addr()
    }

    pub fn grpc_addr(&self) -> io::Result<SocketAddr> {
        self.grpc.local_addr()
    }

    pub async fn serve_until(self, shutdown: CancellationToken) -> anyhow::Result<()> {
        let rest_addr = self.rest_addr()?;
        let grpc_addr = self.grpc_addr()?;
        tracing::info!(rest = %rest_addr, grpc = %grpc_addr, "Controller listening");
        let sessions = Sessions {
            agents: self.agents.clone(),
            heartbeat_timeout: self.heartbeat_timeout,
            shutdown: shutdown.clone(),
        };
        let service = AgentServiceServer::new(sessions)
            .max_encoding_message_size(SESSION_MESSAGE_LIMIT)
            .max_decoding_message_size(SESSION_MESSAGE_LIMIT);
        let grpc_server = Server::builder().add_service(service);
        let grpc = grpc_server.serve_with_incoming_shutdown(
            TcpListenerStream::new(self.grpc),
            shutdown.clone().cancelled_owned(),
        );
        let rest = axum::serve(self.rest, rest::router(self.agents))
            .with_graceful_shutdown(shutdown.cancelled_owned());

        tokio::try_join!(async { rest.await.context("REST server") }, async {
            grpc.await.context("gRPC server")
        })
        .map(|((), ())| ())
    }
}
