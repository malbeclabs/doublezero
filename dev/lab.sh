#!/usr/bin/env bash
# Build a small DoubleZero lab on the local devnet, prove it carries traffic,
# and tear it down. Two devices joined by one link, two hosts, each host
# tunneled to its own device. See dev/lab.md.
#
#   dev/lab.sh up     build the lab and connect both hosts
#   dev/lab.sh test   check routes, ping and iperf across the tunnel
#   dev/lab.sh down   disconnect and destroy the devnet
#
# Exit codes: 0 pass, 1 a step or check failed, 2 a prerequisite is missing.
set -euo pipefail

script_dir="$( cd -- "$( dirname -- "${BASH_SOURCE[0]}" )" &> /dev/null && pwd )"
dzctl="${script_dir}/dzctl"

mem_floor_gib=${LAB_MEM_FLOOR_GIB:-8}
current_step=""

usage() {
    echo "usage: dev/lab.sh {up|test|down}" >&2
    exit 2
}

ceos_help() {
    cat >&2 <<'EOF'
cEOS is the one thing this script cannot fetch. Arista's license requires
each user to download it:
  1. Register and log in at https://www.arista.com/
  2. Download cEOS64-lab-4.33.1F.tar (or .tar.xz) from Software Download:
     EOS > Active Releases > 4.33 > EOS-4.33.1F > cEOS-lab
  3. docker import cEOS64-lab-4.33.1F.tar ceos64:4.33.1F
     export ARISTA_CEOS_IMAGE=ceos64:4.33.1F
EOF
}

prereq_fail() {
    echo "missing prerequisite: $1" >&2
    exit 2
}

lab_require_prereqs() {
    [[ "$(uname -m)" == "x86_64" ]] \
        || prereq_fail "an x86_64 Linux machine (this is $(uname -m)); the devnet images and cEOS are amd64 only"
    docker info > /dev/null 2>&1 \
        || prereq_fail "cannot talk to Docker; start it, or add your user to the docker group (sudo usermod -aG docker \$USER, then log in again)"
    command -v go > /dev/null || prereq_fail "go (any version 1.21 or newer; it fetches the toolchain the repo needs)"
    command -v jq > /dev/null || prereq_fail "jq"
    if [[ -z "${ARISTA_CEOS_IMAGE:-}" ]]; then
        echo "missing prerequisite: ARISTA_CEOS_IMAGE is not set" >&2
        ceos_help
        exit 2
    fi
    if ! docker image inspect "${ARISTA_CEOS_IMAGE}" > /dev/null 2>&1; then
        echo "missing prerequisite: image ${ARISTA_CEOS_IMAGE} not found in docker images" >&2
        ceos_help
        exit 2
    fi
    local avail_kib avail_gib
    avail_kib=$(awk '/^MemAvailable:/ {print $2}' /proc/meminfo)
    avail_gib=$(( avail_kib / 1024 / 1024 ))
    (( avail_gib >= mem_floor_gib )) \
        || prereq_fail "memory: ${avail_gib} GiB available, need ${mem_floor_gib} GiB (two cEOS devices and the ledger use about 5 GiB)"
}

lab_step() {
    current_step=$1
    echo "==> $1"
}

lab_fail() {
    echo "FAIL: ${current_step}: $1" >&2
    if [[ -n "${2:-}" ]]; then
        echo "see: docker logs $2" >&2
    fi
    exit 1
}

# run <container-for-logs|-> <cmd...>: echo the command, run it, fail the step if it fails.
run() {
    local logs=$1; shift
    local shown="$*"
    echo "\$ ${shown//${script_dir}/dev}"
    "$@" || lab_fail "command failed: $*" "${logs#-}"
}

# lab_wait <timeout_s> <container-for-logs> <cmd...>: rerun cmd every 2 s until it succeeds.
lab_wait() {
    local timeout=$1 logs=$2; shift 2
    local deadline=$(( SECONDS + timeout ))
    until "$@" > /dev/null 2>&1; do
        (( SECONDS < deadline )) || lab_fail "not ready after ${timeout}s" "${logs}"
        sleep 2
    done
}

manager() { docker exec dz-local-manager doublezero "$@"; }

# The CYOA network stands in for the public internet. dzctl picks its subnet,
# so client addresses are read from Docker, never hardcoded.
cyoa_base() {
    docker network inspect dz-local-cyoa --format '{{(index .IPAM.Config 0).Subnet}}' | cut -d/ -f1
}

# lab_client_ip <host_id>: the CYOA address dzctl gives the client with that host id.
lab_client_ip() {
    local base
    base=$(cyoa_base)
    echo "${base%.*}.$(( ${base##*.} + $1 ))"
}

# lab_client_container <host_id>: the name of the client container on that address.
lab_client_container() {
    local ip c
    ip=$(lab_client_ip "$1")
    for c in $(docker ps --filter name=dz-local-client- --format '{{.Names}}'); do
        if [[ "$(docker inspect "$c" --format '{{(index .NetworkSettings.Networks "dz-local-cyoa").IPAddress}}')" == "${ip}" ]]; then
            echo "$c"
            return 0
        fi
    done
    return 1
}

