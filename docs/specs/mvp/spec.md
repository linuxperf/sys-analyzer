# sys-analyzer MVP

Status: ready-for-agent

## Problem Statement

Operators managing multiple Linux hosts need a lightweight, central way to inspect live process state and run ad-hoc shell diagnostics across machines where inbound connections from a central node to target hosts are undesirable or disallowed. Without a unified tool, operators must manually access individual hosts to inspect process details or execute diagnostic commands, and lack a single place to track active hosts, dispatch work over host-initiated connections, and inspect collected results.

## Solution

Build `sys-analyzer` as a Rust workspace providing three binaries—`sa-controller`, `sa-agent`, and `sa-cli`—over plaintext transport within an isolated management network:

- Each Linux host runs an **Agent** (`sa-agent`) that dials the **Controller** (`sa-controller`) and maintains one **Session** over one outbound gRPC connection to the `manage` and `task` services. The Controller never initiates connections to Agents.
- Through that Session, the Controller tracks **Online** and **Offline** Agent lifecycle state, dispatches **Shell Tasks** and **Process Snapshot Tasks**, receives each Succeeded Task's **Task Result** (its **Shell Output** or **Process Snapshot**) in a single message into bounded in-memory storage, and delivers cancellation and graceful shutdown signals.
- Operators use the **CLI** (`sa-cli`) to talk to the Controller over a plaintext JSON REST API to manage Agents, submit Tasks asynchronously, cancel or delete Tasks, and query instantaneous Task status and Task Results in either human-readable or JSON format.

## User Stories

1. As an operator, I want to start the Controller with default loopback REST (`127.0.0.1:8080`) and gRPC (`127.0.0.1:50051`) listen addresses or override them via CLI arguments and environment variables, so that I can deploy the Controller without configuration files.
2. As an operator, I want to start an Agent on a Linux host pointing at the Controller's gRPC endpoint, so that the host registers itself without requiring the Controller to dial into the host.
3. As an operator, I want an Agent's Agent ID to default to its system hostname while allowing an explicit `--agent-id` override, so that Agents have human-meaningful identities out of the box and can also run multiple distinct instances in test or container environments.
4. As an operator, I want the Controller to reject a new Session with `ALREADY_EXISTS` if an Online Agent already holds the same Agent ID, so that an accidental duplicate Agent instance cannot silently hijack an active Agent's identity.
5. As an operator, I want an Agent to report its hostname, OS name, kernel version, binary version, and maximum Task concurrency upon registration, and for the Controller to record peer IP, first registration timestamp, latest heartbeat timestamp, and Online/Offline status, so that I have full visibility into registered hosts.
6. As an operator, I want each Online Agent to send periodic heartbeats and for the Controller to mark the Agent Offline if neither a heartbeat nor a Task report arrives within the timeout window, so that stale connections are detected automatically.
7. As an operator, I want a disconnected Agent to automatically reconnect and re-register using bounded exponential backoff, so that Agents recover seamlessly from transient network interruptions or Controller restarts.
8. As an operator, I want to list all known Agents via `sa-cli agent list`, seeing both Online and Offline Agents along with their status and host metadata, so that I can survey fleet health at a glance.
9. As an operator, I want to inspect a single Agent's full metadata via `sa-cli agent get`, so that I can verify version, concurrency capacity, peer address, and heartbeat recency for a specific host.
10. As an operator, I want to gracefully stop an Online Agent via `sa-cli agent shutdown`, causing the Agent to cancel any running Tasks, clean up their process groups, report their final outcomes, close its Session, and exit cleanly, so that I can decommission an Agent remotely.
11. As an operator, I want a shutdown request against an Offline Agent to be rejected with a conflict error, so that I know immediately the Agent is not reachable to receive the signal.
12. As an operator, I want to delete an Offline Agent's record from the Controller via `sa-cli agent delete` while preventing deletion of Online Agents, so that I can clean up retired hosts without corrupting active Sessions.
13. As an operator, I want to submit a Shell Task to an Online Agent via `sa-cli task shell` and immediately receive a generated Task ID without blocking until the command finishes, so that long-running commands do not tie up my terminal.
14. As an operator, I want a Shell Task to execute its command line via `sh -c` in a dedicated process group, with the Agent collecting stdout and stderr separately and delivering them to the Controller in a single Task Result only after the command Succeeds, so that the Agent–Controller protocol stays simple and every stored Task Result is complete.
15. As an operator, I want every Shell Task to enforce a timeout (defaulting to 60 seconds and overridable per Task) that terminates the entire spawned process group when exceeded and marks the Task `TimedOut`, so that hung commands and their child processes cannot leak resources on Agent hosts.
16. As an operator, I want a Shell Task whose command exits with code zero to transition to `Succeeded` with its Shell Output stored as the Task Result, and any non-zero exit code to transition to `Failed` with the exit code preserved and no Shell Output, so that command failure is clearly reflected in Task state.
17. As an operator, I want to submit a Process Snapshot Task targeting a specific PID (`--pid`) and immediately receive a Task ID, so that I can capture structured process state without crafting brittle shell pipelines.
18. As an operator, I want to choose which Snapshot Fields (`basic`, `cpu`, `memory`, `cmdline`, `exe`, `io`, `fd_count`, `fds`, `environ`, or `all`) a Process Snapshot Task collects—while defaulting to the lightweight set (`basic`, `cpu`, `memory`, `cmdline`, `exe`, `io`, `fd_count`) when omitted—so that I only pay the cost and sensitivity of heavy fields like `fds` and `environ` when needed.
19. As an operator, I want unknown Snapshot Field names to be rejected immediately with a validation error when submitting a Task, so that typos in field names fail fast instead of silently omitting data.
20. As an operator, I want the captured process in a Process Snapshot to always include its `pid` and `name`, and for any individual Snapshot Field that cannot be read due to insufficient privileges to record a per-field error without failing the entire Process Snapshot Task, so that non-root Agents still return all accessible process data.
21. As an operator, I want Task submission against an Offline Agent to be rejected immediately with a conflict error and against an unknown Agent ID with a not-found error, so that Tasks are never silently queued for unreachable hosts.
22. As an operator, I want an Agent to enforce a configurable maximum concurrent Task limit (defaulting to 8) and reject excess dispatched Tasks as `Failed` with a busy reason, so that an Agent host cannot be overwhelmed by runaway Task submissions.
23. As an operator, I want to list Tasks via `sa-cli task list` with optional filters by Agent ID and Task state, so that I can quickly locate active or failed Tasks.
24. As an operator, I want to query the instantaneous state of a Task, and its Task Result once it has Succeeded, via `sa-cli task get`, without client-side polling loops, so that each invocation gives a deterministic point-in-time view.
25. As an operator, I want `sa-cli task get` on a Succeeded Shell Task to display stdout followed by stderr by default while supporting `--stdout` and `--stderr` flags to print a single stream, so that I can either read the full Shell Output or isolate standard output from diagnostic stderr noise.
26. As an operator, I want to request cancellation of a `Pending` or `Running` Task via `sa-cli task cancel` and see the actual outcome on the Controller. If cancellation takes effect, the Agent terminates any spawned process group and reports `Cancelled`. The Controller rejects cancellation of non-active Tasks with a conflict error.
27. As an operator, I want an Agent Instance to keep executing locally running Tasks when its Session drops and to attempt once to send each terminal outcome over its current Session. I want the Controller to immediately mark unfinished Tasks `Lost` and accept a late terminal outcome from the original Agent Instance after reconnect, so that transient disconnects are visible while work can still finish.
28. As an operator, I want each Task Result capped at 1 MiB (configurable on the Controller and enforced by the Agent while collecting), truncating excess data and setting a `truncated` indicator on the Task Result, so that verbose commands cannot exhaust Agent or Controller memory.
29. As an operator, I want the Controller to retain at most 1000 Tasks in memory by default (configurable), evicting the oldest non-active Tasks first while never evicting `Pending` or `Running` Tasks, so that long-lived Controller instances stay within bounded memory.
30. As an operator, I want to manually delete a non-active Task via `sa-cli task delete` while rejecting deletion of `Pending` or `Running` Tasks, so that I can discard large or unneeded Task Results early.
31. As an operator or automation author, I want CLI commands to output clean human-readable text by default and structured JSON for executed commands with `--json`, so that the same CLI works interactively and in scripts.
32. As an operator, I want `sa-controller`, `sa-agent`, and `sa-cli` to emit structured diagnostic logs to stderr controlled by `RUST_LOG`, so that operational logs never corrupt stdout output or `--json` pipelines.

