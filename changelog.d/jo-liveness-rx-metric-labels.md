### Changes

- Client
  - `doublezero_liveness_control_packets_rx_total` no longer has the `peer_client_version` label. Before, each packet with a new client version made a new metric series, and `doublezerod` kept every series in memory. The metric now has only the `iface` and `local_ip` labels, as RFC 7 documents. `doublezero routes` still shows the client version of each peer.
