### Changes

- Collector
  - The RIPE Atlas collector records a lost ping as a zero RTT sample. The telemetry program derives
    the time of a sample from its position, so the missing samples moved the later samples of a lossy
    circuit to earlier times.
