# Use plaintext on an isolated management network

The MVP relies on an isolated management network for access control and uses plaintext REST and gRPC without application authentication. Both listeners default to loopback, and remote access requires an explicit bind on that network. This avoids application certificate and credential provisioning, with access to REST granting the ability to run diagnostics under the Agent account and read their results.
