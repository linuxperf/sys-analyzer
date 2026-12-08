use clap::Parser;
use sa_controller::Config;
use std::time::Duration;

#[test]
fn controller_defaults_to_loopback_and_accepts_duration_units() {
    let config = Config::try_parse_from(["sa-controller"]).unwrap();
    assert_eq!(config.rest_listen.to_string(), "127.0.0.1:8080");
    assert_eq!(config.grpc_listen.to_string(), "127.0.0.1:50051");
    assert_eq!(config.heartbeat_timeout, Duration::from_secs(30));
    assert_eq!(config.max_agents, 1000);

    let config = Config::try_parse_from([
        "sa-controller",
        "--rest-listen",
        "127.0.0.1:0",
        "--heartbeat-timeout",
        "150ms",
    ])
    .unwrap();
    assert_eq!(config.rest_listen.port(), 0);
    assert_eq!(config.heartbeat_timeout, Duration::from_millis(150));
}

use reqwest::StatusCode;
use sa_controller::Controller;
use sa_proto::{
    AgentMessage, ControllerMessage, Heartbeat, Registration, SESSION_MESSAGE_LIMIT, agent_message,
    agent_service_client::AgentServiceClient, controller_message,
};
use serde_json::Value;
use tokio::{sync::mpsc, task::JoinHandle};
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;
use tonic::Streaming;

struct Harness {
    rest: String,
    grpc: String,
    http: reqwest::Client,
    shutdown: CancellationToken,
    server: JoinHandle<anyhow::Result<()>>,
}

impl Harness {
    async fn start(heartbeat_timeout: Duration, max_agents: usize) -> Self {
        Self::bind(Config {
            rest_listen: "127.0.0.1:0".parse().unwrap(),
            grpc_listen: "127.0.0.1:0".parse().unwrap(),
            heartbeat_timeout,
            max_agents,
        })
        .await
    }

    async fn bind(config: Config) -> Self {
        let controller = Controller::bind(config).await.unwrap();
        let rest = format!("http://{}", controller.rest_addr().unwrap());
        let grpc = format!("http://{}", controller.grpc_addr().unwrap());
        let shutdown = CancellationToken::new();
        let server = tokio::spawn(controller.serve_until(shutdown.clone()));
        Self {
            rest,
            grpc,
            http: reqwest::Client::new(),
            shutdown,
            server,
        }
    }

    async fn stop(self) {
        self.shutdown.cancel();
        self.server.await.unwrap().unwrap();
    }

    async fn connect(&self) -> AgentServiceClient<tonic::transport::Channel> {
        AgentServiceClient::connect(self.grpc.clone())
            .await
            .unwrap()
            .max_encoding_message_size(SESSION_MESSAGE_LIMIT)
            .max_decoding_message_size(SESSION_MESSAGE_LIMIT)
    }

    async fn register(
        &self,
        registration: Registration,
    ) -> Result<(mpsc::Sender<AgentMessage>, Streaming<ControllerMessage>), tonic::Status> {
        let (sender, receiver) = mpsc::channel(4);
        sender
            .send(registration_message(registration))
            .await
            .unwrap();
        let stream = self
            .connect()
            .await
            .session(ReceiverStream::new(receiver))
            .await?
            .into_inner();
        Ok((sender, stream))
    }

    async fn get(&self, path: &str) -> (StatusCode, Value) {
        let response = self
            .http
            .get(format!("{}/api/v1/{path}", self.rest))
            .send()
            .await
            .unwrap();
        assert_eq!(response.headers()["content-type"], "application/json");
        (response.status(), response.json().await.unwrap())
    }
}

fn registration(agent_id: &str) -> Registration {
    Registration {
        agent_id: agent_id.to_owned(),
        instance_id: "instance-1".to_owned(),
        hostname: "worker.example".to_owned(),
        os: "Linux".to_owned(),
        kernel_version: "6.16.2".to_owned(),
        agent_version: "1.2.3".to_owned(),
        max_concurrency: 8,
    }
}