## Implementation Decisions

### Workspace and Crate Responsibilities

- Organize the repository as a single Rust Cargo workspace with four crates:
  - `sa-proto`: Protobuf schema and generated `tonic`/`prost` types for the Agent–Controller Session protocol.
  - `sa-controller`: Central service hosting both the `manage` and `task` gRPC services and the JSON REST server over shared in-memory state; exposes a library startup entrypoint taking runtime configuration as well as the binary entrypoint.
  - `sa-agent`: Linux host daemon managing the outbound gRPC Session, heartbeats, reconnection loop, concurrency semaphore, Shell Task runner, and Process Snapshot Task collector; exposes both library and binary entrypoints.
  - `sa-cli`: Operator command-line tool communicating exclusively with the Controller's REST API; exposes a testable library runner accepting parsed/raw arguments and output writers alongside its binary entrypoint.
- Rely on mature ecosystem libraries in accordance with repository rules: `tokio` for async runtime and process execution, `tonic` and `prost` for gRPC, `axum` for REST HTTP routing, `reqwest` for the CLI HTTP client, `clap` for CLI/daemon argument and environment variable parsing, `procfs` for Linux procfs parsing, `nix` and `uzers` (or equivalent mature Unix crates) for process-group signaling and UID-to-username lookup, `serde` and `serde_json` for JSON serialization, `uuid` for UUID v4 Task IDs, and `tracing` plus `tracing-subscriber` for stderr logging.
- All communication is plaintext (HTTP/1.1 for REST, HTTP/2 cleartext for gRPC) without application authentication, per ADR-0001. Both listeners bind to loopback by default. Remote access requires an explicit bind on an isolated management network. Restrict REST access to authorized operators or automation and gRPC access to trusted Agent hosts. Reaching REST grants access to Shell Task execution with the Agent account's permissions and to collected Task Results.

