use axum::{Json, Router, http::StatusCode, routing::get};
use serde_json::{Value, json};
use std::process::ExitCode;
use tokio::{net::TcpListener, process::Command};

async fn server(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

async fn run(url: &str, args: &[&str]) -> (ExitCode, Vec<u8>, Vec<u8>) {
    let argv = ["sa-cli", "--controller", url]
        .into_iter()
        .chain(args.iter().copied());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = sa_cli::run(argv, &mut out, &mut err).await.unwrap();
    (code, out, err)
}

#[tokio::test]
async fn cli_controller_flag_overrides_environment_and_stderr_carries_logs() {
    let env_url =
        server(Router::new().route("/api/v1/agents", get(|| async { Json(json!([])) }))).await;
    let flag_url = server(Router::new().route(
        "/api/v1/agents",
        get(|| async { Json(json!([{"agent_id": "flag"}])) }),
    ))
    .await;
    let command = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sa-cli"));
        command
            .env("SA_CONTROLLER", &env_url)
            .env("RUST_LOG", "sa_cli=debug")
            .args(["agent", "list", "--json"]);
        command
    };

    for (url, expected) in [
        (None, json!([])),
        (Some(flag_url), json!([{"agent_id": "flag"}])),
    ] {
        let mut child = command();
        if let Some(url) = url {
            child.args(["--controller", &url]);
        }
        let output = child.output().await.unwrap();
        assert!(output.status.success());
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            expected
        );
        assert!(
            String::from_utf8(output.stderr)
                .unwrap()
                .contains("Requesting Agent information")
        );
    }
}

#[tokio::test]
async fn runner_preserves_json_output_for_bodyless_success_and_upstream_failures() {
    let url = server(
        Router::new()
            .route("/api/v1/agents", get(|| async { StatusCode::NO_CONTENT }))
            .route(
                "/api/v1/agents/error",
                get(|| async { (StatusCode::BAD_GATEWAY, "not JSON") }),
            )
            .route("/api/v1/agents/bad-json", get(|| async { "not JSON" })),
    )
    .await;

    let (status, out, err) = run(&url, &["--json", "agent", "list"]).await;
    assert_eq!(status, ExitCode::SUCCESS);
    assert_eq!(out, b"null\n");
    assert!(err.is_empty());
    for (url, id, expected) in [
        (url.as_str(), "error", "transport_error"),
        (url.as_str(), "bad-json", "transport_error"),
        (url.as_str(), ".", "agent_not_found"),
        (url.as_str(), "", "agent_not_found"),
        ("invalid", "any", "transport_error"),
        ("https://localhost", "any", "transport_error"),
    ] {
        let (status, out, err) = run(url, &["--json", "agent", "get", id]).await;
        assert_eq!(status, ExitCode::FAILURE);
        assert!(err.is_empty());
        assert_eq!(
            serde_json::from_slice::<Value>(&out).unwrap()["error"]["code"],
            expected
        );
    }
}

#[tokio::test]
async fn runner_help_and_argument_errors_use_conventional_output_streams() {
    let (status, out, err) = run("http://localhost", &["--help"]).await;
    assert_eq!(status, ExitCode::SUCCESS);
    assert!(String::from_utf8(out).unwrap().contains("Usage:"));
    assert!(err.is_empty());

    let (status, out, err) = run("http://localhost", &["agent", "get"]).await;
    assert_eq!(status, ExitCode::from(2));
    assert!(out.is_empty());
    assert!(String::from_utf8(err).unwrap().contains("<ID>"));
}

#[tokio::test]
async fn cli_binary_formats_help_and_http_errors_on_the_correct_stream() {
    let url = server(Router::new().route(
        "/api/v1/agents/missing",
        get(|| async {
            (
                StatusCode::NOT_FOUND,
                Json(json!({"error":{"code":"agent_not_found","message":"missing Agent"}})),
            )
        }),
    ))
    .await;
    let command = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sa-cli"));
        command.env("SA_CONTROLLER", &url).env("RUST_LOG", "off");
        command
    };

    let output = command().arg("--help").output().await.unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8(output.stdout).unwrap().contains("Usage:"));
    assert!(output.stderr.is_empty());

    let output = command().args(["agent", "get"]).output().await.unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8(output.stderr).unwrap().contains("<ID>"));

    let output = command()
        .args(["agent", "get", "missing"])
        .output()
        .await
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(output.stderr, b"agent_not_found: missing Agent\n");

    let output = command()
        .args(["agent", "get", "missing", "--json"])
        .output()
        .await
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"]["code"],
        "agent_not_found"
    );
}

#[tokio::test]
async fn human_list_and_detail_render_agent_metadata() {
    let agent = json!({
        "agent_id": "worker",
        "status": "offline",
        "hostname": "host.example",
        "os": "Linux",
        "kernel_version": "6.16.2",
        "agent_version": "1.2.3",
        "max_concurrency": 4,
        "peer_addr": "127.0.0.1",
        "first_registered_at": "2026-01-01T00:00:00Z",
        "last_heartbeat_at": "2026-01-01T00:00:04Z",
    });
    let detail = agent.clone();
    let url = server(
        Router::new()
            .route(
                "/api/v1/agents",
                get(move || {
                    let agent = agent.clone();
                    async move { Json(json!([agent])) }
                }),
            )
            .route(
                "/api/v1/agents/worker",
                get(move || {
                    let detail = detail.clone();
                    async move { Json(detail) }
                }),
            )
            .route(
                "/api/v1/agents/missing",
                get(|| async {
                    (
                        StatusCode::NOT_FOUND,
                        Json(json!({"error":{"code":"agent_not_found","message":"missing Agent"}})),
                    )
                }),
            ),
    )
    .await;

    let (status, out, err) = run(&url, &["agent", "list"]).await;
    assert_eq!(status, ExitCode::SUCCESS);
    assert!(err.is_empty());
    let output = String::from_utf8(out).unwrap();
    assert!(output.contains("MAX_CONCURRENCY"));
    assert!(output.contains("host.example"));

    let (status, out, err) = run(&url, &["agent", "get", "worker"]).await;
    assert_eq!(status, ExitCode::SUCCESS);
    assert!(err.is_empty());
    let output = String::from_utf8(out).unwrap();
    assert!(output.contains("offline"));
    assert!(output.contains("2026-01-01T00:00:04Z"));

    let (status, out, err) = run(&url, &["agent", "get", "missing"]).await;
    assert_eq!(status, ExitCode::FAILURE);
    assert!(out.is_empty());
    assert_eq!(err, b"agent_not_found: missing Agent\n");
}
