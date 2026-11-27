# DoubleZero Development

DoubleZero is built primarily in **Rust** and **Go**.

## Quickstart

These commands cover the full local development workflow — testing, linting, formatting, and CI validation for both languages.

```bash
# Run Rust and Go tests
make test

# Run Rust and Go linters
make lint

# Format Rust and Go code
make fmt

# Run all CI targets
make ci
```

## The imported trees

`offchain/` and `solana/` came from `doublezero-offchain` and `doublezero-solana`.
The offchain Rust crates are ordinary members of the root workspace, so the
Quickstart targets above cover them. One part is not covered:

```bash
# The Solana L1 programs keep their own workspace, lockfile and 1.91 toolchain,
# so nothing at the root builds them. Their program bytes have to stay
# reproducible against solana/programs/sha256sums_*.txt, which is why they are
# held out.
cd solana && make lint && make test-lib && make test-sbf
```

It has its own CI workflow (`solana`), path-scoped to its tree.

## Local end-to-end testing

The local devnet and end-to-end test environments both run entirely in Docker containers.

### Getting the Arista cEOS image

The local environment requires the Arista cEOS image to run simulated DZDs (DoubleZero Devices).

### External contributors

1. Register and log in at [arista.com](https://www.arista.com/).
2. Download `cEOS64-lab-4.33.1F.tar` from the [Software Download](https://www.arista.com/en/support/software-download) page.
3. Import and tag it:

    ```bash
    docker import cEOS64-lab-4.33.1F.tar ceos64:4.33.1F
    export ARISTA_CEOS_IMAGE=ceos64:4.33.1F
    ```


### Core contributors (Malbec Labs)

Authenticate with the GitHub container registry:

```bash
echo $GH_TOKEN | docker login ghcr.io -u <github-username> --password-stdin
```

The required image (`ghcr.io/malbeclabs/ceos:4.33.1F`) will be pulled automatically when running the devnet or end-to-end tests.

### Running end-to-end tests

End-to-end tests exercise the full DoubleZero stack — smartcontracts, controller, client, and device agents — all running in isolated Docker containers.

```bash
# Run a specific test
make e2e-test RUN=TestE2E_MultiClient

# Run with debug logging
make e2e-test-debug RUN=TestE2E_MultiClient

# Skip docker image rebuild (faster iteration)
make e2e-test-nobuild RUN=TestE2E_MultiClient

# Keep containers after test for debugging
make e2e-test-keep RUN=TestE2E_MultiClient

# Both: skip rebuild + keep containers
make e2e-test-keep-nobuild RUN=TestE2E_MultiClient

# Clean up leftover containers from previous runs
make e2e-test-cleanup

# Run all tests (needs 64 GB for Docker on Linux)
make e2e-test

# Run all tests on a Mac with 32 GB for Docker
make e2e-test PARALLEL=3 TIMEOUT=2h
```

> ⚠️ Note:
>
> E2E tests are resource-intensive. It’s recommended to run them individually.
> A full run starts at most `PARALLEL` tests at once (default 10), and each running test holds one devnet. The default fits 64 GB of memory available to Docker on Linux. On a Mac, cEOS runs under emulation and each device needs about 3.2 GB instead of 1.4 GB, so `PARALLEL=3` is the most that fits 32 GB.
>

### Running the local devnet

`dev/lab.sh up && dev/lab.sh test` builds the two-device example below with one command and checks it end to end. See [`dev/lab.md`](dev/lab.md).

This starts a full DoubleZero devnet in Docker, including the controller and DZ ledger with deployed Serviceability and Telemetry programs.

The example below walks through creating a small two-device network with two clients and establishing connectivity between them:

```bash
# Start the local devnet environment
dev/dzctl start -v

# Create a couple devices with a network linking them
dev/dzctl add-device --code dz1 --exchange xams --location ams --cyoa-network-host-id 8 --additional-networks dz1:dz2
dev/dzctl add-device --code dz2 --exchange xlax --location lax --cyoa-network-host-id 16 --additional-networks dz1:dz2

# Register a link onchain
docker exec -it dz-local-manager doublezero link create wan \
  --code dz1:dz2 \
  --contributor co01 \
  --side-a dz1 --side-a-interface Ethernet2 \
  --side-z dz2 --side-z-interface Ethernet2 \
  --bandwidth 10Gbps --mtu 2048 --delay-ms 40 --jitter-ms 3

# Add a couple clients
dev/dzctl add-client --cyoa-network-host-id 100
dev/dzctl add-client --cyoa-network-host-id 110

# Create access passes for the clients
docker exec -it dz-local-manager doublezero access-pass set \
  --accesspass-type prepaid \
  --client-ip 9.169.90.100 \
  --user-payer FposHWrkvPP3VErBAWCd4ELWGuh2mgx2Wx6cuNEA4X2S

docker exec -it dz-local-manager doublezero access-pass set \
  --accesspass-type prepaid \
  --client-ip 9.169.90.110 \
  --user-payer 6gRC1rfTDJP2KzKnBjbcG3LijaVs56fSAsCLyZBU6qa5

# Connect to DoubleZero from the clients
# NOTE: These are example pubkeys in the container names, yours will be different
docker exec -it dz-local-client-FposHWrkvPP3VErBAWCd4ELWGuh2mgx2Wx6cuNEA4X2S \
  doublezero connect ibrl --device dz1

docker exec -it dz-local-client-6gRC1rfTDJP2KzKnBjbcG3LijaVs56fSAsCLyZBU6qa5 \
  doublezero connect ibrl --device dz2

# List running containers
docker ps

# View logs for any component (e.g. the controller)
docker logs -f dz-local-controller

# Open an interactive shell
docker exec -it dz-local-manager bash

# Tear down containers, networks, and volumes
dev/dzctl destroy
```

## Snapshot builds and deploys

Build a snapshot `.deb` package for a given environment and component:

```bash
./scripts/build-snapshot.sh devnet controller
./scripts/build-snapshot.sh testnet client --quiet
```

Artifacts are written to `dist/`. Requires `GORELEASER_KEY` to be set.

Deploy a snapshot to remote nodes (builds, copies, and optionally installs):

```bash
# Build and scp the deb to nodes
./scripts/deploy-snapshot.sh devnet controller ubuntu 10.0.1.1 10.0.1.2

# Build, scp, and install via dpkg
./scripts/deploy-snapshot.sh devnet controller ubuntu 10.0.1.1 10.0.1.2 --install

# Build, install, and tail service logs in a synchronized tmux session
./scripts/deploy-snapshot.sh devnet controller ubuntu 10.0.1.1 10.0.1.2 --tail doublezero-controller

# Skip the build step and use existing artifacts in dist/
./scripts/deploy-snapshot.sh devnet controller ubuntu 10.0.1.1 10.0.1.2 --tail doublezero-controller --skip-build
```

Run `./scripts/build-snapshot.sh --help` or `./scripts/deploy-snapshot.sh --help` for all options.