### Daemon Configuration

CLI flags override environment variables, which override built-in defaults. Accept durations with units such as `150ms`, `30s`, and `5m`.

| Binary | Flag | Environment variable | Default |
| --- | --- | --- | --- |
| `sa-controller` | `--rest-listen` | `SA_CONTROLLER_REST_LISTEN` | `127.0.0.1:8080` |
| `sa-controller` | `--grpc-listen` | `SA_CONTROLLER_GRPC_LISTEN` | `127.0.0.1:50051` |
| `sa-controller` | `--heartbeat-timeout` | `SA_CONTROLLER_HEARTBEAT_TIMEOUT` | `30s` |
| `sa-controller` | `--max-agents` | `SA_CONTROLLER_MAX_AGENTS` | `1000` |
| `sa-controller` | `--max-tasks` | `SA_CONTROLLER_MAX_TASKS` | `1000` |
| `sa-controller` | `--dispatch-queue-capacity` | `SA_CONTROLLER_DISPATCH_QUEUE_CAPACITY` | `64` per Session |
| `sa-controller` | `--max-result-bytes` | `SA_CONTROLLER_MAX_RESULT_BYTES` | `1048576` |
| `sa-controller` | `--shell-timeout` | `SA_CONTROLLER_SHELL_TIMEOUT` | `60s` |
| `sa-controller` | `--snapshot-timeout` | `SA_CONTROLLER_SNAPSHOT_TIMEOUT` | `10s` |
| `sa-agent` | `--controller` | `SA_AGENT_CONTROLLER` | `http://127.0.0.1:50051` |
| `sa-agent` | `--agent-id` | `SA_AGENT_ID` | System hostname |
| `sa-agent` | `--heartbeat-interval` | `SA_AGENT_HEARTBEAT_INTERVAL` | `10s` |
| `sa-agent` | `--max-concurrency` | `SA_AGENT_MAX_CONCURRENCY` | `8` |
| `sa-agent` | `--reconnect-initial-delay` | `SA_AGENT_RECONNECT_INITIAL_DELAY` | `1s` |
| `sa-agent` | `--reconnect-max-delay` | `SA_AGENT_RECONNECT_MAX_DELAY` | `30s` |

### Agent–Controller gRPC Session Protocol

The Controller exposes two services on the same gRPC endpoint (ADR-0002). The Agent initiates every RPC over one outbound connection.

#### Session setup

1. The Agent calls the unary `manage.register` RPC with `agent_id`, the Agent Instance's identifier, `hostname`, `os`, `kernel_version`, `agent_version`, and `max_concurrency`. The Controller rejects a duplicate Online or pending Agent ID with `ALREADY_EXISTS`, a new Agent ID beyond capacity with `RESOURCE_EXHAUSTED`, or an invalid request with `INVALID_ARGUMENT`.
2. The Controller reserves the Agent ID and capacity and returns a fresh Session ID. The Agent includes this ID in the initial gRPC metadata of every subsequent RPC for that Session.
3. The Agent opens the server-streaming `task.subscribe` RPC. The Controller accepts one subscription per Session, marks the Agent Online, and sends readiness as the first response before any commands. The Agent waits for readiness before sending heartbeats or reports.

The Controller rejects unknown or expired Session IDs, duplicate subscriptions, and premature heartbeats or reports without disrupting a valid Session. If setup times out, it invalidates the pending Session ID and releases the reservation.

#### Command delivery

The Controller drains one ordered queue into the `task.subscribe` response stream. Each response after readiness carries one command.

- Dispatch Shell Task carries `task_id`, command string, timeout duration, and `max_result_bytes`.
- Dispatch Process Snapshot Task carries `task_id`, target selector (`pid`), deduplicated list of requested Snapshot Fields, timeout duration, and `max_result_bytes`.
- Cancel Task identifies the Task by `task_id`.
- Shutdown Agent instructs the Agent to cancel active Tasks, drain reports, and exit.

The Agent applies commands to local state in receive order without waiting for execution or cleanup to finish. Cancel and Shutdown cannot overtake earlier dispatches. Commands require no acknowledgment.

#### Heartbeats and reports

- Each unary `manage.heartbeat` call sends one timestamped heartbeat and returns an acknowledgment. Heartbeats run independently of report delivery.
- Each unary `manage.report` call sends one of the following reports and returns an acknowledgment.
  - Task started report: carries `task_id`, transitioning the Task on the Controller from `Pending` to `Running`.
  - Task finished message: carries `task_id`, terminal status (`Succeeded`, `Failed`, `TimedOut`, `Cancelled`), optional exit code, and optional error/detail message. On `Succeeded`, it also carries the Task Result and its `truncated` flag. The result payload is separate raw `stdout` and `stderr` byte strings for a Shell Task or compact UTF-8 JSON bytes for a Process Snapshot Task. The Task finished message is the sole carrier of Task Result data (ADR-0004 and ADR-0005).

