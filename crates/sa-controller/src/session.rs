use crate::{
    AgentStore,
    agents::{AgentMetadata, AgentRegistration, RegistrationError},
};
use chrono::Utc;
use sa_proto::{
    AgentMessage, ControllerMessage, Registration, RegistrationAccepted, agent_message,
    agent_service_server::AgentService, controller_message,
};
use std::{pin::Pin, time::Duration};
use tokio::time::sleep;
use tokio_stream::Stream;
use tokio_util::sync::CancellationToken;
use tonic::{Code, Request, Response, Status, Streaming};
use uuid::Uuid;

pub struct Sessions {
    pub agents: AgentStore,
    pub heartbeat_timeout: Duration,
    pub shutdown: CancellationToken,
}

#[tonic::async_trait]
impl AgentService for Sessions {
    type SessionStream = Pin<Box<dyn Stream<Item = Result<ControllerMessage, Status>> + Send>>;

    async fn session(
        &self,
        request: Request<Streaming<AgentMessage>>,
    ) -> Result<Response<Self::SessionStream>, Status> {
        let peer_addr = request
            .remote_addr()
            .ok_or_else(|| Status::internal("Session has no peer address"))?
            .ip();
        let mut inbound = request.into_inner();
        let first = tokio::select! {
            _ = self.shutdown.cancelled() => return Err(Status::unavailable("Controller stopping")),
            first = inbound.message() => first.map_err(first_message_error)?,
        };
        let Some(agent_message::Message::Registration(registration)) =
            first.and_then(|message| message.message)
        else {
            return Err(Status::invalid_argument(
                "first Session message must be Registration",
            ));
        };
        let agent_id = registration.agent_id.clone();
        let session_id = self
            .agents
            .lock()
            .register(registration.into(), peer_addr, Utc::now())?;
        let session = CurrentSession {
            agents: self.agents.clone(),
            agent_id,
            session_id,
        };
        tracing::info!(agent_id = %session.agent_id, %peer_addr, "Agent Online");

        let heartbeat_timeout = self.heartbeat_timeout;
        let shutdown = self.shutdown.clone();
        let responses = async_stream::stream! {
            yield Ok(ControllerMessage {
                message: Some(controller_message::Message::RegistrationAccepted(RegistrationAccepted {})),
            });

            let close_status = loop {
                let received = tokio::select! {
                    biased;
                    _ = shutdown.cancelled() => break None,
                    _ = sleep(heartbeat_timeout) => break Some(Status::deadline_exceeded("Agent heartbeat expired")),
                    received = inbound.message() => received,
                };
                match received {
                    Ok(Some(_)) => session.refresh(),
                    Ok(None) => break None,
                    Err(status) => break Some(status),
                }
            };
            drop(session);
            if let Some(status) = close_status {
                yield Err(status);
            }
        };
        Ok(Response::new(Box::pin(responses)))
    }
}

fn first_message_error(status: Status) -> Status {
    if status.code() == Code::Internal {
        Status::invalid_argument("could not decode first Session message")
    } else {
        status
    }
}

impl From<Registration> for AgentRegistration {
    fn from(registration: Registration) -> Self {
        Self {
            metadata: AgentMetadata {
                agent_id: registration.agent_id,
                hostname: registration.hostname,
                os: registration.os,
                kernel_version: registration.kernel_version,
                agent_version: registration.agent_version,
                max_concurrency: registration.max_concurrency,
            },
            instance_id: registration.instance_id,
        }
    }
}

impl From<RegistrationError> for Status {
    fn from(error: RegistrationError) -> Self {
        match error {
            RegistrationError::InvalidAgentId => Self::invalid_argument("invalid Agent ID"),
            RegistrationError::InvalidMetadata => {
                Self::invalid_argument("invalid Agent registration metadata")
            }
            RegistrationError::AlreadyOnline => Self::already_exists("Agent ID is already Online"),
            RegistrationError::CapacityReached => {
                Self::resource_exhausted("Agent record capacity reached")
            }
        }
    }
}

struct CurrentSession {
    agents: AgentStore,
    agent_id: String,
    session_id: Uuid,
}

impl CurrentSession {
    fn refresh(&self) {
        self.agents
            .lock()
            .refresh(&self.agent_id, self.session_id, Utc::now());
    }
}

impl Drop for CurrentSession {
    fn drop(&mut self) {
        self.agents
            .lock()
            .disconnect(&self.agent_id, self.session_id);
        tracing::info!(agent_id = %self.agent_id, "Agent Session closed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::Agents;
    use parking_lot::Mutex;
    use sa_proto::agent_service_client::AgentServiceClient;
    use sa_proto::agent_service_server::AgentServiceServer;
    use std::sync::Arc;
    use tokio::net::UnixListener;
    use tokio_stream::wrappers::UnixListenerStream;
    use tonic::transport::Server;

    #[tokio::test]
    async fn session_rejects_a_connection_without_a_peer_ip() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session");
        let listener = UnixListener::bind(&path).unwrap();
        let shutdown = CancellationToken::new();
        let service = AgentServiceServer::new(Sessions {
            agents: Arc::new(Mutex::new(Agents::new(1))),
            heartbeat_timeout: Duration::from_secs(5),
            shutdown: shutdown.clone(),
        });
        let server = tokio::spawn(
            Server::builder()
                .add_service(service)
                .serve_with_incoming_shutdown(
                    UnixListenerStream::new(listener),
                    shutdown.clone().cancelled_owned(),
                ),
        );
        let mut client = AgentServiceClient::connect(format!("unix:{}", path.display()))
            .await
            .unwrap();
        let error = client
            .session(tokio_stream::once(AgentMessage::default()))
            .await
            .unwrap_err();
        assert_eq!(error.code(), tonic::Code::Internal);
        assert!(error.message().contains("peer address"));
        shutdown.cancel();
        server.await.unwrap().unwrap();
    }
}
