use clap::Parser;
use nix::{
    sys::{
        signal::{Signal, kill},
        utsname::uname,
    },
    unistd::Pid,
};
use sa_agent::{Agent, Config};
use sa_proto::{
    AgentMessage, ControllerMessage, Registration, RegistrationAccepted, agent_message,
    agent_service_server::{AgentService, AgentServiceServer},
    controller_message,
};
use std::{process::Stdio, time::Duration};
use tokio::{net::TcpListener, process::Command, sync::mpsc, time::timeout};
use tokio_stream::wrappers::{ReceiverStream, TcpListenerStream};
use tokio_util::sync::CancellationToken;
use tonic::{Request, Response, Status, Streaming, transport::Server};

struct Session {
    registration: Registration,
    outbound: mpsc::Sender<Result<ControllerMessage, Status>>,
    inbound: Streaming<AgentMessage>,
}

impl Session {
    async fn accept(&self) {
        let accepted = ControllerMessage {
            message: Some(controller_message::Message::RegistrationAccepted(
                RegistrationAccepted {},
            )),
        };
        self.outbound.send(Ok(accepted)).await.unwrap();
    }
}

struct Probe(mpsc::Sender<Session>);

#[tonic::async_trait]
impl AgentService for Probe {
    type SessionStream = ReceiverStream<Result<ControllerMessage, Status>>;

    async fn session(
        &self,
        request: Request<Streaming<AgentMessage>>,
    ) -> Result<Response<Self::SessionStream>, Status> {
        let mut inbound = request.into_inner();
        let first = inbound.message().await?.unwrap();
        let Some(agent_message::Message::Registration(registration)) = first.message else {
            panic!("expected Registration as the first Session message");
        };
        let (outbound, receiver) = mpsc::channel(4);
        self.0
            .send(Session {
                registration,
                outbound,
                inbound,
            })
            .await
            .unwrap();
        Ok(Response::new(ReceiverStream::new(receiver)))
    }
}

async fn probe() -> (String, mpsc::Receiver<Session>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::channel(4);
    tokio::spawn(async move {
        Server::builder()
            .add_service(AgentServiceServer::new(Probe(tx)))
            .serve_with_incoming(TcpListenerStream::new(listener))
            .await
            .unwrap()
    });
    (address, rx)
}

