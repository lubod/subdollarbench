#!/usr/bin/env bash
# R143 O4: the sdb-os proofs: the reference kernel passes every ticket, and
# every planted bug is caught.
#
# They may run beside a cell (DECISIONS #54) within these limits: at most 2
# cores, a few minutes at a time, and the grading lock of every running cell
# held while the containers run. The build comes first, without the lock.
#
# Usage: scripts/os-proofs.sh [part of the proofs' names]
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
docker image inspect subdollar-sandbox-os >/dev/null 2>&1 || {
    echo "[os-proofs] FATAL: no subdollar-sandbox-os image (see Dockerfile.os)" >&2
    exit 1
}
. scripts/own-target.sh
own_target || exit 1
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
# The time limit stops cargo, not Docker: remove what the proofs left, by the
# names only they use.
runs="$(mktemp -d)"
cleanup() {
    docker ps -aq --filter 'name=^sdb-os-(build|linux|boot)-proof-' | xargs -r docker rm -f >/dev/null
    rm -rf "$runs"
}
trap cleanup EXIT
mapfile -t proofs < <(cargo test --lib os::tests::r1 -- --ignored --list 2>/dev/null \
    | sed -n 's/: test$//p' | grep -F -- "${1:-_proof_}")
[[ ${#proofs[@]} -gt 0 ]] || { echo "[os-proofs] FATAL: no proof matches ${1:-_proof_}" >&2; exit 1; }
bad=0
for proof in "${proofs[@]}"; do
    # Each proof takes the locks anew, so a cell waits for one at most. A cell
    # holds one lock at a time, so taking them in order cannot deadlock.
    rc=0
    (
        while read -r lock; do
            [[ -d "$(dirname "$lock")" ]] || continue
            exec {fd}>>"$lock"
            flock "$fd"
        done < <(printf '%s\n' "${locks[@]}" | sort -u)
        started=$SECONDS
        rc=0
        SDB_RUNS_DIR="$runs" timeout 300 nice -n 19 cargo test --lib "$proof" -- \
            --exact --ignored --nocapture || rc=$?
        echo "[os-proofs] $proof: rc $rc, held the lock for $((SECONDS - started)) s"
        exit "$rc"
    ) || rc=$?
    [[ $rc -eq 0 ]] || bad=1
done
echo "[os-proofs] RESULT: $([[ $bad -eq 0 ]] && echo PASS || echo FAIL)"
exit "$bad"