device_ready() { manager device list | grep -E "\| $1 " | grep -q activated; }
link_ready() { manager link list | grep -E '\| dz1:dz2 ' | grep -q activated; }
bgp_up() { docker exec "$1" doublezero status | grep -q 'BGP Session Up'; }

lab_guard_existing() {
    local existing
    existing=$(docker ps -a --filter name=dz-local- --format '{{.Names}}')
    if [[ -n "${existing}" ]]; then
        echo "A devnet already exists. Run dev/lab.sh down first. Found:" >&2
        while read -r c; do echo "  $c"; done <<< "${existing}" >&2
        exit 1
    fi
}

cmd_up() {
    lab_require_prereqs
    lab_guard_existing

    lab_step "Start the devnet: ledger, controller, manager, ip-verifier (a first run builds every image, about 25 minutes)"
    run - "${dzctl}" start

    lab_step "Add device dz1 (Amsterdam)"
    run - "${dzctl}" add-device --code dz1 --exchange xams --location ams --cyoa-network-host-id 8 --additional-networks dz1:dz2
    lab_wait 240 dz-local-device-dz1 device_ready dz1

    lab_step "Add device dz2 (Los Angeles)"
    run - "${dzctl}" add-device --code dz2 --exchange xlax --location lax --cyoa-network-host-id 16 --additional-networks dz1:dz2
    lab_wait 240 dz-local-device-dz2 device_ready dz2

    lab_step "Register the dz1:dz2 link onchain (the delay is configured, not measured)"
    run dz-local-manager docker exec dz-local-manager doublezero link create wan \
        --code dz1:dz2 --contributor co01 \
        --side-a dz1 --side-a-interface Ethernet2 \
        --side-z dz2 --side-z-interface Ethernet2 \
        --bandwidth 10Gbps --mtu 9000 --delay-ms 40 --jitter-ms 3
    lab_wait 120 dz-local-controller link_ready

    lab_step "Create tenant lab"
    run dz-local-manager docker exec dz-local-manager doublezero tenant create --code lab

    lab_step "Add two hosts"
    run - "${dzctl}" add-client --cyoa-network-host-id 100
    run - "${dzctl}" add-client --cyoa-network-host-id 110

    local a b a_ip b_ip
    a=$(lab_client_container 100) || lab_fail "no client container on $(lab_client_ip 100)"
    b=$(lab_client_container 110) || lab_fail "no client container on $(lab_client_ip 110)"
    a_ip=$(lab_client_ip 100)
    b_ip=$(lab_client_ip 110)

    lab_step "Give each host an access pass in tenant lab"
    run dz-local-manager docker exec dz-local-manager doublezero access-pass set \
        --accesspass-type prepaid --tenant lab --client-ip "${a_ip}" --user-payer "${a#dz-local-client-}"
    run dz-local-manager docker exec dz-local-manager doublezero access-pass set \
        --accesspass-type prepaid --tenant lab --client-ip "${b_ip}" --user-payer "${b#dz-local-client-}"

    lab_step "Connect host A to dz1 and host B to dz2"
    run "$a" docker exec "$a" doublezero connect ibrl lab --device dz1
    run "$b" docker exec "$b" doublezero connect ibrl lab --device dz2
    lab_wait 120 "$a" bgp_up "$a"
    lab_wait 120 "$b" bgp_up "$b"

    echo
    echo "lab is up"
    echo "  host A ${a_ip}  ${a}  -> dz1"
    echo "  host B ${b_ip}  ${b}  -> dz2"
    echo "next: dev/lab.sh test"
}

failures=0

# check <name> <cmd...>: print PASS or FAIL for one check and keep going.
check() {
    local name=$1; shift
    if "$@"; then
        echo "PASS ${name}"
    else
        echo "FAIL ${name}"
        failures=$(( failures + 1 ))
    fi
}

# route_via_tunnel <container> <peer_ip>: the host routes the peer over doublezero0,
# on a /32 that BGP put there.
route_via_tunnel() {
    docker exec "$1" ip route show "$2/32" | grep -q 'dev doublezero0 proto bgp' \
        && docker exec "$1" ip route get "$2" | grep -q 'dev doublezero0'
}

tx_bytes() { docker exec "$1" cat /sys/class/net/doublezero0/statistics/tx_bytes; }

listening() { docker exec "$1" ss -ln | grep -q ":$2 "; }

# irtt sends a UDP probe every 10 ms for 3 s and reports each one: round
# trip, loss and duplicates. It is the reachability check. ping isn't used:
# cEOS emits stray copies of some packets, and ping counts the kernel's
# errors about them as failures.
irtt_across() {
    local json sent recv
    json=$(docker exec "$1" irtt client -i 10ms -d 3s -Q -o - "$2") || return 1
    sent=$(jq '.stats.packets_sent' <<< "${json}")
    recv=$(jq '.stats.packets_received' <<< "${json}")
    jq -r '.stats | "     \(.packets_received)/\(.packets_sent) probes came back, \(.duplicates) duplicates, round trip mean \(.rtt.mean / 1e6 * 100 | round / 100) ms, max \(.rtt.max / 1e6 * 100 | round / 100) ms"' <<< "${json}"
    (( sent > 0 && recv == sent ))
}

