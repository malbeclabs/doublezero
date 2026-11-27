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

cmd_up() {
    lab_require_prereqs
    echo "not implemented" >&2
    exit 1
}

cmd_test() {
    echo "not implemented" >&2
    exit 1
}

cmd_down() {
    echo "not implemented" >&2
    exit 1
}

case "${1:-}" in
    up) cmd_up ;;
    test) cmd_test ;;
    down) cmd_down ;;
    *) usage ;;
esac
