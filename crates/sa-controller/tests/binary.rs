use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command,
    time::timeout,
};

#[tokio::test]
async fn controller_uses_flag_over_environment_and_writes_logs_to_stderr() {
    let mut controller = Command::new(env!("CARGO_BIN_EXE_sa-controller"))
        .env("SA_CONTROLLER_REST_LISTEN", "127.0.0.1:0")
        .env("SA_CONTROLLER_GRPC_LISTEN", "invalid")
        .env("SA_CONTROLLER_HEARTBEAT_TIMEOUT", "5m")
        .env("RUST_LOG", "sa_controller=info")
        .args(["--grpc-listen", "127.0.0.1:0"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();

    let mut stderr = BufReader::new(controller.stderr.take().unwrap());
    let mut line = String::new();
    timeout(Duration::from_secs(5), stderr.read_line(&mut line))
        .await
        .unwrap()
        .unwrap();
    assert!(line.contains("Controller listening"), "{line}");
    assert_eq!(line.matches("127.0.0.1:").count(), 2, "{line}");

    kill(
        Pid::from_raw(controller.id().unwrap().try_into().unwrap()),
        Signal::SIGINT,
    )
    .unwrap();
    assert!(
        timeout(Duration::from_secs(5), controller.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    let mut stdout = Vec::new();
    controller
        .stdout
        .take()
        .unwrap()
        .read_to_end(&mut stdout)
        .await
        .unwrap();
    assert!(stdout.is_empty());
}