The Agent sends reports in queue order with at most one report RPC in flight per Session. All unary calls have deadlines. If a heartbeat or report call fails or times out, the Agent closes the affected Session. It never retries or replays an unacknowledged report (ADR-0004).

#### Protocol limits

- Both peers use a 9 MiB gRPC encoding and decoding limit per message. The Controller validates at startup that `max_result_bytes` is between 1 KiB and 8 MiB inclusive and the default Task timeouts are between 1 ms and 1 hour inclusive.
- Registration metadata strings have a 1 KiB limit each. An Agent ID must contain 1–253 ASCII letters, digits, periods, hyphens, or underscores. `.` and `..` are invalid IDs. Task diagnostic strings are capped at 4 KiB and truncated at a UTF-8 character boundary. The Controller rejects commands over 64 KiB before admitting a Task.

### Agent Lifecycle, Heartbeats, Reconnection, and Shutdown

- Agent ID defaults to the host's hostname and can be overridden via `--agent-id` or `SA_AGENT_ID`.
- Each Agent Instance has a distinct identifier that persists across its reconnects and changes on process restart. The identifier correlates Task ownership across Sessions. The management network controls access. Only the current Session can refresh the Agent's heartbeat, submit Task reports, or cause the Agent to transition Offline on disconnect.
- When the Controller accepts `task.subscribe` for a registered Agent ID:
  - If the Agent ID was previously known and Offline, preserve its original `first_registered_at` timestamp, update host metadata, peer IP, and `last_heartbeat_at`, and transition it to `Online`.
  - For a new Agent ID, create an `Online` record with `first_registered_at` and `last_heartbeat_at` set to the time the subscription was accepted.
- The Controller retains up to `max_agents` known Agent records, including Online and Offline records. The default is 1,000 and is configurable. At capacity, existing Agent IDs can still register after going Offline. An operator must delete an Offline record before a new Agent ID can register.
- The Agent calls `manage.heartbeat` every 10 seconds by default (configurable). Each valid heartbeat or report on the current Session refreshes `last_heartbeat_at`. The Controller ends the subscription when the time since `last_heartbeat_at` reaches the configured timeout (default 30 seconds).
- When the current `task.subscribe` stream ends, the Controller invalidates the Session ID, marks the Agent `Offline`, and marks unfinished Tasks `Lost`. Completing an individual unary RPC successfully leaves the Session open.
- Upon connection failure, setup failure, or loss of the command stream (other than explicit `Shutdown`), the Agent does **not** kill locally running Tasks (per ADR-0003): running Tasks continue executing normally under their Task timeout and remain counted against `max_concurrency` until they finish, while the Agent retries connecting indefinitely using exponential backoff starting at 1 second up to a maximum of 30 seconds (configurable), resetting the backoff delay once the Session is ready.
- The Agent keeps each running Task's Shell Output or Process Snapshot in bounded per-Task memory. At completion, timeout, or cancellation, it makes one immediate attempt to enqueue the Task finished message on the current Session's bounded outbound queue for `manage.report`. It discards the report if no Session is current. If a current Session cannot enqueue it, the Agent discards the report and closes that Session. Queued reports are sent in order and discarded when their Session drops. `TaskStarted` is sent only on the current Session at start time. Reconnect does not replay reports.
- Once the Controller queues Shutdown, it stops admitting new Tasks and Cancel requests for that Session. Earlier dispatches and Cancel requests retain their place before Shutdown. Repeated Shutdown requests return `202 Accepted` until the Session closes. On receiving Shutdown, the Agent stops accepting work and reconnecting, cancels locally running Tasks, and reports their actual outcomes. After shell cleanup and reporting snapshot cancellations, it gives queued and in-flight reports up to five seconds to drain, ends the subscription, and exits with status code 0. An outstanding snapshot read whose outcome was already reported may continue until Agent exit. When the current Session closes, the Controller marks the Agent `Offline` and applies the ordinary `Lost` transition to unfinished Tasks.

### Task State Machine and In-Memory Storage

- Every Task is assigned a Controller-generated UUID v4 and bound to the Agent ID and the Agent Instance that owned the Session at admission.
- The Task deadline starts when the Agent admits execution. Queue time is excluded. Use a monotonic clock. The first observed completion, timeout, or cancellation determines the outcome. The execution rules below govern when that outcome is reported.
- Task states:
  - `Pending`: created on the Controller and written to the Online Agent's outbound Session queue, awaiting start or immediate terminal outcome from the Agent.
  - `Running`: the Controller received the Agent's Task started report.
  - `Succeeded`: the Agent finished collection within the deadline and reported a Task Result. A Shell Task also requires exit code zero.
  - `Failed`: the shell exited unsuccessfully or failed to spawn, the required snapshot identity could not be read, or the Agent rejected the Task (such as exceeding `max_concurrency`).
  - `TimedOut`: the Task deadline elapsed before completion. Shell Task cleanup and outstanding snapshot reads follow their respective execution rules.
  - `Cancelled`: cancelled by operator request or during graceful Agent Shutdown.
  - `Lost`: the Agent's Session disconnected while the Task was `Pending` or `Running`. Record `completed_at` at disconnect time. A `Lost` Task is eligible for eviction and manual deletion. Cancel returns `409 Conflict`. If the original Agent Instance reports a terminal outcome over its current Session while the `Lost` Task is retained, replace `Lost` with the reported state, `exit_code`, `error`, updated `completed_at`, and Task Result for `Succeeded`, subject to the per-Task size cap. Ignore late `TaskStarted` messages for `Lost` Tasks and all reports for Tasks that already have an Agent-reported terminal outcome or have been deleted or evicted. See ADR-0003.
