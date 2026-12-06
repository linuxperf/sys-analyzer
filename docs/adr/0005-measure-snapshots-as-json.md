# Measure Process Snapshots as compact JSON

The Agent serializes each Process Snapshot as compact UTF-8 JSON and puts those bytes in the terminal gRPC message. This gives both peers one representation for byte accounting and lets the REST API expose the same snapshot shape. The Session envelope and Shell Output retain their Protobuf representations.
