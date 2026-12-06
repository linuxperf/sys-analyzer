# Use one Agent-initiated bidirectional Session

Target hosts may disallow inbound connections from the Controller. Each Agent opens one bidirectional Session that carries registration, liveness, Task dispatch and reporting, and control requests. This shares one connection lifecycle for Task traffic and Agent presence and requires only an outbound connection from each target host.