- Retention and truncation rules on the Controller:
  - Maximum retained Tasks defaults to 1000 (configurable). When creating a new Task pushes total stored Tasks above the limit, evict the oldest non-active Tasks (ordered by `completed_at`) until within the limit. Never evict `Pending` or `Running` Tasks; if active Tasks alone occupy every `max_tasks` slot, reject new Task creation with HTTP `503 Service Unavailable`.
  - Queue Dispatch, Cancel, and Shutdown per Session in the order the Controller admits them. Allow 64 queued dispatches per Session by default with a configurable limit. Reserve 64 queue slots for Cancel and one dedicated slot for Shutdown. Coalesce a repeated Cancel while its first copy is still queued. If a dispatch or Cancel cannot be queued immediately because its capacity is full, return `503 Service Unavailable`. A rejected dispatch creates no Task.
  - Maximum Task Result size per Task (`max_result_bytes`) defaults to 1 MiB, is configurable on the Controller within the protocol bounds, and is sent in every dispatch. For Shell Tasks, cap combined raw stdout and stderr bytes and keep draining both pipes after the cap. For Process Snapshot Tasks, cap the compact UTF-8 JSON bytes of the Process Snapshot, retaining its required fields. Set `truncated: true` when any data is omitted due to the byte cap. The Controller re-applies the same cap to received results.
- Deleting an Offline Agent record does not implicitly fail historical non-active Tasks; historical Tasks retain their `agent_id` string until evicted or deleted.

### Shell Task Execution on the Agent

- Concurrency gate: check active Task count against `max_concurrency` (default 8). If full, immediately report `Failed` with reason indicating Agent concurrency limit reached.
- Spawn `sh -c <command>` in a new process group (`pgid` equal to child PID) with piped stdout and stderr and null stdin, inheriting the Agent user's credentials and environment.
- Read stdout and stderr concurrently into two separate in-memory buffers sharing the per-Task `max_result_bytes` cap, always draining both pipes until EOF. Preserve raw bytes over gRPC and convert lossily to UTF-8 at the Controller REST representation so terminal and JSON consumers always receive valid text.
- A Shell Task requires exit code zero and EOF on both pipes before it can succeed with the Shell Output. An unsuccessful shell exit triggers process-group cleanup without waiting for EOF and produces `Failed`. Record its exit code if available and include the terminating signal in the diagnostic if applicable. A spawn failure also produces `Failed` with its diagnostic. Both failure paths discard collected output.
- Enforce Task timeout through output collection (default 60 seconds, configurable on the Controller and overridable per request). When timeout, Cancel, or Shutdown takes effect, terminate members of the Task's dedicated process group with `SIGKILL`, reap the shell, stop or drain readers, discard collected output, and attempt once to send `TimedOut` or `Cancelled` over the active Session. Cleanup applies even when the shell has exited and another member of its process group still holds an output pipe open. If the shell has exited zero and both pipes reach EOF, clean up any remaining members of its process group before reporting `Succeeded`.

### Process Snapshot Task Execution on the Agent

- Target resolution:
  - Resolve `pid` to one process at the start of collection. Report `Failed` if the required process identity cannot be read. If the identified process later vanishes, retain fields already read and record per-field errors for unavailable fields. Collect fields only from that process, including when Linux reuses its PID during collection.
- Snapshot Fields:
  - The Process Snapshot has shape `{ pid, name, captured_at, fields }`. `pid` identifies the process, `name` is its `comm`, `captured_at` is an RFC 3339 UTC timestamp, and `fields` is an object keyed by retained Snapshot Field names. Convert non-UTF-8 text lossily.
  - Supported selectable Snapshot Fields:
    - `basic`: `ppid`, `state`, `uid`, `username` (optional if UID has no passwd entry), `threads`, `start_time_unix_ms`.
    - `cpu`: `utime_ms`, `stime_ms` (converted from clock ticks via system `CLK_TCK`).
    - `memory`: `rss_bytes` (converted from pages via system page size), `vsz_bytes`.
    - `cmdline`: vector of command-line arguments.
    - `exe`: `{ path, cwd }` with the executable target path and current working directory target path.
    - `io`: `rchar`, `wchar`, `read_bytes`, `write_bytes` from proc io statistics.
    - `fd_count`: count of open file descriptors.
    - `fds`: `{ entries, fds_truncated }`. `entries` is a list of `{ fd, target }` pairs sorted by fd number and capped at 1024 entries. `fds_truncated` indicates when that entry limit was reached and more entries existed.
    - `environ`: an ordered list of `{ key, value }` entries in the order read from the process, preserving duplicate keys.
  - Default Snapshot Field set when omitted or empty: `basic`, `cpu`, `memory`, `cmdline`, `exe`, `io`, `fd_count`.
  - `all` must be supplied by itself and expands to all supported Snapshot Fields. Deduplicate lists of explicit Snapshot Field names.
  - Each requested Snapshot Field retained within the size cap is represented under `fields` as either `{ ok: <structured value> }` or `{ error: <string reason> }`. Permission errors and vanished entries can coexist with successful fields in the result.
  - Visit requested fields in the order listed above, independent of request order. When a field would exceed the remaining budget, omit it, set `truncated: true`, and continue through the later fields. Include a field's error when it fits the same budget.
