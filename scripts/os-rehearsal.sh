#!/usr/bin/env bash
# R152 B2: the $0 rehearsal of sdb-os. The real launcher runs every phase in a
# chain with the reference kernel in place of a model. Only when each ticket
# passed with its full points and nothing was spent, it writes the record that
# scripts/sql-cell.sh asks a paid sdb-os cell for:
# <git-common-dir>/sdb-gates/rehearsal-<full key>.txt.
#
# Usage: scripts/os-rehearsal.sh [--self-test]
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export SDB_CAMPAIGN=sdb-os
SPEC="$ROOT/campaigns/sdb-os/campaign.json"

# One phase through the launcher, on a test worker. $1: phase, $2: the phase
# before it (empty for the first). The self-test replaces it.
run_cell() {
    local args=()
    [[ -n "$2" ]] || args=(0.99 480 --workspace "$ROOT/campaigns/sdb-os/reference")
    SDB_CELL_REHEARSAL=1 SDB_CELL_WORKER=9 SDB_CELL_PHASE="$1" SDB_CELL_CHAIN="$2" \
        "$ROOT/scripts/sql-cell.sh" rehearsal/reference "${args[@]}"
}

# Prints nothing when the phase's rollup is a full, free pass; else the reason.
phase_fault() {
    python3 -I - "$SPEC" "$1" "$2" <<'PY'
import json, sys
spec, phase, rollup = json.load(open(sys.argv[1])), int(sys.argv[2]), json.load(open(sys.argv[3]))
want = next(p["stages"] for p in spec["phases"] if p["id"] == phase)
tier = {s["id"]: s.get("tier", 1) for s in spec["stages"]}
got = {s["id"]: s for s in rollup.get("stages") or []}
if rollup.get("name") != "sdb-os" or not rollup.get("rehearsal"):
    sys.exit(print("the run is not an sdb-os rehearsal"))
for t in want:
    if t not in got:
        sys.exit(print(f"ticket {t} was not run"))
    if not got[t].get("passed"):
        sys.exit(print(f"ticket {t} failed"))
    if abs(got[t].get("points", 0) - tier[t]) > 0.001:
        sys.exit(print(f"ticket {t} earned {got[t].get('points')} of {tier[t]} points"))
if rollup.get("total_cost_usd") or rollup.get("billed_usd"):
    sys.exit(print(f"it spent ${rollup.get('total_cost_usd')}"))
PY
}

