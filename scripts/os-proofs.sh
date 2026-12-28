#!/usr/bin/env bash
# R143 O4: the sdb-os proofs: the reference kernel passes every ticket, and
# every planted bug is caught.
#
# They may run beside a cell (DECISIONS #54) within these limits: at most 2
# cores, a few minutes at a time, and the grading lock of every running cell
# held while the containers run. The build comes first, without the lock.
#
# Usage: scripts/os-proofs.sh [test name part]
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
docker image inspect subdollar-sandbox-os >/dev/null 2>&1 || {
    echo "[os-proofs] FATAL: no subdollar-sandbox-os image (see Dockerfile.os)" >&2
    exit 1
}
common="$(git rev-parse --path-format=absolute --git-common-dir)"
exec 8>"$common/sdb-gates/cargo-test.lock"
flock 8
nice -n 19 cargo test --lib --no-run 2>&1 | tail -n 1

# The main checkout's runs/, and wherever a running cell keeps its own.
locks=("$(dirname "$common")/runs/.grading.lock")
while read -r pid; do
    dir="$(tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null | sed -n 's/^SDB_RUNS_DIR=//p')"
    [[ -n "$dir" ]] && locks+=("$dir/.grading.lock")
done < <(pgrep -f 'subdollarbench campaign run' || true)
# A cell holds one lock at a time, so taking them in order cannot deadlock.
held=0
while read -r lock; do
    [[ -d "$(dirname "$lock")" ]] || continue
    exec {fd}>>"$lock"
    flock "$fd"
    held=$((held + 1))
done < <(printf '%s\n' "${locks[@]}" | sort -u)
# The time limit stops cargo, not Docker: remove what the proofs left, by the
# names only they use.
runs="$(mktemp -d)"
cleanup() {
    docker ps -aq --filter 'name=^sdb-os-(build|linux|boot)-proof-' | xargs -r docker rm -f >/dev/null
    rm -rf "$runs"
}
trap cleanup EXIT
started=$SECONDS
echo "[os-proofs] holding $held grading lock(s)"
rc=0
SDB_RUNS_DIR="$runs" timeout 300 nice -n 19 cargo test --lib \
    "os::tests::${1:-r143_o4_proof}" -- --ignored --test-threads 1 --nocapture || rc=$?
echo "[os-proofs] held the lock for $((SECONDS - started)) s; rc $rc"
exit "$rc"