- Enforce Process Snapshot Task timeout (default 10 seconds, configurable on the Controller and overridable per request). Report `TimedOut` at the deadline or `Cancelled` when cancellation takes effect. Discard partial results and retain the concurrency slot until any in-progress blocking read returns. Session loss during collection leaves execution subject to the same timeout and cancellation rules. The Agent attempts once to send the terminal outcome as specified in ADR-0003 and ADR-0004.

### Controller REST API Contract

- Use `/api/v1` and `application/json` for JSON bodies. The HTTP request body limit is 512 KiB, with `413 Payload Too Large` for an oversized body. Use `{ "error": { "code": "<machine_code>", "message": "<human_message>" } }` for errors. Absent optional metadata is omitted. Render timestamps in RFC 3339 UTC except explicitly named numeric fields such as `start_time_unix_ms`.
- Keep error codes stable. Use `invalid_request` for invalid input, `request_too_large` for the HTTP body limit, `agent_not_found` or `task_not_found` for lookup failures, `agent_offline`, `agent_online`, `agent_shutting_down`, `task_active`, or `task_not_active` for state conflicts, and `task_capacity_exhausted` or `session_queue_full` for admission capacity. The CLI uses `transport_error` for a failed HTTP exchange.
- Agent endpoints:
  - `GET /api/v1/agents`: returns `200 OK` with a list of all Agents sorted by `agent_id`, including `agent_id`, `status` (`online` | `offline`), `hostname`, `os`, `kernel_version`, `agent_version`, `max_concurrency`, `peer_addr` (IP string), `first_registered_at`, and `last_heartbeat_at`.
  - `GET /api/v1/agents/{id}`: returns `200 OK` with single Agent object, or `404 Not Found`.
  - `POST /api/v1/agents/{id}/shutdown`: queues Shutdown on the current Session and returns a bodyless `202 Accepted` upon admission or when Shutdown is already admitted on that Session. Returns `404 Not Found` if unknown or `409 Conflict` if Offline.
  - `DELETE /api/v1/agents/{id}`: deletes Offline Agent record and returns `204 No Content`; returns `404 Not Found` if unknown, `409 Conflict` if Online.
- Task endpoints:
  - `POST /api/v1/tasks`: accepts `agent_id` and a `spec` object tagged by `spec.kind`. Use `shell` with `command` and optional `timeout_ms`, or `snapshot` with `target` (`{ "pid": u32 }`), an optional `fields` array, and optional `timeout_ms`. Return `400 Bad Request` for commands over 64 KiB, whitespace-only commands, NUL in commands, PIDs outside `1..=2147483647`, timeouts outside `1..=3600000` milliseconds, or invalid Snapshot Field selections. Return `404 Not Found` for an unknown Agent, `409 Conflict` for an Offline Agent or a Session with Shutdown already admitted, and `503 Service Unavailable` when storage or dispatch capacity is full. On admission, create a `Pending` Task, queue its dispatch to the current Session, and return `201 Created` with its summary (`task_id`, `agent_id`, `kind`, `state`, `created_at`). Across REST JSON and query parameters, `state` uses lowercase `snake_case` (`pending`, `running`, `succeeded`, `failed`, `timed_out`, `cancelled`, `lost`).
  - `GET /api/v1/tasks`: accepts optional query parameters `agent_id` and `state`. Returns `200 OK` with Task summaries ordered newest first by `created_at`, with ascending `task_id` as a tie-breaker. Include metadata, `state`, `created_at`, optional `started_at`, optional `completed_at`, `truncated` (`false` unless `Succeeded` with a truncated Task Result), optional `exit_code`, and optional `error`. Result bodies are available through the detail endpoint.
  - `GET /api/v1/tasks/{id}`: returns `200 OK` with full Task detail including instantaneous `state`, `created_at`, optional `started_at`, optional `completed_at`, `truncated` (`false` unless `Succeeded` with a truncated Task Result), optional `exit_code`, optional `error`, and `result` containing the Task Result when `Succeeded` (`stdout` and `stderr` strings for Shell Tasks, `process` Process Snapshot object for Process Snapshot Tasks; `null` in every other state); `404 Not Found` if unknown.
  - `POST /api/v1/tasks/{id}/cancel`: queues Cancel for a `Pending` or `Running` Task on the current Session and returns `202 Accepted` with the current Task summary upon admission. The Agent reports the actual terminal outcome. If execution already finished when cancellation reaches it, its existing outcome stands. Returns `404 Not Found` if unknown, `409 Conflict` if the Task is non-active (`Succeeded`, `Failed`, `TimedOut`, `Cancelled`, or `Lost`) or Shutdown has already been admitted on that Session, and `503 Service Unavailable` if Cancel cannot be queued because reserved capacity is full.
  - `DELETE /api/v1/tasks/{id}`: removes a non-active Task (`Succeeded`, `Failed`, `TimedOut`, `Cancelled`, or `Lost`) from memory and returns `204 No Content`; returns `404 Not Found` if unknown, `409 Conflict` if `Pending` or `Running`.

