# AGENTS.md

This file provides guidance to coding agents (Claude Code, Codex, Cursor and others) when working with code in this repository. `CLAUDE.md` imports it, so edit this file, not `CLAUDE.md`.

## Project Overview

DoubleZero is a protocol for building and operating high-performance, permissionless networks — a global dedicated-fiber network for distributed systems like blockchains. Service contributors deploy devices and register them and their links onchain; users connect via GRE tunnels and receive optimized routes via BGP, in unicast (IBRL) or multicast modes. The codebase is a hybrid Rust/Go monorepo with TypeScript and Python SDKs.

**Two distinct chains.** The **DoubleZero Ledger** is the protocol's own Solana-based cluster, run by its own validators; the serviceability, telemetry, geolocation, and record programs in this repo are deployed there, reached via `ledger_rpc_url`. **Solana L1** is a separate network reached via `solana_l1_rpc_url`: it carries the 2Z utility token and hosts the feed-subscription program. The environment mapping is not the identity — DZ testnet's feed-subscription program lives on Solana devnet, not Solana testnet. A lookup pointed at the wrong cluster does not error; the account simply is not there, so the caller silently takes its not-found path.

### Architecture (key components)

| Component        | Language                                            | Purpose                                                                                      |
| ---------------- | --------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| `smartcontract/` | Rust                                                | DoubleZero Ledger programs (serviceability, telemetry, geolocation, record) + CLI            |
| `client/`        | Rust (`doublezero` CLI) + Go (`doublezerod` daemon) | End-user connectivity — GRE tunnels, BGP sessions                                            |
| `controlplane/`  | Go                                                  | Controller pushes configs to devices; agent runs on Arista EOS; funder, monitor, admin tools |
| `telemetry/`     | Go                                                  | Flow ingestion (NetFlow/IPFIX), gNMI writer, global monitor → ClickHouse/InfluxDB            |
| `api/`           | Go                                                  | API server                                                                                   |
| `sdk/`           | Go, Python, TypeScript                              | Read-only account deserialization for serviceability, telemetry, revenue distribution        |
| `e2e/`           | Go                                                  | End-to-end tests using testcontainers-go with Arista cEOS devices                            |

**Onchain state lifecycle:** Created in `Activated`; admin/operator instructions drive subsequent transitions.

**Serialization:** Borsh for onchain accounts, Protobuf for gRPC (controller↔agent), JSON for APIs.

## Geolocation Architecture

- **telemetry-agent** runs on DZDs (Arista devices). It measures geoprobes via TWAMP and sends them location offsets. DZDs are the roots of trust with known coordinates.
- **geoprobe-agent** runs on geoprobe servers (Ubuntu bare metal or VPS), NOT on DZDs. It receives TWAMP probes from DZDs, caches their location offsets, and measures outbound targets. It currently requires no special privileges (all UDP, unprivileged ports).
- These are two separate binaries with opposite roles. Never conflate them: DZDs measure geoprobes; geoprobes measure targets.

## Build Commands

```bash
make build          # Build all (Rust + Go)
make lint           # Lint all
make fmt            # Format all
make test           # Test all
make ci             # build + lint + test
```

### Rust

```bash
make rust-build     # Build workspace + onchain programs (cargo build-sbf)
make rust-lint      # rustfmt check + clippy (-Dclippy::all -Dwarnings)
make rust-fmt       # Format with nightly rustfmt (imports_granularity=Crate)
make rust-test      # Workspace tests + program tests + account compat checks
```

Run a single Rust test:

```bash
cargo test -p <crate-name> <test_name>
```

Always run `make rust-fmt` before committing Rust changes.

Rust toolchain: 1.97.1 (via `rust-toolchain.toml`); the onchain programs pin their own in `smartcontract/programs/rust-toolchain.toml`. Solana SDK: 3.0.

### Go

