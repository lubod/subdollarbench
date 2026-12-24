#!/usr/bin/env bash
# R143 O4: the sdb-os proofs: the reference kernel passes every ticket, and
# every planted bug is caught. They start containers, so they wait for a gap
# (AGENTS.md, "While a cell runs"). About two minutes.
#
# Usage: scripts/os-proofs.sh [test name part]
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
if docker ps --format '{{.Names}}' | grep -q 'subdollar-\(ref-sql\|candidate\)-campaign_'; then
    echo "[os-proofs] FATAL: a cell is running; wait for a gap" >&2
    exit 1
fi
docker image inspect subdollar-sandbox-os >/dev/null 2>&1 || {
    echo "[os-proofs] FATAL: no subdollar-sandbox-os image (see Dockerfile.os)" >&2
    exit 1
}
lock="$(git rev-parse --git-common-dir)/sdb-gates/cargo-test.lock"
flock "$lock" nice -n 10 cargo test --lib "os::tests::${1:-r143_o4_proof}" -- \
    --ignored --test-threads 1 --nocapture
