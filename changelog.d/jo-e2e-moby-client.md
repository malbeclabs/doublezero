### Changes

- Dependencies
  - The e2e harness uses the `github.com/moby/moby/client` and `github.com/moby/moby/api` modules, and the root Go module no longer depends on `github.com/docker/docker`. `osv-scanner.toml` no longer accepts GO-2026-4883 and GHSA-6m9p-4h64-m6vh.