```bash
make go-build       # Build all Go packages (tags: qa, e2e)
make go-lint        # golangci-lint
make go-fmt         # go fmt + rewrite interface{} → any
make go-test        # Tests (requires sudo for libpcap), container tests, fault tests
```

Run a single Go test:

```bash
go test -run TestFunctionName -v ./path/to/package/...
```

Note: `controlplane/s3-uploader/` is a separate Go module — build/lint/test targets handle it automatically, but manual commands need `cd controlplane/s3-uploader`.

Go version: 1.26.0.

### SDKs

**TypeScript** (uses `bun`, not npm):

```bash
cd sdk/<module>/typescript && bun install && bun tsc --noEmit && bun test
```

**Python** (uses `uv`):

```bash
cd sdk/<module>/python && uv run pytest
```

**All SDKs:** `make sdk-test`

**Fixture generation:** SDKs test against binary fixtures generated by Rust:

```bash
make generate-fixtures   # Regenerate .bin/.json fixtures from Rust
```

## Test Failures

- Main is expected to be green. If a test fails on your branch, your changes most likely broke it — investigate and fix it rather than assuming the failure is pre-existing.

## RFCs and Documentation

- When asked if a doc is up to date, evaluate it against its intended purpose and scope — not against whatever was most recently worked on. Implementation bug fixes and edge-case handling are not design decisions. Don't inflate docs with implementation details just because they're fresh in context.

## CLI Standard (RFC-20)

- New CLI verbs and module crates follow RFC-20 (`rfcs/rfc20-cli-standardization.md`). A contributor-facing summary lives at `docs/cli-standard.md`, with `smartcontract/cli/src/location/get.rs` as the reference verb.
- Shared CLI utilities (`CliContext`, validators, formatters, `RequirementCheck`, `init_logging`) live in `crates/doublezero-cli-core/`. Verbs MUST consume the shared validators and route diagnostic output through `tracing`. The `doublezero` binary owns global flags (`--env`, `--url`, `--ws`, `--solana-url`, `--keypair`, `--program-id`, `--geo-program-id`, `--sock-file`, `--log-verbose`, `--version`); modules MUST NOT redeclare them.
- The serviceability module crate is named `doublezero-serviceability-cli` (crate path `smartcontract/cli/`, import path `doublezero_serviceability_cli`).
- Migration is opportunistic. Existing verbs are grandfathered; new verbs conform from day one.

## Changelog

- Add a changelog entry as a new file `changelog.d/<branch>.md`, with `/` in the branch name replaced by `-`, not as an edit to `CHANGELOG.md`. Concurrent edits to `## Unreleased` conflicted, and the release bump folds the fragments in. `changelog.d/README.md` has the format. The per-crate changelogs under `offchain/` are still edited directly.

## Style & Terminology

- Use "onchain" (one word, no hyphen), never "on-chain"
- Write code comments in Simplified Technical English, with the same rules as the PR Summary of Changes (see "Simplified Technical English" under Pull Requests).

## Git Commits

- Do not add "Co-Authored-By" lines to commit messages
- Use the format `component: short description` (e.g., `lake/indexer: fix flaky staging test`, `telemetry: use CLICKHOUSE_PASS env var`)
- Keep the description lowercase (except proper nouns) and concise

## Pull Requests

- Use the `/pr-text` command (`.claude/commands/pr-text.md`) to generate PR descriptions, then use `gh pr create`
- Do not include "Generated with Claude Code" or similar footers
- PR title format: `component: short description` (same as commit messages)
- A PR body has a `## Summary of Changes` section and a `## Testing Verification` section, both as bullets
- Focus on "what" and "why", not implementation details
- Don't mention table-stakes items in testing verification (e.g., "compiles cleanly", "builds successfully", "no lint errors"). Only include meaningful verification like specific test scenarios, behavioral observations, or edge cases validated.
- Limit the size of each PR to about 500 lines of new code if possible (not including tests). If not possible, make the operator aware that the size of the PR exceeds doublezero's best practice, and recommend breaking the work apart into multiple PRs.
- If the change is related to an RFC in the rfcs/ directory, provide the reviewer with a link to the RFC.

