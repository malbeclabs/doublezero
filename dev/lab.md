# Local lab

`dev/lab.sh` builds a small DoubleZero network on the local devnet, proves that it carries traffic, and tears it down. This page is for humans and coding agents. An agent asked to "bring up the lab", "start the local lab" or "test the devnet end to end" follows it from top to bottom.

## What the lab is

- **Ledger**: the local DoubleZero Ledger, with the Serviceability and Telemetry programs deployed. It holds the devices, the link, the tenant and the users.
- **Controller**: reads the ledger and pushes configuration to the devices.
- **Two devices**: `dz1` (exchange `xams`, Amsterdam) and `dz2` (exchange `xlax`, Los Angeles). Each is an Arista cEOS container that runs the DoubleZero device agent.
- **One link**: `dz1:dz2`, a WAN link between the devices. Its 40 ms delay is a configured value, not a measured one.
- **One tenant**: `lab`. On the devices, a tenant is a VRF named after the tenant's `vrf_id`, so `lab` (`vrf_id` 1) is `vrf1`.
- **Two hosts**: host A on CYOA host ID 100, connected to `dz1`, and host B on host ID 110, connected to `dz2`. Each host runs `doublezerod` and has a GRE tunnel, `doublezero0`, to its device.
- **The CYOA network**: a Docker network that the hosts and devices share. It stands in for the public internet.

The devices are emulated, but the ledger programs, controller, agents and client are the same software that runs on mainnet.

## Prerequisites

- Linux on x86_64. The devnet images and cEOS are amd64 only.
- Docker, usable without `sudo`.
- Go 1.21 or newer. Go downloads the toolchain version that the repository needs.
- `jq`.
- About 8 GiB of free memory. The lab uses about 5 GiB.
- **Arista cEOS 4.33.1F.** This is the one step that a script or agent cannot do: Arista's license requires each person to download the image themselves.

```bash
# After you download cEOS64-lab-4.33.1F.tar (or .tar.xz) from arista.com:
docker import cEOS64-lab-4.33.1F.tar ceos64:4.33.1F
export ARISTA_CEOS_IMAGE=ceos64:4.33.1F   # set it again in every new shell
```

If `ARISTA_CEOS_IMAGE` is not set, or the image is missing, `dev/lab.sh up` exits with code 2 and prints the download steps. **Agents:** first check `docker images` for an imported cEOS (for example `ceos64:4.33.1F`), and if it is there, set `ARISTA_CEOS_IMAGE` to it. Never try to download cEOS. If no image is there, stop and tell the human: "The lab needs Arista cEOS 4.33.1F, which I can't download for you. Register at arista.com, download cEOS64-lab-4.33.1F.tar from Software Download (EOS > Active Releases > 4.33 > EOS-4.33.1F > cEOS-lab), run `docker import cEOS64-lab-4.33.1F.tar ceos64:4.33.1F`, and set `ARISTA_CEOS_IMAGE=ceos64:4.33.1F`."

## Run it

`up` refuses to run when a devnet already exists, so check first: `docker ps -a --filter name=dz-local-` should list nothing. If it lists containers, run `dev/lab.sh down`.

```bash
dev/lab.sh up     # build the lab and connect both hosts
dev/lab.sh test   # prove that traffic crosses DoubleZero
dev/lab.sh down   # disconnect and destroy the devnet
```

| Command | Time |
|---|---|
| `up`, first run | about 25 minutes, most of it building the images |
| `up`, later runs | about 7 minutes |
| `test` | about 30 seconds |
| `down` | about 1 minute |

`up` prints each command before it runs it, so its output also shows how to build the lab by hand.

Exit codes: `0` pass, `1` a step or check failed, `2` a prerequisite is missing.

## What `test` checks

1. Both hosts are connected. `doublezero status` shows `BGP Session Up`.
2. Each host has a `/32` for the other host, learned over BGP, through `doublezero0`. That route is more specific than the CYOA network's route, so traffic between the hosts takes DoubleZero and not the internet path.
3. irtt sends a UDP probe every 10 ms for 3 s from host A to host B, and every probe must come back.
4. iperf3 sends a TCP stream from host A to host B for 5 s.
5. During the iperf3 run, the byte counter on host A's `doublezero0` goes up by more than 1 MB. This proves that the stream went through the tunnel.
6. Every lab container runs an image that was built locally. Apart from cEOS, the lab must not depend on an image that isn't public.

**The iperf3 rate says nothing about DoubleZero performance.** cEOS forwards packets in software inside a container. The rate shows only that the path carries traffic.

## What is emulated

- **Duplicate packets.** cEOS sends some packets twice on the link between the devices: ping and TCP traffic, but not irtt's UDP probes. A ping between the hosts can come back up to four times (`DUP!`), with "Destination Host Unreachable" errors from the host's own kernel. Sometimes a duplicated handshake packet breaks an iperf3 connection before it starts. `test` retries iperf3 up to three times and prints each attempt. This happens on cEOS 4.33.1F and 4.35.7.2M, not because of DoubleZero. (The lab also runs on 4.35.7.2M, but 4.33.1F is the version CI uses.)
- **Link delay.** The 40 ms delay is metadata on the ledger. The real round trip between the hosts is about 2 ms.
- **Multicast.** cEOS runs the multicast control plane but drops multicast data. See `e2e/docs/CEOS_MULTICAST_LIMITATION.md`.
- **Topology.** One link, so there is no choice of path and no failover.

## When a step fails

`up` and `test` name the failed step, and give the container whose logs to read.

| Failed step | Read | Common cause |
|---|---|---|
| Start the devnet | output of `dev/dzctl start` | Docker out of disk space, or a network failure while building images |
| Add device dz1 / dz2 | `docker logs dz-local-device-dz1` (or `dz2`) | not enough memory: each cEOS uses about 1.5 GiB |
| Register the link | `docker logs dz-local-controller` | a device is not activated yet |
| Connect host A / host B | `docker logs <client container>` (the name is printed by `up`) | the access pass or tenant is missing, or the device is not ready for users |
| irtt or iperf3 check | `docker exec <host> doublezero status`, `ip route` | the BGP session went down, or the `/32` is missing |

To look around while the lab is up:

```bash
docker exec dz-local-manager doublezero device list
docker exec dz-local-manager doublezero link list
docker exec dz-local-manager doublezero user list
docker exec <host container> doublezero status
docker exec <host container> ip route
docker exec dz-local-device-dz1 Cli -c "show ip bgp summary vrf all"
```

## Notes

- `doublezero user list` shows `bgp_status` `unknown` on the devnet even when BGP is up. Check the session with `doublezero status` on the host instead.

- `dzctl` picks the CYOA subnet itself, so the host addresses can change between runs. `dev/lab.sh` reads them from Docker.
- `8.8.8.8` is `dz1`'s `Loopback0` address on the devnet, so the hosts learn an `8.8.8.8` route over the tunnel.
