### Changes

- Telemetry
  - The telemetry agent's gNMI tunnel client cancels a connection attempt that has not registered within one minute and tries again. Before, one blocked DNS lookup, dial or register call stopped the client until the agent restarted, and the device sent no gNMI state.
  - The gNMI tunnel client starts its backoff again after a session that stayed up for 30 seconds. Before, every reconnect after the routine server reset waited about one minute, because each session ends with an error.