### CLI Interface and Output Behavior

- Global options: `--controller <URL>` (env `SA_CONTROLLER`, default `http://127.0.0.1:8080`) and `--json`.
- Subcommands:
  - `sa-cli agent list`
  - `sa-cli agent get <id>`
  - `sa-cli agent shutdown <id>`
  - `sa-cli agent delete <id>`
  - `sa-cli task shell <agent-id> [--timeout <duration>] -- '<command>'` (passes one command string verbatim)
  - `sa-cli task snapshot <agent-id> --pid <pid> [--fields <comma-separated-or-all>] [--timeout <duration>]`
  - `sa-cli task list [--agent <id>] [--state <state>]` (`--state` accepts `pending`, `running`, `succeeded`, `failed`, `timed_out`, `cancelled`, `lost`)
  - `sa-cli task get <task-id> [--stdout | --stderr]` (each stream flag is mutually exclusive with the other and with `--json`)
  - `sa-cli task cancel <task-id>`
  - `sa-cli task delete <task-id>`
- Human-readable mode prints aligned tables/summaries for list commands, clear metadata headers plus stdout followed by stderr under separate headers or a formatted Process Snapshot section for `task get`, and exits with non-zero CLI exit code on HTTP/transport errors while printing concise error messages to stderr.
- A stream flag writes only the selected stream's captured text to stdout for a `Succeeded` Shell Task. If that stream is unavailable, print an error to stderr and exit nonzero.
- JSON mode writes one JSON value to stdout for each command that runs. Write the response body for a successful JSON response, `null` for a successful bodyless response, and the JSON error envelope for an HTTP or transport failure. Exit nonzero on errors. Diagnostic logs go to stderr.
- Parse `--timeout` with the same duration syntax as daemon configuration and send the resulting millisecond value through REST.

## Testing Decisions

### What Makes a Good Test

- Verify observable behavior and domain invariants—HTTP status codes, JSON/CLI outputs, Task state transitions, child process cleanup, and retention/truncation invariants—rather than private implementation details.
- Keep business logic in plain functions over domain types so state transitions, validation, eviction, truncation, and backoff rules can be exercised directly with simulated inputs and outputs without starting a server or client.
- Avoid mocking transport or protocol layers: integration tests run the real axum REST server, both real tonic services (`manage` unary calls and the `task.subscribe` response stream), real Agent runtime, and real OS child processes on loopback ephemeral ports (`127.0.0.1:0`) with shortened configurable timers (millisecond-scale heartbeat/timeout settings) so tests remain fast and deterministic.
- Run the full suite and measure the required 100% project-wide coverage on Linux under unprivileged credentials.

### Agreed Testing Seams

1. **Pure Business-Logic Seam (`cargo test`)**:
   - Exercise plain domain functions directly over constructed domain inputs without network frameworks or I/O: Agent registration/heartbeat/reconnection state transitions, Task state machine transitions (including `Lost` and late terminal overwrites), `max_tasks` eviction ordering, `max_result_bytes` truncation accounting, Snapshot Field validation and `all`/default expansion, concurrency slot accounting, and exponential backoff calculation.
