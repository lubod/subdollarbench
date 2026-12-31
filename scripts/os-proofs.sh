#!/usr/bin/env bash
# R143 O4: the sdb-os proofs: the reference kernel passes every ticket, and
# every planted bug is caught.
#
# They may run beside a cell (DECISIONS #54) within these limits: at most 2
# cores, a few minutes at a time, and the grading lock of every running cell
# held while the containers run. The build comes first, without the lock.
#
# R159 L1: with --lanes N up to N proofs run at once, 2 cores each, but one at a
# time from the moment a cell runs. A run of every proof on a clean commit
# writes <git-common-dir>/sdb-gates/<commit>.os.txt, which `ready` needs after a
# change of sdb-os (AGENTS.md).
# R164 Q3: the heavy ones come last, HEAVY_LANES at a time. Machines with four processors
# and disks that move many megabytes run in real time: in six lanes they share the few
# fast cores, are up to four times slower, and a right kernel runs out of time.
#
# Usage: scripts/os-proofs.sh [--lanes N] [--results DIR] [proof, or part of its name]...
#        scripts/os-proofs.sh --self-test
# --results DIR keeps each proof's output (<proof>.log) and, once it has ended,
# its exit code and seconds (<proof>.rc).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
common="$(git rev-parse --path-format=absolute --git-common-dir)"
gates="$common/sdb-gates"
lanes=1
HEAVY='(ticket|passes)_(19|24|25|26)(_|$)|kernels_(19_to_21|22_to_24|25|from_26_(first|second))$|to_26$|phase_5'
HEAVY_LANES=3
results=""
work=""

# The processes of running cells: the program itself, not a command line that only
# names it. Two of these searches at once would take each other for a cell.
CELL='^([^ ]*/)?subdollarbench campaign run'
cells() { pgrep -f "$CELL" || true; }

fatal() {
    echo "[os-proofs] FATAL: $*" >&2
    exit 1
}

# --- what the self-test replaces ---
prepare() {
    docker image inspect subdollar-sandbox-os >/dev/null 2>&1 \
        || fatal "no subdollar-sandbox-os image (see Dockerfile.os)"
    . scripts/own-target.sh
    own_target || exit 1
    exec 8>"$gates/cargo-test.lock"
    flock 8
    # A copy, so that a build beside a long run cannot change what it tests.
    local built
    built="$(nice -n 19 cargo test --lib --no-run 2>&1 | tee "$work/build.log" \
        | sed -n 's/.*Executable .*(\(.*\))$/\1/p')"
    [[ -f "$built" ]] || { tail -n 40 "$work/build.log" >&2; fatal "no test program"; }
    cp "$built" "$work/proofs"
}
known_proofs() {
    "$work/proofs" os::tests::r --ignored --list 2>/dev/null \
        | sed -n 's/^os::tests::\(r[0-9]*_[a-z0-9]*_proof_.*\): test$/\1/p'
}
# TMPDIR: a proof that is stopped leaves up to 250 MB there, and /tmp is memory.
program() {
    CARGO_MANIFEST_DIR="$PWD" SDB_RUNS_DIR="$work/runs" TMPDIR="$work/tmp" exec timeout 300 nice -n 19 \
        "$work/proofs" "os::tests::$1" --exact --ignored --nocapture
}
cell_runs() {
    [[ -z "$(cells)" ]] || return 0
    ! SDB_CELL_RUNS_DIR="$(dirname "$common")/runs" SDB_ALLOW_BESIDE_CELL=0 \
        scripts/beside-cell.sh os-proofs >/dev/null 2>&1
}
# The main checkout's runs/, and wherever a running cell keeps its own.
grading_locks() {
    local pid dir
    {
        echo "$(dirname "$common")/runs/.grading.lock"
        while read -r pid; do
            dir="$(tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null | sed -n 's/^SDB_RUNS_DIR=//p')" || true
            [[ -z "$dir" ]] || echo "$dir/.grading.lock"
        done < <(cells)
    } | sort -u
}
# The time limit stops the program, not Docker: remove what the proofs left, by
# the names only they use. The cargo-test lock keeps a second run away.
remove_containers() {
    docker ps -aq --filter 'name=^sdb-os-(build|linux|boot)-proof-' | xargs -r docker rm -f >/dev/null
}