fn registration_message(registration: Registration) -> AgentMessage {
    AgentMessage {
        message: Some(agent_message::Message::Registration(registration)),
    }
}

async fn assert_accepted(stream: &mut Streaming<ControllerMessage>) {
    let reply = stream.message().await.unwrap().unwrap();
    assert!(matches!(
        reply.message,
        Some(controller_message::Message::RegistrationAccepted(_))
    ));
}

#[tokio::test]
async fn registering_a_session_makes_an_agent_visible_over_rest() {
    let harness = Harness::start(Duration::from_secs(5), 100).await;
    let (_sender, mut stream) = harness.register(registration("worker-01")).await.unwrap();
    assert_accepted(&mut stream).await;
    let (status, agent) = harness.get("agents/worker-01").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(agent["agent_id"], "worker-01");
    assert_eq!(agent["status"], "online");
    assert_eq!(agent["hostname"], "worker.example");
    assert_eq!(agent["os"], "Linux");
    assert_eq!(agent["kernel_version"], "6.16.2");
    assert_eq!(agent["agent_version"], "1.2.3");
    assert_eq!(agent["max_concurrency"], 8);
    assert_eq!(agent["peer_addr"], "127.0.0.1");
    for key in ["first_registered_at", "last_heartbeat_at"] {
        let timestamp = agent[key].as_str().unwrap();
        assert_eq!(
            chrono::DateTime::parse_from_rfc3339(timestamp)
                .unwrap()
                .offset()
                .local_minus_utc(),
            0
        );
    }
    harness.stop().await;
}

