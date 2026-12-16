#!/usr/bin/env bash
# R96 Z4: one free-model phase on the current code, before any paid model
# runs on a new rules version. The record is keyed by the full graded
# content key, so a code change needs a new canary.
#
# Usage: scripts/free-canary.sh [model]
#        scripts/free-canary.sh --self-test
#   SDB_CANARY_MODEL, SDB_CANARY_WORKER (default 7) and SDB_CANARY_DIR
#   (self-tests only) override the defaults.
#
# R120 F2: the default is nemotron-3.5-super-vl:free (the `.56` and
# a9bb0d110624 canaries; the old default, inkling-small:free, left
# OpenRouter), and a model OpenRouter does not list is refused before the
# cell, with no record written (scripts/effort-check.sh, strict).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEFAULT_MODEL="openrouter/nvidia/nemotron-3.5-super-vl:free"

self_test() {
    local dir rc out
    dir="$(mktemp -d)"
    # shellcheck disable=SC2064
    trap "rm -rf '$dir'" RETURN
    [[ "$DEFAULT_MODEL" == "openrouter/nvidia/nemotron-3.5-super-vl:free" ]] || {
        echo "[self-test] the default canary model is $DEFAULT_MODEL" >&2; return 1; }
    echo '{"data":[{"id":"nvidia/nemotron-3.5-super-vl:free"}]}' > "$dir/models.json"
    rc=0
    out="$(SDB_EFFORT_MODELS_JSON="$dir/models.json" SDB_CANARY_DIR="$dir/gates" \
        "$ROOT/scripts/free-canary.sh" openrouter/gone/model:free 2>&1)" || rc=$?
    [[ "$rc" -eq 1 ]] || { echo "[self-test] an unlisted model was not refused (rc=$rc): $out" >&2; return 1; }
    grep -q "not in OpenRouter's model list" <<<"$out" || {
        echo "[self-test] the refusal did not say why: $out" >&2; return 1; }
    if compgen -G "$dir/gates/canary-*.txt" >/dev/null; then
        echo "[self-test] a refused canary wrote a record" >&2; return 1
    fi
    grep -q "free-model phase" <<<"$out" && {
        echo "[self-test] the refused canary started a cell: $out" >&2; return 1; }
    echo "[self-test] the default is nemotron; an unlisted model is refused before the cell, no record"
    local hrc hout
    hrc=0
    hout="$("$ROOT/scripts/free-canary.sh" --harness omp 2>&1)" || hrc=$?
    [[ "$hrc" -eq 2 ]] || {
        echo "[self-test] --harness omp exited $hrc, want 2: $hout" >&2; return 1; }
    grep -q 'omp was retired (round 124)' <<<"$hout" || {
        echo "[self-test] the --harness omp refusal did not name the retirement: $hout" >&2; return 1; }
    [[ "$(grep -c . <<<"$hout")" -eq 1 ]] || {
        echo "[self-test] the --harness omp refusal was not one line: $hout" >&2; return 1; }
    hrc=0
    hout="$(SDB_CANARY_HARNESS=omp SDB_CANARY_DIR="$dir/gates" "$ROOT/scripts/free-canary.sh" openrouter/nvidia/nemotron-3.5-super-vl:free 2>&1)" || hrc=$?
    [[ "$hrc" -eq 2 ]] || {
        echo "[self-test] SDB_CANARY_HARNESS=omp exited $hrc, want 2: $hout" >&2; return 1; }
    grep -q 'omp was retired (round 124)' <<<"$hout" || {
        echo "[self-test] the env omp refusal did not name the retirement: $hout" >&2; return 1; }
    echo "[self-test] --harness omp and SDB_CANARY_HARNESS=omp refused with the retirement line"
    echo "RESULT: PASS (free-canary self-test)"
}
if [[ "${1:-}" == "--self-test" ]]; then
    self_test
    exit $?
fi

# R124 O2: omp was retired; opencode is the only harness.
refuse_omp_harness() {
    echo "[canary] FATAL: --harness omp: omp was retired (round 124); the harness is opencode only" >&2
    exit 2
}
if [[ "${SDB_CANARY_HARNESS:-opencode}" == "omp" ]]; then
    refuse_omp_harness
fi
_prev_arg=""
for _arg in "$@"; do
    if [[ "$_prev_arg" == "--harness" && "$_arg" == "omp" ]] || [[ "$_arg" == "--harness=omp" ]]; then
        refuse_omp_harness
    fi
    _prev_arg="$_arg"