cleanup() {
    local f
    for f in "$work"/pids/*; do
        [[ -f "$f" ]] && kill "$(cat "$f")" 2>/dev/null || true
    done
    wait || true
    remove_containers || true
    rm -rf "$work"
}

# The proofs that were asked for, in that order: a full name means that proof
# only, anything else every proof that contains it.
chosen() {
    local known want
    known="$(known_proofs)"
    [[ -n "$known" ]] || fatal "no proofs found"
    [[ $# -gt 0 ]] || { echo "$known"; return; }
    for want in "$@"; do
        grep -xF -- "$want" <<<"$known" || grep -F -- "$want" <<<"$known" \
            || fatal "no proof matches $want"
    done | awk '!seen[$0]++'
}

# Each proof takes the locks anew, so a cell waits for the running ones at most.
# The proofs share them; a cell takes its lock for itself (src/grading.rs).
one() {
    local proof="$1" lock fd rc=0 started pid
    while read -r lock; do
        [[ -d "$(dirname "$lock")" ]] || continue
        exec {fd}>>"$lock"
        flock -s "$fd"
    done < <(grading_locks)
    started=$SECONDS
    program "$proof" >"$results/$proof.log" 2>&1 &
    pid=$!
    echo "$pid" >"$work/pids/$proof"
    wait "$pid" || rc=$?
    rm -f "$work/pids/$proof"
    # Stopped from outside: that says nothing about the proof.
    [[ "$rc" -ne 143 ]] || return 0
    echo "$rc $((SECONDS - started))" >"$work/$proof.rc"
    {
        flock 7
        cat "$results/$proof.log"
        echo "[os-proofs] $proof: rc $rc, held the lock for $((SECONDS - started)) s"
    } 7>"$work/print.lock"
    mv "$work/$proof.rc" "$results/$proof.rc"
}

allowed() {
    if [[ "$lanes" -gt 1 ]] && cell_runs; then echo 1; else echo "$lanes"; fi
}

pool() {
    local proof now last="$lanes"
    for proof in "$@"; do
        while now="$(allowed)"; [[ "$(jobs -rp | wc -l)" -ge "$now" ]]; do wait -n || true; done
        [[ "$now" -eq "$last" ]] || echo "[os-proofs] lanes: $now (one while a cell runs)"
        last="$now"
        one "$proof" &
    done
    wait || true
}

clean_commit() {
    [[ -z "$(git status --porcelain --untracked-files=no)" ]] && git rev-parse HEAD || true
}

run() {
    local commit="" started proofs proof rc seconds bad=0 lines=""
    [[ $# -gt 0 ]] || commit="$(clean_commit)"
    started="$(date -u +%FT%TZ)"
    work="$(mktemp -d)"
    trap cleanup EXIT
    trap 'exit 143' INT TERM
    mkdir "$work/pids" "$work/runs" "$work/tmp" "$work/results"
    [[ -n "$results" ]] || results="$work/results"
    prepare
    proofs="$(chosen "$@")"
    mapfile -t proofs <<<"$proofs"
    local light heavy most="$lanes"
    mapfile -t light < <(printf '%s\n' "${proofs[@]}" | grep -vE -- "$HEAVY" || true)
    mapfile -t heavy < <(printf '%s\n' "${proofs[@]}" | grep -E -- "$HEAVY" || true)
    pool "${light[@]}"
    [[ "$lanes" -le "$HEAVY_LANES" ]] || lanes="$HEAVY_LANES"
    pool "${heavy[@]}"
    lanes="$most"
    for proof in "${proofs[@]}"; do
        rc=missing seconds=0
        [[ ! -f "$results/$proof.rc" ]] || read -r rc seconds <"$results/$proof.rc"
        if [[ "$rc" == 0 ]]; then lines+="TEST $proof PASS $seconds"$'\n'; else
            lines+="TEST $proof FAIL $seconds rc=$rc"$'\n'
            echo "[os-proofs] failed: $proof (rc $rc)"
            bad=1
        fi
    done
    local result="RESULT: $([[ $bad -eq 0 ]] && echo PASS || echo FAIL)"
    if [[ -n "$commit" && "$commit" == "$(clean_commit)" ]]; then
        printf 'commit:   %s\nlanes:    %s\nstarted:  %s\n%sfinished: %s\n%s\n' \
            "$commit" "$lanes" "$started" "$lines" "$(date -u +%FT%TZ)" "$result" \
            >"$gates/${commit:0:12}.os.txt"
        echo "[os-proofs] record: $gates/${commit:0:12}.os.txt"
    else
        echo "[os-proofs] no record: not every proof, or not a clean commit"
    fi
    echo "[os-proofs] ${#proofs[@]} proofs, $result"
    return "$bad"
}

self_test() {
    dir="$(mktemp -d)" # Not local: the trap runs after this function.
    trap 'rm -rf "$dir"' EXIT
    git init -q "$dir/repo"
    cd "$dir/repo"
    git config user.email t@t.t
    git config user.name t
    git config commit.gpgsign false
    echo one >file
    git add file
    git commit -qm one
    mkdir "$dir/gates" "$dir/cell"
    gates="$dir/gates"
    : >"$dir/cell/.grading.lock"
    prepare() { :; }
    known_proofs() { printf 'r1_a_proof_%s\n' a b c d e f c_and_more; }
    remove_containers() { :; }
    grading_locks() { echo "$dir/cell/.grading.lock"; }
    cell_runs() { [[ -f "$dir/cell/runs" ]]; }
    # A fake proof notes its start and its end; `wait_for` holds it until a file is there.
    program() {
        echo "+ $1" >>"$dir/events"
        [[ "$1" != "${starts_cell:-}" ]] || { echo cell >>"$dir/events"; touch "$dir/cell/runs"; }
        [[ -z "${starts_cell:-}" ]] || until [[ -f "$dir/cell/runs" ]]; do sleep 0.02; done
        sleep 0.2
        echo "- $1" >>"$dir/events"
        echo "output of $1"
        [[ "$1" != "${stopped:-}" ]] || return 143
        [[ "$1" != "${fails:-}" ]]
    }
    most() { awk '$1 == "+" { n++; if (n > m) m = n } $1 == "-" { n-- } END { print m + 0 }' "$dir/events"; }
    try() { : >"$dir/events"; rm -f "$dir/cell/runs"; (run "$@") >"$dir/out" 2>&1; }
    die() { echo "[self-test] $1" >&2; cat "$dir/out" "$dir/events" >&2; exit 1; }
    local record
    record="$dir/gates/$(git rev-parse --short=12 HEAD).os.txt"

    (exec -a "pgrep -f subdollarbench campaign run" sleep 5) &
    search=$!
    (exec -a "/some/where/subdollarbench campaign run x" sleep 5) &
    cell=$!
    sleep 0.2
    trap 'kill "$search" "$cell" 2>/dev/null || true; rm -rf "$dir"' EXIT
    ! cells | grep -qx "$search" || { echo "[self-test] a search for cells is taken for a cell" >&2; exit 1; }
    cells | grep -qx "$cell" || { echo "[self-test] a running cell is not seen" >&2; exit 1; }
    kill "$search" "$cell"
    echo "[self-test] a cell is found, another search is not one"

    lanes=3
    try || die "seven good proofs failed"
    [[ "$(most)" -eq 3 ]] || die "$(most) proofs at once with 3 lanes"
    [[ "$(grep -c '^TEST .* PASS ' "$record")" -eq 7 ]] && grep -qx 'RESULT: PASS' "$record" \
        || die "the record of a good run is wrong"
    grep -q 'output of r1_a_proof_d' "$dir/out" || die "a proof's output is lost"
    lanes=1
    try || die "one lane failed"
    [[ "$(most)" -eq 1 ]] || die "$(most) proofs at once with 1 lane"
    echo "[self-test] never more proofs at once than lanes"

    lanes=3 HEAVY='proof_[abc]$' HEAVY_LANES=1
    try || die "a run with heavy proofs failed"
    awk '/^\+/ { n++; k++; if (k > 4 && n > 1) bad = 1; if ((k > 4) != ($2 ~ /proof_[abc]$/)) bad = 1 }
         /^-/ { n-- } END { exit bad || k != 7 }' "$dir/events" || die "heavy proofs are not last, or not alone"
    [[ "$lanes" -eq 3 ]] || die "the lanes stay fewer"
    HEAVY='^$'
    echo "[self-test] heavy proofs come last, in their own number of lanes"

    lanes=3 starts_cell=r1_a_proof_b
    try || die "a run beside a cell failed"
    awk '$1 == "cell" { c = 1; next } $1 == "+" { n++; if (c && last && n > 1) bad = 1 }
         $1 == "-" { n--; if (c) last = 1 } END { exit bad }' "$dir/events" \
        || die "two proofs at once beside a cell"
    [[ "$(grep -c '^+' "$dir/events")" -eq 7 ]] || die "a proof was lost beside a cell"
    starts_cell=""
    echo "[self-test] one proof at a time from the moment a cell runs"

    : >"$dir/events"
    ( exec 6>>"$dir/cell/.grading.lock"; flock 6; touch "$dir/held"; sleep 0.6; echo free >>"$dir/events" ) &
    until [[ -f "$dir/held" ]]; do sleep 0.02; done
    rm -f "$dir/cell/runs"
    (run r1_a_proof_a r1_a_proof_b) >"$dir/out" 2>&1 || die "a run after a held lock failed"
    [[ "$(head -n 1 "$dir/events")" == free ]] || die "a proof ran while a cell held the grading lock"
    wait
    echo "[self-test] no proof runs while a cell holds the grading lock"

    fails=r1_a_proof_c
    if try; then die "a failed proof passed"; fi
    grep -q '^TEST r1_a_proof_c FAIL .* rc=1$' "$record" && grep -qx 'RESULT: FAIL' "$record" \
        || die "the record hides a failed proof"
    fails=""
    rm "$record"
    try r1_a_proof_c || die "one proof failed"
    [[ "$(grep -c '^+' "$dir/events")" -eq 1 ]] || die "a full name ran another proof too"
    try proof_c || die "a part of a name failed"
    [[ "$(grep -c '^+' "$dir/events")" -eq 2 ]] || die "a part of a name missed a proof"
    if try nothing; then die "an unknown name passed"; fi
    echo two >file
    try || die "a run on changed files failed"
    [[ -z "$(ls "$dir/gates")" ]] || die "a run of some proofs, or on changed files, left a record"
    echo "[self-test] the record is of every proof on a clean commit, and it tells of a failure"
    mkdir "$dir/kept"
    results="$dir/kept"
    try proof_a || die "a run with --results failed"
    [[ "$(cut -d' ' -f1 "$dir/kept/r1_a_proof_a.rc")" == 0 && -s "$dir/kept/r1_a_proof_a.log" ]] \
        || die "--results kept nothing"
    stopped=r1_a_proof_b
    if try proof_a proof_b; then die "a stopped proof passed"; fi
    [[ ! -f "$dir/kept/r1_a_proof_b.rc" && -f "$dir/kept/r1_a_proof_a.rc" ]] \
        || die "a stopped proof has a result"
    echo "[self-test] a stopped proof has no result"
    echo "RESULT: PASS (os-proofs self-test)"
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --self-test) self_test; exit 0 ;;
        --lanes)
            [[ "${2:-}" =~ ^[1-9][0-9]?$ ]] || fatal "--lanes needs a number"
            [[ "$2" -eq 1 || "$2" -le $(($(nproc) / 2)) ]] || fatal "$2 lanes need $(($2 * 2)) cores, this host has $(nproc)"
            lanes="$2"
            shift 2 ;;
        --results)
            [[ -d "${2:-}" ]] || fatal "--results needs a folder"
            results="$(realpath "$2")"
            shift 2 ;;
        -*) fatal "unknown option $1" ;;
        *) break ;;
    esac
done
run "$@"