async fn wait_for_agent(harness: &Harness, agent_id: &str, status: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let (_, agent) = harness.get(&format!("agents/{agent_id}")).await;
            if agent["status"] == status {
                return agent;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn agent_reconnects_after_the_controller_closes_its_session() {
    let first = Harness::start(Duration::from_secs(5), 100).await;
    let grpc_addr = first.grpc.trim_start_matches("http://").parse().unwrap();
    let agent = sa_agent::Agent::new(sa_agent::Config {
        controller: first.grpc.clone(),
        agent_id: Some("real-agent".to_owned()),
        heartbeat_interval: Duration::from_millis(20),
        max_concurrency: 3,
        reconnect_initial_delay: Duration::from_millis(10),
        reconnect_max_delay: Duration::from_millis(50),
    })
    .unwrap();
    let stopped = CancellationToken::new();
    let runner = tokio::spawn(agent.run_until(stopped.clone()));
    let before = wait_for_agent(&first, "real-agent", "online").await;
    assert_eq!(before["max_concurrency"], 3);
    let hostname = std::process::Command::new("uname")
        .arg("-n")
        .output()
        .unwrap();
    assert_eq!(
        before["hostname"],
        String::from_utf8(hostname.stdout).unwrap().trim_end()
    );
    first.stop().await;

    let second = Harness::bind(Config {
        rest_listen: "127.0.0.1:0".parse().unwrap(),
        grpc_listen: grpc_addr,
        heartbeat_timeout: Duration::from_secs(5),
        max_agents: 100,
    })
    .await;
    let after = wait_for_agent(&second, "real-agent", "online").await;
    assert_eq!(after["hostname"], before["hostname"]);
    stopped.cancel();
    runner.await.unwrap();
    wait_for_agent(&second, "real-agent", "offline").await;
    second.stop().await;
}

#[tokio::test]
async fn cli_lists_online_and_offline_agents_and_reports_unknown_ids() {
    let harness = Harness::start(Duration::from_secs(5), 100).await;
    let (z_sender, mut z_stream) = harness.register(registration("zeta")).await.unwrap();
    let (_a_sender, mut a_stream) = harness.register(registration("alpha")).await.unwrap();
    assert_accepted(&mut z_stream).await;
    assert_accepted(&mut a_stream).await;
    drop(z_sender);
    assert!(z_stream.message().await.unwrap().is_none());

    let (exit, stdout, stderr) = cli(&harness.rest, &["agent", "list", "--json"]).await;
    assert_eq!(exit, std::process::ExitCode::SUCCESS);
    assert!(stderr.is_empty());
    let list: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(list[0]["agent_id"], "alpha");
    assert_eq!(list[0]["status"], "online");
    assert_eq!(list[1]["agent_id"], "zeta");
    assert_eq!(list[1]["status"], "offline");

    let (exit, stdout, _) = cli(&harness.rest, &["agent", "get", "alpha"]).await;
    assert_eq!(exit, std::process::ExitCode::SUCCESS);
    assert!(stdout.contains("worker.example"));
    assert!(stdout.contains("last_heartbeat_at"));

    let (exit, stdout, stderr) = cli(&harness.rest, &["--json", "agent", "get", "unknown"]).await;
    assert_eq!(exit, std::process::ExitCode::FAILURE);
    assert!(stderr.is_empty());
    assert_eq!(
        serde_json::from_str::<Value>(&stdout).unwrap()["error"]["code"],
        "agent_not_found"
    );
    harness.stop().await;
}

async fn cli(controller: &str, args: &[&str]) -> (std::process::ExitCode, String, String) {
    let argv = ["sa-cli", "--controller", controller]
        .into_iter()
        .chain(args.iter().copied());
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let exit = sa_cli::run(argv, &mut stdout, &mut stderr).await.unwrap();
    (
        exit,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

#[tokio::test]
async fn duplicate_online_agent_cannot_take_over_and_known_offline_agent_can_return_at_capacity() {
    let harness = Harness::start(Duration::from_secs(5), 1).await;
    let (sender, mut stream) = harness.register(registration("worker")).await.unwrap();
    assert_accepted(&mut stream).await;
    let (_, online) = harness.get("agents/worker").await;

    let mut replacement = registration("worker");
    replacement.hostname = "replacement.example".to_owned();
    replacement.instance_id = "instance-2".to_owned();
    let duplicate = harness.register(replacement.clone()).await.unwrap_err();
    assert_eq!(duplicate.code(), tonic::Code::AlreadyExists);
    assert_eq!(harness.get("agents/worker").await.1, online);

    drop(sender);
    assert!(stream.message().await.unwrap().is_none());
    let (_, offline) = harness.get("agents/worker").await;
    assert_eq!(offline["status"], "offline");
    assert_eq!(
        harness
            .register(registration("other"))
            .await
            .unwrap_err()
            .code(),
        tonic::Code::ResourceExhausted,
    );

    let (_sender, mut stream) = harness.register(replacement).await.unwrap();
    assert_accepted(&mut stream).await;
    let (_, returned) = harness.get("agents/worker").await;
    assert_eq!(
        returned["first_registered_at"],
        online["first_registered_at"]
    );
    assert_ne!(returned["last_heartbeat_at"], online["last_heartbeat_at"]);
    assert_eq!(returned["hostname"], "replacement.example");
    assert_eq!(returned["status"], "online");
    harness.stop().await;
}

#[tokio::test]
async fn first_message_must_be_a_registration_with_valid_id_and_metadata() {
    let harness = Harness::start(Duration::from_secs(5), 100).await;
    let mut client = harness.connect().await;
    for message in [
        None,
        Some(AgentMessage::default()),
        Some(AgentMessage {
            message: Some(agent_message::Message::Heartbeat(Heartbeat::default())),
        }),
    ] {
        let result = client.session(tokio_stream::iter(message)).await;
        assert_eq!(result.unwrap_err().code(), tonic::Code::InvalidArgument);
    }

    for id in ["", ".", "..", "sp ace", "a/b", "ä", &"a".repeat(254)] {
        let error = harness.register(registration(id)).await.unwrap_err();
        assert_eq!(error.code(), tonic::Code::InvalidArgument, "{id:?}");
    }
    for invalid in [
        Registration {
            instance_id: String::new(),
            ..registration("agent")
        },
        Registration {
            hostname: "é".repeat(513),
            ..registration("agent")
        },
        Registration {
            os: "x".repeat(1025),
            ..registration("agent")
        },
        Registration {
            kernel_version: "x".repeat(1025),
            ..registration("agent")
        },
        Registration {
            agent_version: "x".repeat(1025),
            ..registration("agent")
        },
        Registration {
            max_concurrency: 0,
            ..registration("agent")
        },
    ] {
        assert_eq!(
            harness.register(invalid).await.unwrap_err().code(),
            tonic::Code::InvalidArgument
        );
    }
    assert_eq!(harness.get("agents").await.1, serde_json::json!([]));

    let id = format!("host-{}.x_1", "a".repeat(244));
    assert_eq!(id.len(), 253);
    let valid = Registration {
        hostname: "é".repeat(512),
        ..registration(&id)
    };
    let (_sender, mut stream) = harness.register(valid).await.unwrap();
    assert_accepted(&mut stream).await;
    harness.stop().await;
}

#[tokio::test]
async fn all_inbound_messages_refresh_liveness_and_silence_expires_the_session() {
    let harness = Harness::start(Duration::from_millis(500), 100).await;
    let (sender, mut stream) = harness.register(registration("worker")).await.unwrap();
    assert_accepted(&mut stream).await;
    let (_, mut agent) = harness.get("agents/worker").await;

    for message in [
        AgentMessage {
            message: Some(agent_message::Message::Heartbeat(Heartbeat::default())),
        },
        AgentMessage::default(),
    ] {
        tokio::time::sleep(Duration::from_millis(40)).await;
        sender.send(message).await.unwrap();
        agent = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let (_, refreshed) = harness.get("agents/worker").await;
                if refreshed["last_heartbeat_at"] != agent["last_heartbeat_at"] {
                    break refreshed;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(agent["status"], "online");
    }
    let error = tokio::time::timeout(Duration::from_secs(3), stream.message())
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(error.code(), tonic::Code::DeadlineExceeded);
    let (_, offline) = harness.get("agents/worker").await;
    assert_eq!(offline["status"], "offline");
    assert_eq!(offline["last_heartbeat_at"], agent["last_heartbeat_at"]);
    harness.stop().await;
}

#[tokio::test]
async fn rest_enforces_the_body_limit_and_reports_invalid_requests_as_json() {
    let harness = Harness::start(Duration::from_secs(5), 100).await;
    let url = format!("{}/api/v1/agents", harness.rest);
    let response = harness
        .http
        .get(&url)
        .body(vec![0; 512 * 1024])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let response = harness
        .http
        .get(&url)
        .body(vec![0; 512 * 1024 + 1])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"]["code"],
        "request_too_large"
    );

    let response = harness.http.post(&url).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"]["code"],
        "invalid_request"
    );
    assert_eq!(harness.get("elsewhere").await.0, StatusCode::NOT_FOUND);
    assert_eq!(harness.get("agents/%FF").await.0, StatusCode::BAD_REQUEST);
    harness.stop().await;
}

#[tokio::test]
async fn cli_prints_human_list_and_keeps_error_output_on_the_expected_stream() {
    let harness = Harness::start(Duration::from_secs(5), 100).await;
    let (_sender, mut stream) = harness.register(registration("worker")).await.unwrap();
    assert_accepted(&mut stream).await;
    let (status, stdout, stderr) = cli(&harness.rest, &["agent", "list"]).await;
    assert_eq!(status, std::process::ExitCode::SUCCESS);
    assert!(stderr.is_empty());
    let (header, row) = stdout.split_once('\n').unwrap();
    assert!(header.starts_with("AGENT_ID"));
    assert!(header.contains("LAST_HEARTBEAT_AT"));
    assert!(row.contains("worker.example"));

    let (status, stdout, stderr) = cli(&harness.rest, &["agent", "get", "unknown"]).await;
    assert_eq!(status, std::process::ExitCode::FAILURE);
    assert!(stdout.is_empty());
    assert!(stderr.contains("agent_not_found"));

    let rest = harness.rest.clone();
    harness.stop().await;
    let (status, stdout, stderr) = cli(&rest, &["agent", "list", "--json"]).await;
    assert_eq!(status, std::process::ExitCode::FAILURE);
    assert!(stderr.is_empty());
    assert_eq!(
        serde_json::from_str::<Value>(&stdout).unwrap()["error"]["code"],
        "transport_error"
    );
}

#[tokio::test]
async fn controller_rejects_zero_heartbeat_timeout_and_occupied_listeners() {
    let base = Config {
        rest_listen: "127.0.0.1:0".parse().unwrap(),
        grpc_listen: "127.0.0.1:0".parse().unwrap(),
        heartbeat_timeout: Duration::ZERO,
        max_agents: 5,
    };
    let Err(error) = Controller::bind(base.clone()).await else {
        panic!("accepted a zero heartbeat timeout");
    };
    assert!(error.to_string().contains("heartbeat timeout"));

    let occupied = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = occupied.local_addr().unwrap();
    let configs = [
        Config {
            rest_listen: addr,
            heartbeat_timeout: Duration::from_secs(5),
            ..base.clone()
        },
        Config {
            grpc_listen: addr,
            heartbeat_timeout: Duration::from_secs(5),
            ..base
        },
    ];
    for (config, listener) in configs.into_iter().zip(["REST", "gRPC"]) {
        let Err(error) = Controller::bind(config).await else {
            panic!("rebound an occupied {listener} address");
        };
        assert!(error.to_string().contains(listener));
    }
}

#[tokio::test]
async fn grpc_decodes_messages_above_the_default_limit_and_rejects_messages_above_nine_mib() {
    let harness = Harness::start(Duration::from_secs(5), 100).await;
    let mut client = harness
        .connect()
        .await
        .max_encoding_message_size(2 * SESSION_MESSAGE_LIMIT);
    let metadata_over_limit = Registration {
        hostname: "a".repeat(7 * 1024 * 1024),
        ..registration("worker")
    };
    let error = client
        .session(tokio_stream::once(registration_message(
            metadata_over_limit,
        )))
        .await
        .unwrap_err();
    assert_eq!(error.code(), tonic::Code::InvalidArgument);

    let (sender, receiver) = mpsc::channel(2);
    sender
        .send(registration_message(registration("worker")))
        .await
        .unwrap();
    let mut stream = client
        .session(ReceiverStream::new(receiver))
        .await
        .unwrap()
        .into_inner();
    assert_accepted(&mut stream).await;
    let oversized = Registration {
        hostname: "a".repeat(SESSION_MESSAGE_LIMIT),
        ..registration("worker")
    };
    let first = registration_message(oversized);
    let error = client
        .session(tokio_stream::once(first.clone()))
        .await
        .unwrap_err();
    assert_eq!(error.code(), tonic::Code::OutOfRange);
    sender.send(first).await.unwrap();
    assert_eq!(
        stream.message().await.unwrap_err().code(),
        tonic::Code::OutOfRange
    );
    assert_eq!(harness.get("agents/worker").await.1["status"], "offline");
    harness.stop().await;
}

#[tokio::test]
async fn shutting_down_controller_closes_a_session_waiting_for_registration() {
    let harness = Harness::start(Duration::from_secs(5), 100).await;
    let mut client = harness.connect().await;
    let (_sender, receiver) = mpsc::channel(1);
    let pending = client.session(ReceiverStream::new(receiver));
    tokio::pin!(pending);
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_millis(75)) => {},
        result = &mut pending => panic!("Session ended before shutdown: {result:?}")
    }
    harness.shutdown.cancel();
    let error = tokio::time::timeout(Duration::from_secs(5), pending)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(error.code(), tonic::Code::Unavailable);
    harness.stop().await;
}

#[tokio::test]
async fn http_limit_also_applies_to_chunked_requests() {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
    };

    let harness = Harness::start(Duration::from_secs(5), 100).await;
    let addr = harness.rest.trim_start_matches("http://");
    let mut socket = TcpStream::connect(addr).await.unwrap();
    socket.write_all(b"GET /api/v1/agents HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\n80001\r\n").await.unwrap();
    socket.write_all(&vec![b'a'; 512 * 1024 + 1]).await.unwrap();
    let mut response = String::new();
    tokio::time::timeout(Duration::from_secs(5), socket.read_to_string(&mut response))
        .await
        .unwrap()
        .unwrap();
    assert!(response.starts_with("HTTP/1.1 413"), "{response}");
    assert!(response.contains("request_too_large"));
    harness.stop().await;
}