done
unset _prev_arg _arg
MODEL="${1:-${SDB_CANARY_MODEL:-$DEFAULT_MODEL}}"
WORKER="${SDB_CANARY_WORKER:-7}"
# R102 D4: the canary checks what the paid grid uses: the harness.
HARNESS="${SDB_CANARY_HARNESS:-opencode}"
RUNS="${SDB_RUNS_DIR:-$ROOT/runs}"
IMAGE="$(docker image inspect subdollar-sandbox --format '{{.Id}}' 2>/dev/null || true)"
IMAGE="${IMAGE:-unknown}"
HEALTH="unknown"
FULL="$(cd "$ROOT" && scripts/flake-bar.sh --key)"
if [[ -n "${SDB_CANARY_DIR:-}" ]]; then
    OUT_DIR="$SDB_CANARY_DIR"
else
    OUT_DIR="$(cd "$ROOT" && git rev-parse --path-format=absolute --git-common-dir)/sdb-gates"
fi
RECORD="$OUT_DIR/canary-$FULL.txt"
mkdir -p "$OUT_DIR"

log() { echo "[canary] $*" >&2; }
write_record() {
    {
        echo "commit:  $(cd "$ROOT" && git rev-parse HEAD)"
        echo "key:     $FULL"
        echo "model:   $MODEL"
        echo "harness: $HARNESS"
        echo "image:   $IMAGE"
        echo "points:  ${1:-0}"
        echo "health:  $HEALTH"
        echo "time:    $(date -u +%FT%TZ)"
        echo "RESULT: $2"
    } > "$RECORD"
    log "wrote $RECORD ($2)"
}

RESULT="$(mktemp)"
trap 'rm -f "$RESULT"' EXIT
# R120 F2: an unlisted model is refused here, before the cell and the
# record (the cell's own check only warns for a smoke cell).
"$ROOT/scripts/effort-check.sh" "$MODEL" high >&2 || {
    log "refusing: $MODEL is not a model OpenRouter lists; no canary run, no record"
    exit 1
}
log "free-model phase: $MODEL on worker $WORKER (key $FULL)"
set +e
SDB_CELL_SMOKE=1 SDB_CELL_PHASE=1 SDB_CELL_WORKER="$WORKER" \
SDB_CELL_HARNESS="$HARNESS" SDB_CELL_RESULT="$RESULT" \
SDB_RUNS_DIR="$RUNS" "$ROOT/scripts/sql-cell.sh" "$MODEL" 0.50 480
rc=$?
set -e
if [[ "$rc" -ne 0 ]]; then
    write_record 0 "FAIL (the cell exited $rc)"
    exit 1
fi
read -r points complete infra fault wall id <<<"$(python3 - "$RESULT" <<'PY'
import json, sys
try:
    d = json.load(open(sys.argv[1]))
except Exception as d:
    d = {}
print(
    d.get("points") or 0,
    "1" if d.get("phase_complete") else "0",
    "1" if d.get("infra_error") else "0",
    "1" if d.get("harness_fault") else "0",
    "1" if d.get("over_wall") else "0",
    d.get("campaign_id") or "",
)
PY
)"
if [[ -n "$id" && -f "$RUNS/$id/health.json" ]]; then
    HEALTH="$(python3 - "$RUNS/$id/health.json" <<'PY'
import json, sys
try:
    h = json.load(open(sys.argv[1]))
except Exception:
    print("unknown")
    raise SystemExit(0)
print("turns=%d errors=%d empty=%d" % (
    int(h.get("turns") or 0),
    int(h.get("tool_errors") or 0),
    int(h.get("empty_responses") or 0),
))
PY
)"
fi
reason=""
awk -v p="$points" 'BEGIN { exit !(p > 0) }' || reason="no points"
[[ "$complete" == "1" ]] || reason="${reason:+$reason; }phase not complete"
[[ "$infra" == "0" ]] || reason="${reason:+$reason; }infra error"
[[ "$fault" == "0" ]] || reason="${reason:+$reason; }harness fault"
[[ "$wall" == "0" ]] || reason="${reason:+$reason; }wall stop"
if [[ -n "$id" && -f "$RUNS/$id/campaign.json" ]]; then
    flags="$(grep -ioE 'measurement failed|no source lines|Timed out waiting for response|panicked' \
        "$RUNS/$id/campaign.json" | sort -u | paste -sd, - || true)"
    [[ -z "$flags" ]] || reason="${reason:+$reason; }checker red flag: $flags"
fi
if [[ -n "$reason" ]]; then
    write_record "$points" "FAIL ($reason)"
    exit 1
fi
write_record "$points" "PASS"