### What the Summary of Changes says first

The first bullets say clearly what the PR added, who uses it and what changed. Write them in this order, and drop a bullet that does not apply:

1. The first bullet says what is new. It names the new instruction, account, flag, cranker or command, and it says what that thing is for.
2. The second bullet says who calls or uses it and when. The caller is the oracle, the admin, any user or a CLI command, and the time is a condition or a date.
3. The third bullet says what existing code now does differently. It names the instruction or behavior and says what it does now.

The later bullets cover the rest. Each bullet adds information that a reader cannot get from the commit log. The number of bullets is not limited. For example, a PR that adds two flags to a command has this Summary of Changes:

- This PR adds the `--solana-url` and `--dz-url` flags so operators can select both RPCs for `distribute-monthly-rewards`, which reads no config file.
- An operator runs the command by hand to finalize and pay one month, and the contributor rewards scheduler does not use these flags.
- The command no longer falls back to the RPCs in the settings, and it refuses to start without both flags.

### Simplified Technical English

Write the Summary of Changes and the Testing Verification in Simplified Technical English, as the ASD-STE100 standard defines it. The rules are at https://github.com/danyuchn/asd-ste100-skill. These rules apply:

- Write every bullet as one full sentence with a subject and a verb. Never write a label followed by a fragment.
- Use one word for one action, and use a word as one part of speech only.
- Write in the active voice, and name the actor. Use simple tenses.
- Give one instruction per sentence. Keep an instruction under 20 words and a description under 25 words.
- Stack at most three words into a noun phrase. Keep the articles.
- Do not use an internal type or field name as a noun, except the name of what the PR adds, such as an instruction, a flag or a command, because the reader needs it to find the change.
- Use a real value (a command, an amount, an id) when the change was exercised.
- Do not join two ideas with a semicolon. Split them into two sentences.

## Local Devnet / E2E Environment

The local devnet runs in Docker containers with the naming convention `dz-local-*`.

To build a small two-device lab with two connected hosts and prove it carries traffic, use `dev/lab.sh` (runbook: `dev/lab.md`).

### Container Types

- **Devices**: `dz-local-device-dz1`, `dz-local-device-dz2` - Arista cEOS containers
- **Clients**: `dz-local-client-{pubkey}` - Client containers running doublezerod
- **Manager**: `dz-local-manager` - Runs the doublezero CLI for admin operations
- **Controller**: `dz-local-controller` - Pushes configs to devices
- **IP verifier**: `dz-local-ip-verifier` - Signs RFC-27 IP ownership proofs for `connect` (see `e2e/docs/IP_VERIFIER_LOCAL_DEVNET.md`)

### Arista Device Interaction

```bash
# Basic CLI command
docker exec dz-local-device-dz1 Cli -c "show ip bgp summary"

# Privileged mode (needed for show running-config, configure, etc.)
docker exec dz-local-device-dz1 Cli -p 15 -c "show running-config section Tunnel500"

# Multi-line config via heredoc
docker exec dz-local-device-dz1 bash -c 'Cli -p 15 << EOF
configure
daemon doublezero-agent
shutdown
no shutdown
end
EOF
'
```

### Useful Device Commands

- `show ip bgp summary` / `show ip bgp summary vrf vrf1` - BGP neighbor status
- `show interfaces Tunnel500` - Tunnel interface status
- `show ip pim neighbor` - PIM neighbors
- `show ip mroute` - Multicast routes
- `show vrf` - VRF info and interface assignments

### Agent Logs on Devices

- Logs are in `/var/log/agents/` with symlinks in `/var/log/agents-latest/`
- doublezero-agent log: `/var/log/agents-latest/doublezero-agent`
- Launcher log shows daemon start/stop events: `/var/log/agents/Launcher-*`

### Common Device Issues

