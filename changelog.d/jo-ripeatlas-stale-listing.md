### Changes

- Collector
  - The RIPE Atlas collector lists measurements that RIPE has accepted but not yet started (`Specified`). RIPE can hold a new measurement there for over an hour. The collector did not see it, created a replacement every hour and stopped none, so testnet lost its RIPE Atlas samples and spent credits on measurements it no longer tracked. When a target has two measurements, the collector keeps the one it holds metadata for. The staleness check skips a measurement that RIPE has not started. A measurement that the collector saw waiting gets its hour to export from the time RIPE starts it, not from the time it was created. The silent-sources gauge skips a measurement that RIPE has not started and counts its age from the same start.