#[tokio::test]
async fn malformed_chunked_body_returns_an_invalid_request_error() {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
    };

    let harness = Harness::start(Duration::from_secs(5), 100).await;
    let addr = harness.rest.trim_start_matches("http://");
    let mut socket = TcpStream::connect(addr).await.unwrap();
    socket.write_all(b"GET /api/v1/agents HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\ninvalid\r\n").await.unwrap();
    let mut response = String::new();
    tokio::time::timeout(Duration::from_secs(5), socket.read_to_string(&mut response))
        .await
        .unwrap()
        .unwrap();
    assert!(response.starts_with("HTTP/1.1 400"), "{response}");
    assert!(response.contains("invalid_request"));
    harness.stop().await;
}

#[tokio::test]
async fn malformed_protobuf_in_the_first_session_message_is_invalid_argument() {
    #[derive(prost::Message)]
    struct MalformedRegistration {
        #[prost(bytes, tag = "1")]
        data: Vec<u8>,
    }

    let harness = Harness::start(Duration::from_secs(5), 100).await;
    let channel = tonic::transport::Endpoint::from_shared(harness.grpc.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut client = tonic::client::Grpc::new(channel);
    client.ready().await.unwrap();
    let path = "/sys_analyzer.v1.AgentService/Session".parse().unwrap();
    let message = MalformedRegistration { data: vec![0xff] };
    let codec = tonic_prost::ProstCodec::<MalformedRegistration, ControllerMessage>::default();
    let request = tonic::Request::new(tokio_stream::once(message));
    let error = client.streaming(request, path, codec).await.unwrap_err();
    assert_eq!(error.code(), tonic::Code::InvalidArgument);
    assert_eq!(harness.get("agents").await.1, serde_json::json!([]));
    harness.stop().await;
}

#[tokio::test]
async fn cli_observes_a_real_agent_expire_and_return_to_the_same_controller() {
    let harness = Harness::start(Duration::from_millis(500), 100).await;
    let agent = sa_agent::Agent::new(sa_agent::Config {
        controller: harness.grpc.clone(),
        agent_id: Some("slow-heartbeat".to_owned()),
        heartbeat_interval: Duration::from_secs(5),
        max_concurrency: 8,
        reconnect_initial_delay: Duration::from_millis(350),
        reconnect_max_delay: Duration::from_secs(1),
    })
    .unwrap();
    let shutdown = CancellationToken::new();
    let runner = tokio::spawn(agent.run_until(shutdown.clone()));
    let mut views = Vec::new();
    for status in ["online", "offline", "online"] {
        let agent = wait_for_agent(&harness, "slow-heartbeat", status).await;
        let (exit, stdout, stderr) =
            cli(&harness.rest, &["agent", "get", "slow-heartbeat", "--json"]).await;
        assert_eq!(exit, std::process::ExitCode::SUCCESS);
        assert!(stderr.is_empty());
        assert_eq!(serde_json::from_str::<Value>(&stdout).unwrap(), agent);
        views.push(agent);
    }
    assert_eq!(
        views[0]["first_registered_at"],
        views[2]["first_registered_at"]
    );
    assert_ne!(views[0]["last_heartbeat_at"], views[2]["last_heartbeat_at"]);
    shutdown.cancel();
    runner.await.unwrap();
    harness.stop().await;
}
