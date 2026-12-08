mod backoff;
mod config;

pub use config::Config;

use anyhow::{Context, ensure};
use backoff::Backoff;
use futures_util::{StreamExt, stream::once};
use nix::sys::utsname::uname;
use sa_proto::{
    AgentMessage, ControllerMessage, Heartbeat, Registration, SESSION_MESSAGE_LIMIT, agent_message,
    agent_service_client::AgentServiceClient, controller_message, valid_agent_id,
};
use std::time::{Duration, SystemTime};
use tokio::time::{Instant, MissedTickBehavior, interval_at, sleep, timeout};
use tokio_stream::wrappers::IntervalStream;
use tokio_util::sync::CancellationToken;
use tonic::{Streaming, transport::Endpoint};
use uuid::Uuid;

const REGISTRATION_TIMEOUT: Duration = Duration::from_secs(10);

pub struct Agent {
    endpoint: Endpoint,
    registration: Registration,
    heartbeat_interval: Duration,
    backoff: Backoff,
}

impl Agent {
    pub fn new(config: Config) -> anyhow::Result<Self> {
        ensure!(
            !config.heartbeat_interval.is_zero()
                && Instant::now()
                    .checked_add(config.heartbeat_interval)
                    .is_some(),
            "heartbeat interval must be positive and fit the monotonic clock"
        );
        ensure!(
            !config.reconnect_initial_delay.is_zero()
                && config.reconnect_initial_delay <= config.reconnect_max_delay,
            "reconnect delays must satisfy 0 < initial <= maximum"
        );
        ensure!(
            config.max_concurrency > 0,
            "maximum concurrency must be positive"
        );

        let uri: tonic::codegen::http::Uri = config
            .controller
            .parse()
            .context("invalid Controller URL")?;
        ensure!(
            uri.scheme_str() == Some("http") && uri.host().is_some(),
            "Controller URL must be an absolute http URL"
        );
        let endpoint = Endpoint::from(uri)
            .http2_keep_alive_interval(REGISTRATION_TIMEOUT)
            .keep_alive_timeout(REGISTRATION_TIMEOUT);

        let host = uname().context("read host metadata")?;
        let hostname = host.nodename().to_string_lossy().into_owned();
        let agent_id = config.agent_id.unwrap_or_else(|| hostname.clone());
        ensure!(valid_agent_id(&agent_id), "invalid Agent ID");

        let registration = Registration {
            agent_id,
            instance_id: Uuid::new_v4().to_string(),
            hostname,
            os: host.sysname().to_string_lossy().into_owned(),
            kernel_version: host.release().to_string_lossy().into_owned(),
            agent_version: env!("CARGO_PKG_VERSION").to_owned(),
            max_concurrency: config.max_concurrency,
        };
        let backoff = Backoff::new(config.reconnect_initial_delay, config.reconnect_max_delay);
        Ok(Self {
            endpoint,
            registration,
            heartbeat_interval: config.heartbeat_interval,
            backoff,
        })
    }

    pub async fn run_until(mut self, shutdown: CancellationToken) {
        loop {
            let result = tokio::select! {
                _ = shutdown.cancelled() => return,
                result = self.run_session() => result,
            };

            let delay = self.backoff.next_delay();
            match result {
                Ok(()) => tracing::info!(?delay, "Agent Session closed; reconnecting"),
                Err(error) => tracing::warn!(%error, ?delay, "Agent Session failed; reconnecting"),
            }
            tokio::select! {
                _ = shutdown.cancelled() => return,
                _ = sleep(delay) => {}
            }
        }
    }

    async fn run_session(&mut self) -> anyhow::Result<()> {
        let outbound_closed = CancellationToken::new();
        let _close_outbound = outbound_closed.clone().drop_guard();
        let mut inbound = timeout(REGISTRATION_TIMEOUT, self.register(outbound_closed))
            .await
            .context("timed out registering with Controller")??;
        self.backoff.reset();
        tracing::info!(agent_id = %self.registration.agent_id, "Agent registration accepted");

        while inbound.message().await?.is_some() {}
        Ok(())
    }

    async fn register(
        &self,
        outbound_closed: CancellationToken,
    ) -> anyhow::Result<Streaming<ControllerMessage>> {
        let channel = self
            .endpoint
            .connect()
            .await
            .context("connect to Controller")?;
        let mut client = AgentServiceClient::new(channel)
            .max_encoding_message_size(SESSION_MESSAGE_LIMIT)
            .max_decoding_message_size(SESSION_MESSAGE_LIMIT);
        let registration = AgentMessage {
            message: Some(agent_message::Message::Registration(
                self.registration.clone(),
            )),
        };
        let mut interval = interval_at(
            Instant::now() + self.heartbeat_interval,
            self.heartbeat_interval,
        );
        interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let heartbeats = IntervalStream::new(interval).map(|_| AgentMessage {
            message: Some(agent_message::Message::Heartbeat(Heartbeat {
                timestamp: Some(SystemTime::now().into()),
            })),
        });
        let outbound = once(std::future::ready(registration))
            .chain(heartbeats)
            .take_until(outbound_closed.cancelled_owned());
        let mut inbound = client.session(outbound).await?.into_inner();
        let first = inbound.message().await?;
        ensure!(
            matches!(
                first.and_then(|message| message.message),
                Some(controller_message::Message::RegistrationAccepted(_))
            ),
            "Controller did not acknowledge Agent registration"
        );
        Ok(inbound)
    }
}
