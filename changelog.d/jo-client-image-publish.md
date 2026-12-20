### Changes

- CI
  - `release.docker.client.publish.yml` publishes the thin client image (`ghcr.io/malbeclabs/doublezero`) for testnet or mainnet-beta when dispatched on `main` with a release version. It uses no secret: the image installs the client from Cloudsmith's public repos, a read-only job builds it, and a separate job pushes it with `GITHUB_TOKEN`. It replaces the publish jobs of the disabled `release.docker.client.yml` and the manual image steps of infra's release runbooks. The environment tags only move forward: a dispatch of an older release than they carry publishes its versioned tag alone, unless `rollback` is set. A rollback to a release already published moves them to that published image instead of pushing a new build.