# iperf3 sends a TCP stream for 5 s. cEOS duplicates some packets between
# the devices, which now and then breaks a connection before it starts:
# the copy of a handshake ACK makes host B's kernel reset the connection,
# or host A's kernel raises "No route to host" for a stray copy. Real
# devices don't do this, so retry: a failed attempt says nothing about the
# DoubleZero path.
iperf3_across() {
    local json attempt
    for attempt in 1 2 3; do
        if json=$(docker exec "$1" iperf3 -c "$2" -t 5 -J 2>&1); then
            jq -r '.end.sum_received | "     \(.bytes / 1e6 * 10 | round / 10) MB received in \(.seconds * 10 | round / 10) s, \(.bits_per_second / 1e6 * 10 | round / 10) Mbit/s"' <<< "${json}"
            (( $(jq '.end.sum_received.bytes' <<< "${json}" | cut -d. -f1) > 1000000 ))
            return
        fi
        echo "     attempt ${attempt}: $(jq -r '.error // "iperf3 failed"' <<< "${json}" 2> /dev/null || echo 'iperf3 failed'), retrying"
    done
    return 1
}

images_local() {
    local bad
    bad=$(docker ps --filter name=dz-local- --format '{{.Names}} {{.Image}}' | grep -v ' dz-local/' || true)
    [[ -z "${bad}" ]] || { while read -r line; do echo "     ${line}"; done <<< "${bad}"; return 1; }
}

cmd_test() {
    local a b a_ip b_ip
    if ! docker inspect dz-local-manager > /dev/null 2>&1 \
        || ! a=$(lab_client_container 100) || ! b=$(lab_client_container 110); then
        echo "lab is not up, run dev/lab.sh up" >&2
        exit 1
    fi
    a_ip=$(lab_client_ip 100)
    b_ip=$(lab_client_ip 110)
    echo "host A ${a_ip}, host B ${b_ip}"

    check "host A connected" bgp_up "$a"
    check "host B connected" bgp_up "$b"
    check "host A has a /32 for host B via doublezero0" route_via_tunnel "$a" "${b_ip}"
    check "host B has a /32 for host A via doublezero0" route_via_tunnel "$b" "${a_ip}"

    # Test servers on host B, bound to its DoubleZero address. Stop any left
    # over from an earlier run first.
    docker exec "$b" pkill -x irtt > /dev/null 2>&1 || true
    docker exec "$b" pkill -x iperf3 > /dev/null 2>&1 || true
    docker exec -d "$b" irtt server -b "${b_ip}:2112"
    docker exec "$b" iperf3 -s -B "${b_ip}" -D
    lab_step "Wait for the irtt and iperf3 servers on host B"
    lab_wait 20 "$b" listening "$b" 2112
    lab_wait 20 "$b" listening "$b" 5201

    check "irtt A -> B: every UDP probe came back" irtt_across "$a" "${b_ip}"

    # The traffic counter on host A's tunnel proves the stream went through it:
    # the /32 makes the DoubleZero path win over the CYOA (internet) path.
    local before after
    before=$(tx_bytes "$a")
    check "iperf3 A -> B over DoubleZero (the rate says nothing about performance: cEOS forwards in software)" \
        iperf3_across "$a" "${b_ip}"
    after=$(tx_bytes "$a")
    echo "     doublezero0 on host A sent $(( (after - before) / 1000 )) KB during the run"
    check "iperf3 traffic left host A through doublezero0" test $(( after - before )) -gt 1000000

    docker exec "$b" pkill -x irtt > /dev/null 2>&1 || true
    docker exec "$b" pkill -x iperf3 > /dev/null 2>&1 || true

    check "every lab container runs a locally built image" images_local

    echo
    if (( failures > 0 )); then
        echo "${failures} check(s) failed"
        exit 1
    fi
    echo "all checks passed"
}

cmd_down() {
    local existing c
    existing=$(docker ps -a --filter name=dz-local- --format '{{.Names}}')
    if [[ -z "${existing}" ]]; then
        echo "nothing to tear down"
        return 0
    fi
    lab_step "Disconnect the hosts"
    for c in $(docker ps --filter name=dz-local-client- --format '{{.Names}}'); do
        echo "\$ docker exec $c doublezero disconnect"
        docker exec "$c" doublezero disconnect || echo "(disconnect failed, destroying anyway)"
    done
    lab_step "Destroy the devnet"
    run - "${dzctl}" destroy -y
    [[ -z "$(docker ps -a --filter name=dz-local- --format '{{.Names}}')" ]] \
        || lab_fail "dz-local-* containers remain after destroy"
    echo "lab is down"
}

# Run only when executed, so tests can source the functions.
if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
    case "${1:-}" in
        up) cmd_up ;;
        test) cmd_test ;;
        down) cmd_down ;;
        *) usage ;;
    esac
fi