1. **Config commits failing with "internal error"**: Check `/var/tmp` disk space - core dumps can fill it up

   ```bash
   docker exec dz-local-device-dz1 df -h /var/tmp
   docker exec dz-local-device-dz1 bash -c 'rm -f /var/tmp/agents/core.*'
   ```

2. **Tunnel config in running-config but interface doesn't exist**: The Tunnel agent may not have created the kernel interface. Restart the container:

   ```bash
   docker restart dz-local-device-dz2
   ```

3. **doublezero-agent not applying configs**: Check if agent is running and logs for errors
   ```bash
   docker exec dz-local-device-dz1 ps aux | grep doublezero-agent
   docker exec dz-local-device-dz1 tail -30 /var/log/agents-latest/doublezero-agent
   ```

### Client Interaction

```bash
# Check client tunnel status
docker exec dz-local-client-{pubkey} doublezero status

# Check routes on client
docker exec dz-local-client-{pubkey} ip route show

# Check tunnel interface
docker exec dz-local-client-{pubkey} ip addr show doublezero1
```

### Manager Commands

```bash
# List users and their multicast group subscriptions
docker exec dz-local-manager doublezero user list

# List devices
docker exec dz-local-manager doublezero device list

# List multicast groups
docker exec dz-local-manager doublezero multicast group list
```

### cEOS Interface Mapping

cEOS maps Arista interface names to Linux kernel interfaces:

- `Ethernet1` → `eth1` (CYOA network - client tunnels)
- `Ethernet2` → `eth2` (inter-device WAN link)
- `Management0` → `eth0` (management network)
- `Tunnel500` → `tu500` (user GRE tunnels)

To find interface indices:

```bash
docker exec dz-local-device-dz1 cat /sys/class/net/tu500/ifindex
docker exec dz-local-device-dz1 cat /sys/class/net/eth2/ifindex
```

### Restarting Parts of the Devnet

You don't always need to `dev/dzctl destroy` and rebuild everything. If only specific containers need restarting:

- **Devices or clients**: Remove just those containers, rebuild, and re-add them:
  ```bash
  docker rm -f dz-local-device-dz1
  dev/dzctl build
  dev/dzctl add-device --code dz1 --exchange xams --location ams --cyoa-network-host-id 8 --additional-networks dz1:dz2
  ```
- **Clients**:
  ```bash
  docker rm -f dz-local-client-FposHWrkvPP3VErBAWCd4ELWGuh2mgx2Wx6cuNEA4X2S
  dev/dzctl build
  dev/dzctl add-client --cyoa-network-host-id 100 --keypair-path dev/.deploy/dz-local/client-FposHWrkvPP3VErBAWCd4ELWGuh2mgx2Wx6cuNEA4X2S/keypair.json
  ```
- **Core services** (manager, controller, etc.): These are lighter and can be restarted with `docker restart dz-local-controller`.

Only use `dev/dzctl destroy -y` when you need a completely clean slate (e.g., ledger state is corrupted or you want to reset onchain state).

### Running E2E Tests

**Important:** E2E tests are resource-intensive (each test spins up multiple Docker containers including cEOS devices). Prefer specific tests to the full suite. A full run holds one devnet for each running test, and `PARALLEL` (default 10) caps the running tests to fit 64 GB for Docker on Linux. On a Mac, cEOS runs under emulation at about twice the memory, so use `make e2e-test PARALLEL=3 TIMEOUT=2h` with 32 GB for Docker.

```bash
# Run a specific test (preferred)
make e2e-test RUN=TestE2E_Multicast_Publisher

# Run with debug logging
make e2e-test-debug RUN=TestE2E_Multicast_Publisher

# Skip docker image rebuild
make e2e-test-nobuild RUN=TestE2E_Multicast_Publisher

# Keep containers after test completion/failure for debugging
make e2e-test-keep RUN=TestE2E_Multicast_Publisher

# Run all tests (needs 64 GB for Docker on Linux)
make e2e-test

# Clean up leftover containers
make e2e-test-cleanup
```
