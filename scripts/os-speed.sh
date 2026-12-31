#!/usr/bin/env bash
# R165 V2: how many instructions finished sdb-os kernels need for a few things, for $0.
#
#   scripts/os-speed.sh [--runs DIR] NAME=FOLDER...
#
# NAME is a career's last cell, FOLDER the workspace with its kernel. Writes
# <runs>/os-speed/NAME.json, which scripts/os-points.py shows under the career's points. The
# figures do not count. Runs through scripts/os-proofs.sh: no graded check runs meanwhile.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
runs="$PWD/runs"
if [[ "${1:-}" == --runs ]]; then runs="$(realpath "$2")"; shift 2; fi
[[ $# -gt 0 ]] || { sed -n '2,9p' "$0" | cut -c3- >&2; exit 2; }
all=()
for one in "$@"; do
    name="${one%%=*}" folder="$(realpath "${one#*=}")"
    [[ "$one" == *=* && "$name" =~ ^[A-Za-z0-9._-]+$ && -d "$folder/src" && "$folder" != *[[:space:]]* ]] \
        || { echo "not NAME=FOLDER with a kernel: $one" >&2; exit 2; }
    all+=("$name=$folder")
done
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
proof=r165_v2_proof_the_figures_of_kernels
mkdir -p "$runs/os-speed"
# A proof has five minutes; a kernel that hangs in every figure needs two.
for one in "${all[@]}"; do
    SDB_OS_KERNELS="$one" scripts/os-proofs.sh --results "$out" "$proof" >"$out/said" 2>&1 \
        || { tail -n 20 "$out/said" "$out/$proof.log" >&2; exit 1; }
    line="$(grep -a "^SPEED ${one%%=*} " "$out/$proof.log")"
    printf '%s\n' "${line#SPEED * }" >"$runs/os-speed/${one%%=*}.json"
    echo "$runs/os-speed/${one%%=*}.json"
done
