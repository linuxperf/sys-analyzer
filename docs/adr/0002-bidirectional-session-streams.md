# Split Session traffic between manage and task

Target hosts may block inbound connections, so the Agent calls two gRPC services on the Controller over one outbound connection. The `manage` service uses unary RPCs for Agent requests. The `task` service uses one server-streaming RPC to deliver commands in order.

| RPC | Type | Agent request | Controller response |
| --- | --- | --- | --- |
| `manage.register` | Unary | Agent registration | Fresh Session ID |
| `manage.heartbeat` | Unary | Periodic heartbeat | Heartbeat acknowledgment |
| `manage.report` | Unary | Task started or finished report, including the Task Result on success | Report acknowledgment |
| `task.subscribe` | Server streaming | Subscribe with the Session ID | Readiness confirmation followed by dispatch, Cancel Task, and Shutdown Agent commands |

## Consequences

Registration reserves the Agent ID. The Agent supplies the Session ID on every subsequent RPC. Once the Controller accepts the subscription, it marks the Agent Online and sends readiness as the first stream message. A setup timeout, heartbeat expiry, or the end of the command stream closes the Session and releases the reservation.

The Controller sends Shell Task and Process Snapshot Task dispatches, Cancel Task, and Shutdown Agent through one ordered stream. The Agent applies commands to local state in receive order without waiting for Task completion. This prevents Cancel or Shutdown from overtaking a dispatch and removes the need for acknowledgments when switching streams.

The Agent cannot send reports back through a server-streaming RPC. A separate unary call keeps large Task Results out of heartbeats. The Agent sends reports sequentially to preserve their order and never retries a terminal report if its acknowledgment is lost (ADR-0004).
