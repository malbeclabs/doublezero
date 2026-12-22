### Changes

- Client
  - `doublezero_liveness_control_packets_rx_total` no longer has the `peer_client_version` label. The metric now has only the `iface` and `local_ip` labels, as RFC 7 documents, so its number of series stays fixed. `doublezero routes` still shows the client version of each peer.