async fn next_session(receiver: &mut mpsc::Receiver<Session>) -> Session {
    timeout(Duration::from_secs(5), receiver.recv())
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn agent_instance_id_is_retained_across_sessions_and_changes_at_restart() {
    let (address, mut connections) = probe().await;
    let config = Config {
        controller: address,
        agent_id: None,
        heartbeat_interval: Duration::from_millis(25),
        max_concurrency: 8,
        reconnect_initial_delay: Duration::from_millis(10),
        reconnect_max_delay: Duration::from_millis(50),
    };
    let shutdown = CancellationToken::new();
    let runner = tokio::spawn(
        Agent::new(config.clone())
            .unwrap()
            .run_until(shutdown.clone()),
    );

    let rejected = next_session(&mut connections).await;
    let initial_id = rejected.registration.instance_id.clone();
    rejected
        .outbound
        .send(Ok(ControllerMessage::default()))
        .await
        .unwrap();

    let mut accepted = next_session(&mut connections).await;
    assert_eq!(accepted.registration.instance_id, initial_id);
    let host = uname().unwrap();
    assert_eq!(
        accepted.registration.agent_id,
        host.nodename().to_string_lossy()
    );
    assert_eq!(
        accepted.registration.hostname,
        host.nodename().to_string_lossy()
    );
    assert_eq!(accepted.registration.os, host.sysname().to_string_lossy());
    assert_eq!(
        accepted.registration.kernel_version,
        host.release().to_string_lossy()
    );
    accepted.accept().await;
    let heartbeat = timeout(Duration::from_secs(5), accepted.inbound.message())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let Some(agent_message::Message::Heartbeat(heartbeat)) = heartbeat.message else {
        panic!("expected a Heartbeat");
    };
    assert!(heartbeat.timestamp.is_some());

    accepted
        .outbound
        .send(Err(Status::unavailable("Controller closing Session")))
        .await
        .unwrap();
    let returned = next_session(&mut connections).await;
    assert_eq!(returned.registration.instance_id, initial_id);
    returned.accept().await;
    shutdown.cancel();
    runner.await.unwrap();

    let shutdown = CancellationToken::new();
    let runner = tokio::spawn(Agent::new(config).unwrap().run_until(shutdown.clone()));
    let restarted = next_session(&mut connections).await;
    assert_ne!(restarted.registration.instance_id, initial_id);
    shutdown.cancel();
    runner.await.unwrap();
}

#[tokio::test]
async fn agent_binary_reads_environment_overridden_by_flags_and_logs_to_stderr() {
    let (address, mut connections) = probe().await;
    let child = Command::new(env!("CARGO_BIN_EXE_sa-agent"))
        .env("SA_AGENT_CONTROLLER", &address)
        .env("SA_AGENT_ID", "environment")
        .env("SA_AGENT_HEARTBEAT_INTERVAL", "150ms")
        .env("SA_AGENT_MAX_CONCURRENCY", "3")
        .env("SA_AGENT_RECONNECT_INITIAL_DELAY", "10ms")
        .env("SA_AGENT_RECONNECT_MAX_DELAY", "30s")
        .env("RUST_LOG", "sa_agent=info")
        .args(["--agent-id", "flag", "--max-concurrency", "5"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut session = next_session(&mut connections).await;
    assert_eq!(session.registration.agent_id, "flag");
    assert_eq!(session.registration.max_concurrency, 5);
    session.accept().await;
    let heartbeat = timeout(Duration::from_secs(5), session.inbound.message())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(matches!(
        heartbeat.message,
        Some(agent_message::Message::Heartbeat(_))
    ));
    kill(
        Pid::from_raw(child.id().unwrap().try_into().unwrap()),
        Signal::SIGINT,
    )
    .unwrap();
    let output = timeout(Duration::from_secs(5), child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("Agent registration accepted")
    );
}

#[test]
fn agent_validates_configuration_before_connecting() {
    let config = Config::try_parse_from(["sa-agent"]).unwrap();
    assert_eq!(config.controller, "http://127.0.0.1:50051");
    assert_eq!(config.heartbeat_interval, Duration::from_secs(10));
    assert_eq!(config.max_concurrency, 8);
    assert_eq!(config.reconnect_initial_delay, Duration::from_secs(1));
    assert_eq!(config.reconnect_max_delay, Duration::from_secs(30));

    for (flag, value, reason) in [
        ("--heartbeat-interval", "0s", "heartbeat interval"),
        (
            "--heartbeat-interval",
            "18446744073709551615s",
            "monotonic clock",
        ),
        ("--reconnect-initial-delay", "0s", "reconnect delays"),
        ("--reconnect-max-delay", "100ms", "reconnect delays"),
        ("--max-concurrency", "0", "maximum concurrency"),
        (
            "--controller",
            "ht tp://localhost",
            "invalid Controller URL",
        ),
        ("--controller", "https://localhost", "absolute http URL"),
        ("--agent-id", ".", "invalid Agent ID"),
    ] {
        let config = Config::try_parse_from(["sa-agent", flag, value]).unwrap();
        let Err(error) = Agent::new(config) else {
            panic!("{flag} was accepted");
        };
        assert!(error.to_string().contains(reason), "{error}");
    }
}

#[tokio::test]
async fn agent_retries_when_the_controller_never_acknowledges_registration() {
    let (address, mut connections) = probe().await;
    let config = Config {
        controller: address,
        agent_id: Some("worker".to_owned()),
        heartbeat_interval: Duration::from_secs(5),
        max_concurrency: 8,
        reconnect_initial_delay: Duration::from_millis(10),
        reconnect_max_delay: Duration::from_millis(50),
    };
    let shutdown = CancellationToken::new();
    let runner = tokio::spawn(Agent::new(config).unwrap().run_until(shutdown.clone()));
    let silent = next_session(&mut connections).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(11)).await;
    tokio::time::resume();

    let accepted = next_session(&mut connections).await;
    assert_eq!(
        accepted.registration.instance_id,
        silent.registration.instance_id
    );
    accepted.accept().await;
    drop(accepted.outbound);
    let returned = next_session(&mut connections).await;
    assert_eq!(
        returned.registration.instance_id,
        silent.registration.instance_id
    );

    shutdown.cancel();
    runner.await.unwrap();
}