2. **Primary End-to-End Seam (CLI Runner + Controller REST API over In-Process Controller and Agent)**:
   - Bind the in-process `sa-controller` to ephemeral ports and connect one or more in-process `sa-agent` instances. Exercise scenarios through both the `sa-cli` library entrypoint (capturing stdout/stderr buffers and exit status) and direct HTTP REST calls:
     - Agent registration, host metadata reporting, duplicate Online or pending Agent ID rejection (`ALREADY_EXISTS`), setup timeout releasing a pending registration, readiness preceding all commands, duplicate subscription rejection without disrupting the original stream, rejection of stale Session IDs after reconnect, transition to `Offline` on heartbeat expiry or loss of the command stream, exponential-backoff reconnection back to `Online`, graceful `Shutdown` cancelling active Tasks before exit, and `Offline`-only Agent deletion (`409` while Online).
     - Shell Task lifecycle: `Succeeded` with separate stdout/stderr Shell Output and `--stdout`/`--stderr` filtering, no Task Result visible while `Running`, non-zero exit `Failed` with exit code and no Shell Output, `TimedOut` verifying process group cleanup even after the shell exits while another group member holds an output pipe open, `Cancelled` mid-execution, and 1 MiB output truncation setting `truncated: true`.
     - Process Snapshot Task lifecycle: `--pid` capture, missing target PID `Failed`, default Snapshot Fields vs explicit `--fields` vs `--fields all`, invalid field `400`, and >1024 open file descriptors triggering `fds_truncated`.
     - Admission and ownership: a saturated dispatch queue returns `503` without storing a Task. At the Agent-record cap, known Agent IDs can reconnect. Cancel acceptance can race with normal completion. Shutdown acceptance closes admission for its Session. A replacement Agent Instance using the same Agent ID cannot resolve the original instance's `Lost` Task, and stale Session cleanup leaves the current Session intact.
     - Boundary cases: pause command consumption, fill the dispatch queue, enqueue Cancel and Shutdown, then resume and verify the Agent applies all commands in admission order. Duplicate control requests coalesce while queued. Snapshot collection can omit an oversized field and keep later fields, and an outstanding read keeps its slot after the terminal outcome is reported. Commands at the size limit pass through unchanged, oversized commands are rejected before admission, and a maximum-size Task Result fits the gRPC envelope. JSON output includes `null` for an empty success and an error object for a failed request.
     - Delivery and shutdown: a full Agent report queue closes the Session and causes unreported Tasks to become `Lost`. A repeated Shutdown remains accepted while the Session drains, and new Tasks or Cancel requests receive a conflict. Delay a report response and verify heartbeats continue while the next report waits. A report timeout closes the Session without replay. A report still queued when the Session closes is discarded and remains absent after reconnect.
     - Public contracts: reject invalid Agent IDs, Task inputs, and oversized HTTP bodies with stable error codes. Verify Snapshot JSON shape, missing optional metadata, result nullability, Task ordering, and CLI flag precedence over environment variables and defaults.
     - Fault and capacity behavior: Session drop mid-Task where the Agent reconnects before completion (Controller immediately marks the Task `Lost`, Agent keeps the Task running without killing it, then sends the Task finished message with its Task Result on the new Session so the Controller overwrites `Lost` into the final state); Session drop where the Task finishes while still disconnected or sending fails (Agent lets the Task finish normally and discards the result without retrying, so the Task stays `Lost` after a later reconnect); Offline Agent Task rejection (`409`); Agent `max_concurrency` overflow failing excess Tasks (including Tasks still running across a disconnect continuing to occupy concurrency slots); Controller `max_tasks` eviction removing oldest non-active Tasks while sparing active Tasks; non-active-only Task deletion (`409` while active, and late Agent reports for deleted `Lost` Tasks ignored); and `--json` vs human-readable CLI output parity.
3. **Narrow Secondary Seam (Injectable Procfs Root Path on Agent Snapshot Collector)**:
   - Allow passing a custom procfs root to the Process Snapshot reader to test missing entries. Exercise per-field `EACCES` with controlled unprivileged Linux credentials.

### Prior Art

- This is a greenfield repository with no pre-existing codebase tests; the in-process ephemeral-port Controller + Agent harness established for this MVP will serve as the canonical integration testing pattern for future features.

## Out of Scope

- TLS encryption, mTLS, token authentication, RBAC, or multi-tenant isolation (covered by ADR-0001).
- Controller-initiated network connections to Agents.
- Periodic or continuous process metric sampling, CPU percentage delta calculation, time-series aggregation, or historical charting.
- Client-side polling loops (`--follow`), cursor/offset result streaming over REST, or Server-Sent Events (SSE) / WebSocket push to the CLI.
- Live or partial Task output while a Task is `Running`, chronological interleaving of stdout and stderr, and any stdout/stderr or snapshot data for Tasks that end in a state other than `Succeeded` (covered by ADR-0004).
- Persistent storage (SQLite, PostgreSQL, disk logs) on either Controller or Agent, high-availability/clustered Controller deployments, or persistent/retried Task Result delivery after a Task finishes while disconnected (covered by ADR-0003).
- Multi-Agent batch Task entities (fan-out across multiple Agents in a single Task resource).
- Process Snapshot Task targeting by process name (`--name`) or any multi-process matching; only single-PID targeting is supported.
- Remote Agent installation, binary self-upgrade, or OS service restart management.
- Custom working directory, custom environment variables, stdin piping, PTY allocation, sandboxing, privilege dropping, or cleanup of processes outside the Shell Task's dedicated process group.
- Non-Linux Agent operating systems (macOS, Windows).
- Configuration files (TOML/YAML/JSON) for any of the three binaries.

## Further Notes

- Follow all rules in `AGENTS.md`: prefer mature crates over hand-rolled utilities, optimize for human readability with small focused functions and descriptive names, write zero code comments in Rust and Protobuf source files (capture rationale in ADRs and commit messages instead), and keep business logic out of gRPC/REST handlers and stream loops in plain functions over domain types so inputs and outputs can be simulated in tests.
- Refer to `GLOSSARY.md` for canonical naming across crate types, REST JSON fields, Protobuf messages, and CLI help text. Consult `docs/adr/0001-plaintext-and-no-authentication.md`, `docs/adr/0002-bidirectional-session-streams.md`, `docs/adr/0003-continue-tasks-on-session-disconnect.md`, `docs/adr/0004-deliver-task-results-once-on-success.md`, and `docs/adr/0005-measure-snapshots-as-json.md` for the architectural decisions.