rehearse() { # <runs dir> <gates dir>
    local runs="$1" gates="$2" chain="" p id fault full record
    local -a phases
    mapfile -t phases < <(python3 -I -c 'import json,sys
for p in json.load(open(sys.argv[1]))["phases"]: print(p["id"])' "$SPEC")
    full="$("$ROOT/scripts/flake-bar.sh" --key)"
    record="$gates/rehearsal-$full.txt"
    # R152-3: an earlier pass of this key holds only until the next rehearsal.
    [[ ! -e "$record" ]] || mv -f "$record" "$record.withdrawn"
    for p in "${phases[@]}"; do
        run_cell "$p" "$chain" > "$runs/phase-$p.log" 2>&1 || {
            echo "[os-rehearsal] FAIL: phase $p ended with an error ($runs/phase-$p.log)" >&2; return 1; }
        id="$(sed -n 's#^rollup: .*/\(campaign_[^/]*\)/campaign.json$#\1#p' "$runs/phase-$p.log" | tail -n 1)"
        [[ -n "$id" && -f "$runs/$id/campaign.json" ]] || {
            echo "[os-rehearsal] FAIL: phase $p left no rollup ($runs/phase-$p.log)" >&2; return 1; }
        fault="$(phase_fault "$p" "$runs/$id/campaign.json" || true)"
        [[ -z "$fault" ]] || { echo "[os-rehearsal] FAIL: phase $p: $fault ($runs/$id)" >&2; return 1; }
        echo "[os-rehearsal] phase $p: every ticket passed, \$0"
        chain="$id"
    done
    mkdir -p "$gates"
    {
        echo "commit:  $(git -C "$ROOT" rev-parse HEAD)"
        echo "campaign: sdb-os"
        echo "key:     rehearsal-$full"
        echo "phases:  ${phases[*]} in a chain, the reference kernel, one lane"
        echo "image:   $(docker image inspect subdollar-sandbox-os --format '{{.Id}}' 2>/dev/null || echo unknown)"
        echo "time:    $(date -u +%FT%TZ)"
        echo "RESULT: PASS"
    } > "$record"
    echo "[os-rehearsal] wrote $record"
}

self_test() {
    local dir bad=0 case out
    dir="$(mktemp -d)"
    trap 'rm -rf "'"$dir"'"' EXIT
    # A launcher that writes the rollup of a phase, with one fault planted in
    # phase 2, and refuses a phase that isn't chained to the one before.
    run_cell() {
        local id="campaign_sdb-os_fake_p$1"
        [[ "$1" == 1 && -z "$2" || "$2" == "campaign_sdb-os_fake_p$(($1 - 1))" ]] || return 1
        mkdir -p "$runs/$id"
        python3 -I - "$SPEC" "$1" "$case" "$runs/$id/campaign.json" <<'PY'
import json, sys
spec, phase, case, out = json.load(open(sys.argv[1])), int(sys.argv[2]), sys.argv[3], sys.argv[4]
tier = {s["id"]: s.get("tier", 1) for s in spec["stages"]}
stages = [{"id": t, "passed": True, "points": tier[t]} for t in next(p["stages"] for p in spec["phases"] if p["id"] == phase)]
r = {"name": "sdb-os", "rehearsal": True, "stages": stages, "total_cost_usd": 0.0}
if phase == 2:
    if case == "failed": stages[-1].update(passed=False, points=0)
    if case == "missing": stages.pop()
    if case == "late": stages[0]["points"] *= 0.4
    if case == "spent": r["total_cost_usd"] = 0.01
    if case == "paid": r["rehearsal"] = False
json.dump(r, open(out, "w"))
PY
        [[ "$case" != crash || "$1" != 2 ]] || return 1
        echo "rollup: $runs/$id/campaign.json"
    }
    for case in ok failed missing late spent paid crash; do
        local runs="$dir/$case"
        mkdir -p "$runs"
        out="$(rehearse "$runs" "$runs/gates" 2>&1)" || true
        if [[ "$case" == ok ]]; then
            grep -q '^RESULT: PASS$' "$runs"/gates/rehearsal-*.txt 2>/dev/null \
                && grep -q "^key: *rehearsal-$("$ROOT/scripts/flake-bar.sh" --key)\$" "$runs"/gates/rehearsal-*.txt \
                || { echo "[self-test] a full pass wrote no record: $out"; bad=1; }
        elif compgen -G "$runs/gates/*" >/dev/null || ! grep -q 'FAIL: phase 2' <<<"$out"; then
            echo "[self-test] $case: a record, or no reason: $out"; bad=1
        fi
    done
    # A pass, then a failure of the same key: no record is left.
    case=failed
    out="$(runs="$dir/failed"; rehearse "$dir/failed" "$dir/ok/gates" 2>&1)" || true
    if compgen -G "$dir/ok/gates/*.txt" >/dev/null; then
        echo "[self-test] a failed rehearsal left the earlier record: $out"; bad=1
    fi
    [[ "$bad" -eq 0 ]] || return 1
    echo "RESULT: PASS (os-rehearsal self-test)"
}

if [[ "${1:-}" == "--self-test" ]]; then
    self_test
    exit
fi
[[ $# -eq 0 ]] || { echo "usage: os-rehearsal.sh [--self-test]" >&2; exit 2; }
# The record is for a commit, and the runs are nobody's results.
[[ -z "$(git -C "$ROOT" status --porcelain --untracked-files=no)" ]] || {
    echo "[os-rehearsal] FATAL: uncommitted changes; commit first" >&2; exit 1; }
SDB_RUNS_DIR="$(mktemp -d /var/tmp/sdb-os-rehearsal.XXXXXX)"
export SDB_RUNS_DIR
# Every finished run writes the local results page: keep this one out of portal/.
export SDB_PORTAL_DIR="$SDB_RUNS_DIR/portal"
rehearse "$SDB_RUNS_DIR" "$(git -C "$ROOT" rev-parse --path-format=absolute --git-common-dir)/sdb-gates"
rm -rf "$SDB_RUNS_DIR"
