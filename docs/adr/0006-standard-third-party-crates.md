# Use one standard crate per common concern

`AGENTS.md` prefers mature third-party libraries over hand-rolled code. Each common concern in the workspace uses the one crate listed below, so the crates do not accumulate overlapping dependencies for the same job, such as `chrono` beside `time` or `log` beside `tracing`. Adding a second crate for a listed concern, or replacing a listed crate, requires amending this ADR.

| Concern                                                     | Crate                           |
| ----------------------------------------------------------- | ------------------------------- |
| Async runtime, timers, timeouts, and child processes        | `tokio`                         |
| Adapting channels to gRPC streams                           | `tokio-stream`                  |
| gRPC client and server                                      | `tonic`                         |
| Protobuf types and code generation                          | `prost`, `tonic-prost-build`    |
| REST server, routing, and request body limit                | `axum`                          |
| CLI HTTP client, built without TLS features per ADR-0001    | `reqwest`                       |
| Daemon and CLI arguments with environment variable fallback | `clap`                          |
| Durations with units such as `150ms`, `30s`, and `5m`       | `humantime`                     |
| RFC 3339 UTC timestamps                                     | `time`                          |
| JSON serialization                                          | `serde`, `serde_json`           |
| UUID v4 Task IDs                                            | `uuid`                          |
| Typed errors                                                | `thiserror`                     |
| Application-level error handling and context                | `anyhow`                        |
| Linux procfs parsing                                        | `procfs`                        |
| Process-group signals, hostname, and kernel version         | `nix`                           |
| UID-to-username lookup                                      | `uzers`                         |
| Structured stderr logging controlled by `RUST_LOG`          | `tracing`, `tracing-subscriber` |
| Temporary procfs roots in tests                             | `tempfile`                      |

## Considered Options

- Reconnect backoff is a small pure function rather than a crate. The rule is a few lines of saturating arithmetic that the spec tests directly, and the widely used `backoff` crate is unmaintained.
