### Changes

- Dependencies
  - `osv-scanner.toml` accepts GHSA-6m9p-4h64-m6vh until 2027-03-03, for the `github.com/docker/docker` v28.5.2 client that only the e2e harness imports. The bug is in the daemon's encrypted Swarm overlay networks, and v28.5.2 is the last release of the module.
