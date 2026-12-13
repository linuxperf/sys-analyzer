# Separate bidirectional Session streams by function

Target hosts may block inbound connections, so the Agent opens six persistent bidirectional gRPC streams over one outbound connection to the Controller. Each function has its own stream so heartbeats and control messages do not share a stream queue with large Task Results.

| Stream | Agent to Controller | Controller to Agent |
| --- | --- | --- |
| `register` | Agent registration | Session ID and readiness confirmation |
| `heartbeat` | Periodic heartbeat | Heartbeat acknowledgment |
| `dispatch` | Receipt acknowledgment | Shell Task or Process Snapshot Task dispatch |
| `cancel` | Receipt acknowledgment | Cancel Task |
| `shutdown` | Receipt acknowledgment | Shutdown Agent |
| `report` | Task started and finished reports, including successful Task Results | Report acknowledgment |

## Consequences

The Controller assigns a fresh Session ID during registration. The Agent goes Online once all six streams attach. Losing any stream closes the Session.

gRPC preserves order within a stream only. The Controller keeps one ordered command queue and waits for acknowledgment of the last command before switching command streams. This adds a round trip at each switch but prevents Cancel or Shutdown from overtaking a dispatch. Acknowledgment confirms that the Agent has handled the command, without waiting for Task completion.

Keeping started and finished reports together preserves their order. Report acknowledgments do not trigger retries or change the single delivery attempt in ADR-0004.
