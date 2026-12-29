#!/usr/bin/env bash
# R27 F5: resumable flake bar for the live SQL ladder proofs.
#
# Usage: scripts/flake-bar.sh [--passes K] [--only <test>] [--load L] [--self-test]
#        SDB_CAMPAIGN=sdb-os scripts/flake-bar.sh [--passes K] [--lanes N]
#
# The record is <git-common-dir>/sdb-gates/flake-<key>.txt. Each finished
# test run appends one line immediately, so an interrupted chunk is kept;
# the summary at the end is recomputed over every line so far.
set -euo pipefail
BAR_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# R124 O2: omp was retired; opencode is the only harness.
if [[ "${SDB_FLAKE_HARNESS:-opencode}" == "omp" ]]; then
    echo "[flake] FATAL: --harness omp: omp was retired (round 124); the harness is opencode only" >&2
    exit 2
fi
_prev_arg=""
for _arg in "$@"; do
    if [[ "$_prev_arg" == "--harness" && "$_arg" == "omp" ]] || [[ "$_arg" == "--harness=omp" ]]; then
        echo "[flake] FATAL: --harness omp: omp was retired (round 124); the harness is opencode only" >&2
        exit 2
    fi
    _prev_arg="$_arg"
done
unset _prev_arg _arg
cd "$(git rev-parse --show-toplevel)" || exit 1

# R27-3/R28 F2: the record is keyed by graded content, not by commit, so
# a docs-only commit keeps the same resumable record. The paths are the
# same list scripts/gate.sh reads.
. "$BAR_ROOT/scripts/graded-filter.sh"
. "$BAR_ROOT/scripts/bar-proofs.sh"
. "$BAR_ROOT/scripts/bar-targets.sh"
. "$BAR_ROOT/scripts/bar-scheduler.sh"
# R142 C1: a wrong campaign name must stop here, not hash an empty list.
_graded="$(graded_path_entries)" && _grader="$(grader_path_entries)" || exit 2
mapfile -t graded_paths <<<"$_graded"
mapfile -t grader_paths <<<"$_grader"
unset _graded _grader
# R68 F1: the full key covers every graded path (the fingerprint and the
# --ready scope); the grader key covers only the paths the bar's live
# proofs execute or that decide a score, and keys the bar record.
flake_key() {
    local repo="$1" tree="$2"
    ( cd "$repo" && git ls-tree -r "$tree" -- "${graded_paths[@]}" \
        | graded_filter \
        | sha256sum | cut -c1-12 )
}
grader_key() {
    local repo="$1" tree="$2"
    ( cd "$repo" && git ls-tree -r "$tree" -- "${grader_paths[@]}" \
        | graded_filter \
        | sha256sum | cut -c1-12 )
}

passes=1
only=""
self_test=0
key_only=0
grader_key_only=0
list_only=0
load=0
lanes=1
while [[ $# -gt 0 ]]; do
    case "$1" in
        --passes)
            [[ $# -ge 2 ]] || { echo "[flake] --passes needs a value" >&2; exit 2; }
            passes="$2"; shift 2 ;;
        --only)
            [[ $# -ge 2 ]] || { echo "[flake] --only needs a test name" >&2; exit 2; }
            only="$2"; shift 2 ;;
        --key)
            key_only=1; shift ;;
        --grader-key)
            grader_key_only=1; shift ;;
        --self-test)
            self_test=1; shift ;;
        --list)
            list_only=1; shift ;;
        --load)
            [[ $# -ge 2 ]] || { echo "[flake] --load needs a value" >&2; exit 2; }
            load="$2"; shift 2 ;;
        --lanes)
            [[ $# -ge 2 ]] || { echo "[flake] --lanes needs a value" >&2; exit 2; }
            lanes="$2"; shift 2 ;;
        *)
            echo "[flake] unknown argument: $1" >&2; exit 2 ;;
    esac
done
[[ "$passes" =~ ^[0-9]+$ ]] && [[ "$passes" -gt 0 ]] || {
    echo "[flake] --passes must be a positive integer" >&2; exit 2
}
[[ "$load" =~ ^[0-9]+$ ]] || {
    echo "[flake] --load must be a non-negative integer" >&2; exit 2
}
# R159 L2: sdb-sql's proofs share ports and time their servers; bar-scheduler.sh
# says which of them may run together.
[[ "$lanes" == 1 || "${SDB_CAMPAIGN:-sdb-sql}" == "sdb-os" ]] || {
    echo "[flake] --lanes is for sdb-os's proofs only" >&2; exit 2
}
[[ "$lanes" =~ ^[1-9][0-9]?$ ]] && [[ "$lanes" -eq 1 || "$lanes" -le $(($(nproc) / 2)) ]] || {
    echo "[flake] --lanes must be 1 to $(($(nproc) / 2)): each lane uses 2 cores" >&2; exit 2
}

# R52 F4 (round 40 F2): the one key computation; sql-cell.sh and grid.sh
# call this instead of copying the graded-path hash. R68 F1: the bar
# record, sql-cell.sh, grid.sh and publish.sh use --grader-key; --key is
# the full key (the fingerprint and the --ready scope).
if [[ "$key_only" -eq 1 ]]; then
    flake_key "$(git rev-parse --show-toplevel)" HEAD
    exit 0
fi
if [[ "$grader_key_only" -eq 1 ]]; then
    grader_key "$(git rev-parse --show-toplevel)" HEAD
    exit 0
fi

# R61 F7: the list lives in scripts/bar-proofs.sh, shared with the ready
# gate's proof map so the two cannot drift.
# R152 B1: sdb-os has its own proofs. scripts/os-proofs.sh runs them, and it
# takes the cargo-test lock itself: never start this bar under that lock.
os_bar() { [[ "${SDB_CAMPAIGN:-sdb-sql}" == "sdb-os" ]]; }
os_proofs() { "$BAR_ROOT/scripts/os-proofs.sh" "$1"; }
os_pass() { "$BAR_ROOT/scripts/os-proofs.sh" --lanes "$lanes" --results "$@"; }
tests_from_source() {
    if os_bar; then
        grep -oE '^fn r[0-9]+_[a-z0-9]+_proof_[a-z0-9_]+' \
            "$(git rev-parse --show-toplevel)/src/os/tests.rs" | sed 's/^fn //'
        return
    fi
    bar_proofs "$(git rev-parse --show-toplevel)"
}

# R61 F7: the ready gate's self-test compares its map against this list.
# `--list` is read-only, like --key, so it stays allowed beside a cell.
if [[ "$list_only" -eq 1 ]]; then
    # R91 B2: a dry run of the next bar's targets, with each reason.
    mapfile -t list_tests < <(tests_from_source)
    bar_targets_for "$(git rev-parse --show-toplevel)" "${list_tests[@]}"
    exit 0
fi

# R56 F6: the bar runs the live proofs; it refuses next to a live cell.
# `--key` above is only a hash and stays allowed.
"$BAR_ROOT/scripts/beside-cell.sh" "flake-bar" || exit 1
if [[ "${SDB_BESIDE_CELL_ONLY:-0}" == "1" ]]; then
    exit 0
fi

runs_for() {
    awk -v t="$1" '$1 == "TEST" && $2 == t && $3 != "RERUN" { n++ } END { print n + 0 }' "$2"
}
passes_for() {
    awk -v t="$1" '$1 == "TEST" && $2 == t && $3 == "PASS" { n++ } END { print n + 0 }' "$2"
}
fails_for() {
    awk -v t="$1" '$1 == "TEST" && $2 == t && $3 == "FAIL" { n++ } END { print n + 0 }' "$2"
}
cured_for() {
    awk -v t="$1" '$1 == "TEST" && $2 == t && $3 == "RERUN" && $4 == "PASS" { n++ } END { print n + 0 }' "$2"
}
rerun_fail_for() {
    awk -v t="$1" '$1 == "TEST" && $2 == t && $3 == "RERUN" && $4 == "FAIL" { n++ } END { print n + 0 }' "$2"
}

summary() {
    local record="$1"
    shift
    local tests=("$@")
    local any_fail=0 min_runs=0 min_target=0 all_full=1 line total_cured=0 cured_names=()
    echo "--- summary ---"
    local harness
    harness="$(awk '$1 == "HARNESS" {
        t = $2; $1 = ""; $2 = ""; sub(/^  */, "");
        print t ": " $0; exit
    }' "$record")"
    if [[ -n "$harness" ]]; then
        echo "RESULT: FAIL (harness: $harness)"
        return 1
    fi
    for t in "${tests[@]}"; do
        local runs passes fails cured rf target
        # R91 B2: the target pinned in this record (fallback: fixed, 20).
        target="$(bar_target_for "$record" "$t")"
        runs=$(runs_for "$t" "$record")
        passes=$(passes_for "$t" "$record")
        fails=$(fails_for "$t" "$record")
        cured=$(cured_for "$t" "$record")
        rf=$(rerun_fail_for "$t" "$record")
        line="${passes}/${runs} ${t} cured=${cured}"
        if [[ "$fails" -gt 0 ]]; then line+=" FAIL=${fails}"; fi
        if [[ "$rf" -gt 0 || "$cured" -gt 1 ]]; then line+=" RERUN=FAIL"; any_fail=1; fi
        if [[ $((fails - cured - rf)) -gt 0 ]]; then any_fail=1; fi
        total_cured=$((total_cured + cured))
        [[ "$cured" -gt 0 ]] && cured_names+=("$t")
        echo "$line"
        if [[ "$runs" -lt "$target" ]]; then all_full=0; fi
        if [[ "$min_target" -eq 0 \
            || $((runs * min_target)) -lt $((min_runs * target)) ]]; then
            min_runs="$runs"
            min_target="$target"
        fi
    done
    if [[ "$total_cured" -gt 2 ]]; then any_fail=1; fi
    if [[ "$any_fail" -eq 1 ]]; then
        local failed=()
        for t in "${tests[@]}"; do
            if [[ "$(rerun_fail_for "$t" "$record")" -gt 0 \
                || "$(cured_for "$t" "$record")" -gt 1 \
                || $(( $(fails_for "$t" "$record") - $(cured_for "$t" "$record") - $(rerun_fail_for "$t" "$record") )) -gt 0 ]]; then
                failed+=("$t")
            fi
        done
        echo "RESULT: FAIL (${failed[*]:-too many cured})"
        return 1
    fi
    if [[ "$all_full" -eq 1 ]]; then
        if [[ "$total_cured" -gt 0 ]]; then
            echo "RESULT: PASS (cured: $(IFS=,; echo "${cured_names[*]}" | sed 's/,/, /g'))"
        else
            echo "RESULT: PASS"
        fi
    else
        echo "RESULT: IN PROGRESS (min runs ${min_runs}/${min_target})"
    fi
    return 0
}

run_one() {
    if os_bar; then
        os_proofs "$1"
        return
    fi
    nice -n 10 cargo test --lib "pipeline::tests::$1" -- --exact --nocapture
}

# R62 F4: a run that never produced a test result is a harness failure, not
# a proof FAIL. Exit 127 is the shell's "cannot run cargo"; a filter that
# matched no test is R61-1's silent-pass mode.
harness_reason() {
    local rc="$1" log="$2"
    if [[ "$rc" -eq 127 ]]; then
        echo "exit 127"
        return 0
    fi
    if grep -q '^running 0 tests' "$log"; then
        echo "filter matched 0 tests"
        return 0
    fi
    if ! grep -q '^test result:' "$log"; then
        echo "no test result line"
        return 0
    fi
    return 1
}

# R91 B3: record one finished run, and on a failure its immediate rerun.
# Returns 1 only when the rerun is a harness failure (the bar must stop);
# a real rerun FAIL sets the bar's failed state and the chunk goes on.
record_result() {
    local record="$1" t="$2" rc="$3" run_log="$4" elapsed="$5"
    if [[ "$rc" -eq 0 ]]; then
        echo "TEST $t PASS $elapsed $(date -u +%FT%TZ)" >> "$record"
        return 0
    fi
    record_failure "$record" "$t" "$run_log" "$elapsed"
    rerun_failed "$record" "$t" "$run_log"
}

record_failure() {
    local record="$1" t="$2" run_log="$3" elapsed="$4"
    local utc base full_log
    utc="$(date -u +%Y%m%dT%H%M%SZ)"
    base="${record%.txt}"
    full_log="${base}-${t}-${utc}.log"
    cp "$run_log" "$full_log"
    echo "TEST $t FAIL $elapsed $(date -u +%FT%TZ) log=$full_log" >> "$record"
    echo "OUTPUT-BEGIN" >> "$record"
    tail -n 40 "$run_log" | sed 's/^/  /' >> "$record"
    echo "OUTPUT-END" >> "$record"
}

rerun_failed() {
    local record="$1" t="$2" run_log="$3"
    local reason utc base r0 rrc
    utc="$(date -u +%Y%m%dT%H%M%SZ)"
    base="${record%.txt}"
    r0=$SECONDS
    rrc=0
    run_one "$t" > "$run_log" 2>&1 || rrc=$?
    if reason="$(harness_reason "$rrc" "$run_log")"; then
        echo "HARNESS $t rerun: $reason" >> "$record"
        failed=1
        return 1
    fi
    if [[ "$rrc" -eq 0 ]]; then
        echo "TEST $t RERUN PASS $((SECONDS - r0)) $(date -u +%FT%TZ)" >> "$record"
    else
        cp "$run_log" "${base}-${t}-rerun-${utc}.log"
        echo "TEST $t RERUN FAIL $((SECONDS - r0)) $(date -u +%FT%TZ) log=${base}-${t}-rerun-${utc}.log" >> "$record"
        failed=1
    fi
    return 0
}

# R28 F3: one failure is recorded and the chunk continues; the caller's
# summary always covers the full test list. R91 B3: the plan (bar_plan)
# runs up to three correctness-only proofs at once on distinct workers;
# every timing proof runs alone, with nothing beside it.
run_chunk() {
    local record="$1" passes="$2"
    shift 2
    local tests=("$@")
    local pass t line rc reason t0 elapsed idx mlog
    local -a remaining plan members pids mlogs mtests
    for ((pass = 1; pass <= passes; pass++)); do
        remaining=()
        for t in "${tests[@]}"; do
            if [[ "$(runs_for "$t" "$record")" -lt "$(bar_target_for "$record" "$t")" ]]; then
                remaining+=("$t")
            fi
        done
        [[ ${#remaining[@]} -gt 0 ]] || break
        mapfile -t plan < <(bar_plan "${remaining[@]}")
        for line in "${plan[@]}"; do
            case "$line" in
                BATCH\ *)
                    members=(${line#BATCH })
                    pids=()
                    mlogs=()
                    mtests=()
                    t0=$SECONDS
                    for t in "${members[@]}"; do
                        mlog="$record.run.$$.$t.log"
                        ( run_one "$t" > "$mlog" 2>&1; echo $? > "$mlog.rc" ) &
                        pids+=($!)
                        mtests+=("$t")
                        mlogs+=("$mlog")
                    done
                    local any_harness=0
                    for idx in "${!pids[@]}"; do
                        wait "${pids[$idx]}" || true
                        t="${mtests[$idx]}"
                        rc="$(cat "${mlogs[$idx]}.rc" 2>/dev/null || echo 1)"
                        elapsed=$((SECONDS - t0))
                        if reason="$(harness_reason "$rc" "${mlogs[$idx]}")"; then
                            echo "HARNESS $t $reason" >> "$record"
                            failed=1
                            any_harness=1
                        elif ! record_result "$record" "$t" "$rc" "${mlogs[$idx]}" "$elapsed"; then
                            any_harness=1
                        fi
                        rm -f "${mlogs[$idx]}" "${mlogs[$idx]}.rc"
                    done
                    [[ "$any_harness" -eq 1 ]] && return 1
                    ;;
                ALONE\ *)
                    t="${line#ALONE }"
                    t0=$SECONDS
                    rc=0
                    run_one "$t" > "$log" 2>&1 || rc=$?
                    if reason="$(harness_reason "$rc" "$log")"; then
                        echo "HARNESS $t $reason" >> "$record"
                        failed=1
                        return 1
                    fi
                    record_result "$record" "$t" "$rc" "$log" "$((SECONDS - t0))" || return 1
                    ;;
                *)
                    echo "HARNESS plan bad line: $line" >> "$record"
                    failed=1
                    return 1
                    ;;
            esac
        done
    done
}

last_seconds() {
    awk -v t="$1" '$1 == "TEST" && $2 == t && $3 != "RERUN" { s = $4 } END { print s + 0 }' "$2"
}

# R159 L2: sdb-os's bar in lanes. One call of os-proofs.sh runs a pass, the
# longest proofs first, so that no lane is left with a long one at the end. Each
# result is recorded as soon as it is there; a failed proof runs again alone
# after its pass. A stopped bar keeps what it has recorded, a failure too.
run_lanes() {
    local record="$1" passes="$2"
    shift 2
    local tests=("$@")
    local pass t rc seconds reason dir pid more stop
    local -a remaining failures
    local -A seen
    for ((pass = 1; pass <= passes; pass++)); do
        mapfile -t remaining < <(for t in "${tests[@]}"; do
            [[ "$(runs_for "$t" "$record")" -ge "$(bar_target_for "$record" "$t")" ]] \
                || echo "$(last_seconds "$t" "$record") $t"
        done | sort -s -k1,1nr | cut -d' ' -f2)
        [[ ${#remaining[@]} -gt 0 ]] || break
        dir="$(mktemp -d)"
        failures=() seen=() stop=0 more=1
        os_pass "$dir" "${remaining[@]}" > "$dir/out" 2>&1 &
        pid=$!
        while [[ "$more" -eq 1 ]]; do
            sleep "${SDB_BAR_LOOK:-1}"
            kill -0 "$pid" 2>/dev/null || more=0 # Its last results are read below.
            for t in "${remaining[@]}"; do
                [[ -z "${seen[$t]:-}" && -f "$dir/$t.rc" ]] || continue
                seen[$t]=1
                read -r rc seconds < "$dir/$t.rc"
                if reason="$(harness_reason "$rc" "$dir/$t.log")"; then
                    echo "HARNESS $t $reason" >> "$record"
                    stop=1
                elif [[ "$rc" -eq 0 ]]; then
                    record_result "$record" "$t" 0 "$dir/$t.log" "$seconds"
                else
                    record_failure "$record" "$t" "$dir/$t.log" "$seconds"
                    failures+=("$t")
                fi
            done
        done
        rc=0
        wait "$pid" || rc=$?
        if [[ "$rc" -gt 128 ]]; then
            echo "stopped: $(date -u +%FT%TZ)" >> "$record"
            stop=1
        else
            for t in "${remaining[@]}"; do
                [[ -n "${seen[$t]:-}" ]] && continue
                echo "HARNESS $t no result: $(tail -n 1 "$dir/out")" >> "$record"
                stop=1
            done
        fi
        if [[ "$stop" -eq 0 ]]; then
            for t in "${failures[@]}"; do
                rerun_failed "$record" "$t" "$dir/$t.log" || { stop=1; break; }
            done
        fi
        rm -rf "$dir"
        if [[ "$stop" -eq 1 ]]; then
            failed=1
            return 1
        fi
    done
}

# R159 L2: what the lanes must record, on a fake pass.
lanes_self_test() (
    home="$1" SDB_BAR_LOOK=0.05 failed=0
    record="$home/lanes.txt"
    fake() { # <results dir> <proof> <rc> <seconds>
        [[ "$3" -eq 0 ]] && echo "test result: ok. 1 passed" > "$1/$2.log" \
            || echo "test result: FAILED. 0 passed; 1 failed" > "$1/$2.log"
        echo "$3 $4" > "$1/$2.rc"
    }
    die() { echo "[self-test] lanes: $1" >&2; cat "$record" >&2; exit 1; }
    want() { grep -qE "$1" "$record" || die "$2"; }

    # A finished proof is recorded while its pass goes on; the next pass starts
    # with the longest; a failure that a rerun cures is cured.
    : > "$record"
    os_pass() {
        local into="$1" t; shift
        echo "$*" >> "$home/order"
        fake "$into" short 0 5
        for _ in $(seq 100); do grep -q '^TEST short PASS 5 ' "$record" && break; sleep 0.05; done
        grep -q '^TEST short PASS 5 ' "$record" || return 1
        fake "$into" long 0 90
        fake "$into" flaky "$([[ "$(wc -l < "$home/order")" -eq 1 ]] && echo 101 || echo 0)" 40
    }
    run_one() { echo "$1" >> "$home/alone"; echo "test result: ok. 1 passed"; }
    run_lanes "$record" 20 short long flaky || die "a good bar stopped"
    [[ "$(head -n 2 "$home/order")" == $'short long flaky\nlong flaky short' ]] \
        || die "the longest proofs are not first: $(head -n 2 "$home/order")"
    [[ "$(wc -l < "$home/order")" -eq 20 && "$(cat "$home/alone")" == flaky ]] || die "wrong runs"
    summary "$record" short long flaky | grep -qx 'RESULT: PASS (cured: flaky)' || die "no cure"
    [[ "$failed" -eq 0 ]] || die "a cured failure failed the bar"

    # A failed rerun fails the bar, and the bar goes on.
    : > "$record"; : > "$home/order"
    run_one() { echo "test result: FAILED. 0 passed; 1 failed"; return 101; }
    run_lanes "$record" 2 short long flaky || die "a failed rerun stopped the bar"
    want '^TEST flaky RERUN FAIL ' "the failed rerun is not recorded"
    [[ "$failed" -eq 1 && "$(runs_for long "$record")" -eq 2 ]] || die "a failed rerun was not a failure"

    # A proof without a result is a harness failure and stops the bar.
    failed=0; : > "$record"
    os_pass() { fake "$1" short 0 5; echo "no image"; return 1; }
    if run_lanes "$record" 2 short long; then die "a missing result did not stop the bar"; fi
    want '^HARNESS long no result: no image$' "a missing result is not named"
    [[ "$failed" -eq 1 && "$(runs_for short "$record")" -eq 1 ]] || die "a missing result lost another one"

    # A stopped bar: no harness failure, and the failure it saw stays.
    failed=0; : > "$record"
    os_pass() { fake "$1" short 0 5; fake "$1" flaky 101 5; return 143; }
    if run_lanes "$record" 2 short long flaky; then die "a stopped bar went on"; fi
    want '^stopped: ' "the stop is not recorded"
    want '^TEST short PASS ' "a stop lost a result"
    want '^TEST flaky FAIL ' "a stop hid a failure"
    ! grep -q '^HARNESS' "$record" || die "a stop reads as a harness failure"
    out="$(summary "$record" short long flaky || true)"
    [[ "$out" == *$'\nRESULT: FAIL (flaky)' ]] || die "a stop cured a failure: $out"

    # sdb-sql keeps its own plan.
    rc=0
    out="$(SDB_CAMPAIGN=sdb-sql "$BAR_ROOT/scripts/flake-bar.sh" --lanes 2 --list 2>&1)" || rc=$?
    [[ "$rc" -eq 2 && "$out" == *"for sdb-os's proofs only"* ]] || die "sdb-sql took --lanes: $out"
    echo "[self-test] sdb-os's lanes record what one lane records"
)

if [[ "$self_test" -eq 1 ]]; then
    . "$BAR_ROOT/scripts/long-test-lock.sh"
    # R48 F3: the load helper's own self-test runs with the bar's.
    scripts/flake-load.sh self-test
    # R45-1: the bar is the union of every ladder proof and the r45 live
    # proofs; it must not shrink to the SQL_PERF_LIVE skip list.
    mapfile -t bar_tests < <(tests_from_source)
    while IFS= read -r t; do
        printf '%s\n' "${bar_tests[@]}" | grep -qx "$t" \
            || { echo "[flake] bar list missing $t"; exit 1; }
    done < <(grep -ohE 'fn test_pipeline_eval_only_sql_[a-z0-9_]*_live' src/pipeline.rs src/pipeline/tests.rs \
        | sed 's/^fn //' | sort -u)
    for t in "${bar_tests[@]}"; do
        [[ "$t" =~ ^[a-z0-9_]+$ ]] || { echo "[flake] bad bar name: $t"; exit 1; }
    done
    for t in r45_f1_reference_scores_one r45_f5_perfscore_cli \
        r49_f2_unsynced_candidate_floors_live; do
        printf '%s\n' "${bar_tests[@]}" | grep -qx "$t" \
            || { echo "[flake] bar list missing $t"; exit 1; }
    done
    # 30 before round 91 (round 89 added the two reference proofs); R91 B4
    # adds the four negative proofs and the replay.
    [[ ${#bar_tests[@]} -eq 35 ]] \
        || { echo "[flake] bar list has ${#bar_tests[@]} tests, expected 35"; exit 1; }
    # R152 B1: sdb-os runs its own proofs, each 20 times, through os-proofs.sh.
    os_list="$(SDB_CAMPAIGN=sdb-os "$BAR_ROOT/scripts/flake-bar.sh" --list)"
    os_want="$(grep -c '^#\[ignore = "needs the sdb-os image' "$BAR_ROOT/src/os/tests.rs")"
    [[ "$os_want" -gt 0 && "$(wc -l <<<"$os_list")" -eq "$os_want" \
        && "$(grep -cE '^TARGET r[0-9]+_[a-z0-9]+_proof_[a-z0-9_]+ 20 ' <<<"$os_list")" -eq "$os_want" ]] || {
        echo "[self-test] sdb-os has $os_want proofs, its bar lists: $os_list" >&2; exit 1; }
    if grep -q '_proof_' < <(printf '%s\n' "${bar_tests[@]}"); then
        echo "[self-test] the SQL bar lists an sdb-os proof" >&2; exit 1
    fi
    os_run="$(os_proofs() { echo "os $1"; }
        nice() { shift 2; echo "$@"; }
        SDB_CAMPAIGN=sdb-os run_one a; SDB_CAMPAIGN=sdb-sql run_one b)"
    [[ "$os_run" == $'os a\ncargo test --lib pipeline::tests::b -- --exact --nocapture' ]] || {
        echo "[self-test] a proof went to the wrong runner: $os_run" >&2; exit 1; }
    echo "[self-test] sdb-os's bar runs its own $os_want proofs"

    dir="$(mktemp -d)"
    trap 'rm -rf "$dir"' EXIT
    mkdir "$dir/lanes"
    lanes_self_test "$dir/lanes"
    record="$dir/fixture.flake.txt"
    tests=(alpha beta)
    : > "$record"
    for _ in $(seq 1 20); do
        echo "TEST alpha PASS 1 2026-10-23T00:00:00Z" >> "$record"
        echo "TEST beta PASS 1 2026-10-23T00:00:00Z" >> "$record"
    done
    summary "$record" "${tests[@]}" > "$dir/pass.txt" || true
    grep -q 'RESULT: PASS' "$dir/pass.txt" || { cat "$dir/pass.txt"; exit 1; }

    record="$dir/progress.flake.txt"
    : > "$record"
    for _ in $(seq 1 3); do echo "TEST alpha PASS 1 2026-10-23T00:00:00Z" >> "$record"; done
    for _ in $(seq 1 2); do echo "TEST beta PASS 1 2026-10-23T00:00:00Z" >> "$record"; done
    summary "$record" "${tests[@]}" > "$dir/progress.txt" || true
    grep -q 'RESULT: IN PROGRESS (min runs 2/20)' "$dir/progress.txt" || {
        cat "$dir/progress.txt"; exit 1;
    }

    record="$dir/fail.flake.txt"
    : > "$record"
    echo "TEST alpha PASS 1 2026-10-23T00:00:00Z" >> "$record"
    echo "TEST beta FAIL 1 2026-10-23T00:00:00Z" >> "$record"
    summary "$record" "${tests[@]}" > "$dir/fail.txt" || true
    grep -q 'RESULT: FAIL (beta)' "$dir/fail.txt" || { cat "$dir/fail.txt"; exit 1; }

    # R28 F3: --only's summary still covers all proofs.
    record="$dir/only.flake.txt"
    : > "$record"
    for _ in $(seq 1 3); do echo "TEST alpha PASS 1 2026-10-23T00:00:00Z" >> "$record"; done
    summary "$record" "${tests[@]}" > "$dir/only.txt" || true
    grep -q 'RESULT: IN PROGRESS' "$dir/only.txt" || { cat "$dir/only.txt"; exit 1; }
    if grep -q 'RESULT: PASS' "$dir/only.txt"; then
        echo "--only summary must not claim PASS while beta has no runs"
        exit 1
    fi

    # R61 F4: a failure that passes its rerun is cured, and the rerun does
    # not count toward the 20 first runs.
    record="$dir/cured.flake.txt"
    : > "$record"
    for _ in $(seq 1 20); do echo "TEST alpha PASS 1 2026-10-23T00:00:00Z" >> "$record"; done
    for _ in $(seq 1 19); do echo "TEST beta PASS 1 2026-10-23T00:00:00Z" >> "$record"; done
    echo "TEST beta FAIL 1 2026-10-23T00:00:00Z" >> "$record"
    echo "TEST beta RERUN PASS 1 2026-10-23T00:00:00Z" >> "$record"
    summary "$record" "${tests[@]}" > "$dir/cured.txt" || true
    grep -q 'RESULT: PASS (cured: beta)' "$dir/cured.txt" || {
        cat "$dir/cured.txt"; exit 1;
    }
    grep -q '19/20 beta cured=1' "$dir/cured.txt" || {
        echo "a rerun counted toward the 20"; cat "$dir/cured.txt"; exit 1;
    }

    # R61 F4: a failed rerun fails the bar.
    record="$dir/rerun-fail.flake.txt"
    : > "$record"
    for _ in $(seq 1 20); do echo "TEST alpha PASS 1 2026-10-23T00:00:00Z" >> "$record"; done
    for _ in $(seq 1 19); do echo "TEST beta PASS 1 2026-10-23T00:00:00Z" >> "$record"; done
    echo "TEST beta FAIL 1 2026-10-23T00:00:00Z" >> "$record"
    echo "TEST beta RERUN FAIL 1 2026-10-23T00:00:00Z" >> "$record"
    summary "$record" "${tests[@]}" > "$dir/rerun-fail.txt" || true
    grep -q 'RESULT: FAIL (beta)' "$dir/rerun-fail.txt" || {
        cat "$dir/rerun-fail.txt"; exit 1;
    }

    # R61 F4: two cures on one proof fail the bar.
    record="$dir/two-cured.flake.txt"
    : > "$record"
    for _ in $(seq 1 20); do echo "TEST alpha PASS 1 2026-10-23T00:00:00Z" >> "$record"; done
    for _ in $(seq 1 18); do echo "TEST beta PASS 1 2026-10-23T00:00:00Z" >> "$record"; done
    for _ in $(seq 1 2); do
        echo "TEST beta FAIL 1 2026-10-23T00:00:00Z" >> "$record"
        echo "TEST beta RERUN PASS 1 2026-10-23T00:00:00Z" >> "$record"
    done
    summary "$record" "${tests[@]}" > "$dir/two-cured.txt" || true
    grep -q 'RESULT: FAIL (beta)' "$dir/two-cured.txt" || {
        cat "$dir/two-cured.txt"; exit 1;
    }

    # R61 F4: three cures across the bar fail the bar.
    record="$dir/three-cured.flake.txt"
    : > "$record"
    for t in alpha beta gamma; do
        for _ in $(seq 1 19); do echo "TEST $t PASS 1 2026-10-23T00:00:00Z" >> "$record"; done
        echo "TEST $t FAIL 1 2026-10-23T00:00:00Z" >> "$record"
        echo "TEST $t RERUN PASS 1 2026-10-23T00:00:00Z" >> "$record"
    done
    summary "$record" alpha beta gamma > "$dir/three-cured.txt" || true
    grep -q 'RESULT: FAIL (too many cured)' "$dir/three-cured.txt" || {
        cat "$dir/three-cured.txt"; exit 1;
    }

    # R61 F4: run_chunk records the rerun of the proof that failed, and a
    # cured failure leaves the exit state clear.
    log="$dir/rerun.log"
    failed=0
    calls=0
    run_one() {
        if [[ "$1" != "flaky" ]]; then
            echo 'test result: ok. 1 passed; 0 failed'
            return 0
        fi
        calls=$((calls + 1))
        if [[ "$calls" -gt 1 ]]; then
            echo 'test result: ok. 1 passed; 0 failed'
            return 0
        fi
        echo 'test result: FAILED. 0 passed; 1 failed'
        return 1
    }
    record="$dir/rerun.flake.txt"
    : > "$record"
    run_chunk "$record" 20 flaky
    grep -q 'TEST flaky FAIL' "$record" || { cat "$record"; exit 1; }
    grep -q 'TEST flaky RERUN PASS' "$record" || { cat "$record"; exit 1; }
    summary "$record" flaky > "$dir/rerun-cured.txt" || true
    grep -q 'RESULT: PASS (cured: flaky)' "$dir/rerun-cured.txt" || {
        cat "$dir/rerun-cured.txt"; exit 1;
    }
    [[ "$failed" -eq 0 ]] || { echo "a cured failure set the exit state"; exit 1; }

    # R62 F4: exit 127 is a harness failure; the chunk stops and the
    # summary says so.
    log="$dir/harness.log"
    failed=0
    run_one() { echo 'nice: cargo: No such file or directory' >&2; return 127; }
    record="$dir/harness127.flake.txt"
    : > "$record"
    if run_chunk "$record" 1 alpha beta; then
        echo "a harness failure did not stop the chunk"; exit 1
    fi
    grep -q '^HARNESS alpha exit 127$' "$record" || { cat "$record"; exit 1; }
    if grep -q '^TEST beta' "$record"; then
        echo "the chunk continued after a harness failure"; exit 1
    fi
    [[ "$failed" -eq 1 ]] || { echo "a harness failure did not set the exit state"; exit 1; }
    summary "$record" alpha beta > "$dir/harness127.txt" || true
    grep -q 'RESULT: FAIL (harness: alpha: exit 127)' "$dir/harness127.txt" || {
        cat "$dir/harness127.txt"; exit 1;
    }
    echo "[self-test] exit 127 stops the bar"

    # R62 F4: a filter that matched no test is a harness failure too, even
    # though cargo exits 0.
    log="$dir/harness0.log"
    failed=0
    run_one() {
        echo 'running 0 tests'
        echo 'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out'
        return 0
    }
    record="$dir/harness0.flake.txt"
    : > "$record"
    if run_chunk "$record" 1 alpha beta; then
        echo "a 0-test filter did not stop the chunk"; exit 1
    fi
    grep -q '^HARNESS alpha filter matched 0 tests$' "$record" || { cat "$record"; exit 1; }
    if grep -q '^TEST beta' "$record"; then
        echo "the chunk continued after a 0-test filter"; exit 1
    fi
    summary "$record" alpha beta > "$dir/harness0.txt" || true
    grep -q 'RESULT: FAIL (harness: alpha: filter matched 0 tests)' "$dir/harness0.txt" || {
        cat "$dir/harness0.txt"; exit 1;
    }
    echo "[self-test] a 0-test filter stops the bar"

    # R63 F4: a proof's own target. r45_f1 is 5, the rest 20.
    record="$dir/targets.flake.txt"
    : > "$record"
    for _ in $(seq 1 5); do
        echo "TEST r45_f1_reference_scores_one PASS 1 2026-10-23T00:00:00Z" >> "$record"
    done
    for _ in $(seq 1 20); do
        echo "TEST alpha PASS 1 2026-10-23T00:00:00Z" >> "$record"
    done
    summary "$record" r45_f1_reference_scores_one alpha > "$dir/targets-pass.txt" || true
    grep -q 'RESULT: PASS' "$dir/targets-pass.txt" || {
        cat "$dir/targets-pass.txt"; exit 1;
    }

    record="$dir/targets4.flake.txt"
    : > "$record"
    for _ in $(seq 1 4); do
        echo "TEST r45_f1_reference_scores_one PASS 1 2026-10-23T00:00:00Z" >> "$record"
    done
    for _ in $(seq 1 20); do
        echo "TEST alpha PASS 1 2026-10-23T00:00:00Z" >> "$record"
    done
    summary "$record" r45_f1_reference_scores_one alpha > "$dir/targets4.txt" || true
    grep -q 'RESULT: IN PROGRESS (min runs 4/5)' "$dir/targets4.txt" || {
        cat "$dir/targets4.txt"; exit 1;
    }

    log="$dir/target.log"
    failed=0
    run_one() {
        echo 'test result: ok. 1 passed; 0 failed'
        return 0
    }
    record="$dir/target-run.flake.txt"
    : > "$record"
    run_chunk "$record" 10 r45_f1_reference_scores_one
    [[ "$(runs_for r45_f1_reference_scores_one "$record")" -eq 5 ]] || {
        echo "run_chunk did not stop at the 5-run target"; cat "$record"; exit 1;
    }
    echo "[self-test] per-proof targets stop at 5 and keep PASS/IN PROGRESS"

    # R28 F3: a failing proof is recorded and the rest of the chunk runs.
    log="$dir/fake.log"
    failed=0
    run_one() {
        if [[ "$1" == "fail" ]]; then
            echo 'test result: FAILED. 0 passed; 1 failed'
            return 1
        fi
        echo 'test result: ok. 1 passed; 0 failed'
        return 0
    }
    record="$dir/chunk.flake.txt"
    : > "$record"
    run_chunk "$record" 1 alpha fail beta
    grep -q 'TEST alpha PASS' "$record" || { cat "$record"; exit 1; }
    grep -q 'TEST fail FAIL' "$record" || { cat "$record"; exit 1; }
    grep -q 'TEST beta PASS' "$record" || { cat "$record"; exit 1; }
    grep -q 'TEST fail FAIL .*log=' "$record" || { cat "$record"; exit 1; }
    ls "$dir"/chunk.flake-fail-*.log >/dev/null 2>&1 || {
        echo "the failed run did not leave its full output file"
        exit 1
    }
    [[ "$failed" -eq 1 ]] || { echo "the fixture failure did not set the exit state"; exit 1; }
    summary "$record" alpha fail beta > "$dir/chunk-summary.txt" || true
    for t in alpha fail beta; do
        grep -q " $t" "$dir/chunk-summary.txt" || { cat "$dir/chunk-summary.txt"; exit 1; }
    done

    # R28 F2: Cargo.lock is in the shared list and moves the content key.
    # R68 F1: it is a grader path, so it moves both keys.
    if ! printf '%s\n' "${graded_paths[@]}" | grep -qx 'Cargo.lock'; then
        echo "graded-paths.txt is missing Cargo.lock"
        exit 1
    fi
    if ! printf '%s\n' "${grader_paths[@]}" | grep -qx 'Cargo.lock'; then
        echo "Cargo.lock is not a grader path"
        exit 1
    fi

    # R27-3: a docs-only commit keeps the content key; a graded edit moves it.
    # R68 F1: a plumbing edit keeps the grader key and moves the full key;
    # a grader edit moves both.
    repo="$dir/repo"
    mkdir -p "$repo/src/cost" "$repo/src/verifier" "$repo/docs" "$repo/scripts"
    echo "pub fn prompt() {}" > "$repo/src/config.rs"
    cp scripts/graded-paths.txt "$repo/scripts/graded-paths.txt"
    git -C "$repo" init -q
    git -C "$repo" config user.email flake@example.com
    git -C "$repo" config user.name flake
    echo "pub const X: u32 = 1;" > "$repo/src/scoring.rs"
    echo "pub const P: u32 = 1;" > "$repo/src/cost/x.rs"
    echo "pub fn v() {}" > "$repo/src/verifier/x.rs"
    echo "version = 1" > "$repo/Cargo.lock"
    echo "one" > "$repo/docs/readme.md"
    git -C "$repo" add -A
    git -C "$repo" commit -qm one
    key1=$(flake_key "$repo" HEAD)
    gkey1=$(grader_key "$repo" HEAD)
    # R52 F4: --key prints the same key as the record header.
    bar_abs="$PWD/scripts/flake-bar.sh"
    got_key="$(cd "$repo" && "$bar_abs" --key)"
    [[ "$got_key" == "$key1" ]] || {
        echo "--key printed $got_key, expected $key1"; exit 1;
    }
    got_grader="$(cd "$repo" && "$bar_abs" --grader-key)"
    [[ "$got_grader" == "$gkey1" ]] || {
        echo "--grader-key printed $got_grader, expected $gkey1"; exit 1;
    }
    # R142 C1: each campaign has its own keys. A new sdb-os file moves the
    # sdb-os keys and neither sdb-sql key, and the other way round.
    campaign_keys() {
        ( cd "$repo" && SDB_CAMPAIGN="$1" "$bar_abs" --key \
            && SDB_CAMPAIGN="$1" "$bar_abs" --grader-key ) | paste -sd' ' -
    }
    cp scripts/graded-paths-os.txt "$repo/scripts/graded-paths-os.txt"
    mkdir -p "$repo/campaigns/sdb-sql" "$repo/campaigns/sdb-os" "$repo/src/os"
    echo one > "$repo/campaigns/sdb-sql/a.md"
    git -C "$repo" add -A && git -C "$repo" commit -qm campaigns
    sql_a="$(campaign_keys sdb-sql)"; os_a="$(campaign_keys sdb-os)"
    [[ "$sql_a" == "$( (cd "$repo" && "$bar_abs" --key && "$bar_abs" --grader-key) | paste -sd' ' -)" ]] || {
        echo "sdb-sql is not the default campaign"; exit 1; }
    for f in campaigns/sdb-os/a.md src/os/x.rs; do
        echo one > "$repo/$f"
        git -C "$repo" add -A && git -C "$repo" commit -qm os-edit
        [[ "$(campaign_keys sdb-sql)" == "$sql_a" ]] || {
            echo "an sdb-os file ($f) moved an sdb-sql key"; exit 1; }
        os_b="$(campaign_keys sdb-os)"
        [[ "${os_b% *}" != "${os_a% *}" && "${os_b#* }" != "${os_a#* }" ]] || {
            echo "an sdb-os file ($f) kept an sdb-os key"; exit 1; }
        os_a="$os_b"
    done
    echo two > "$repo/campaigns/sdb-sql/a.md"
    git -C "$repo" add -A && git -C "$repo" commit -qm sql-edit
    [[ "$(campaign_keys sdb-os)" == "$os_a" ]] || {
        echo "an sdb-sql ticket moved an sdb-os key"; exit 1; }
    [[ "$(campaign_keys sdb-sql)" != "$sql_a" ]] || {
        echo "an sdb-sql ticket kept the sdb-sql keys"; exit 1; }
    if (cd "$repo" && SDB_CAMPAIGN=nope "$bar_abs" --key >/dev/null 2>&1); then
        echo "an unknown campaign got a key"; exit 1
    fi
    key1=$(flake_key "$repo" HEAD)
    gkey1=$(grader_key "$repo" HEAD)
    echo "two" > "$repo/docs/readme.md"
    git -C "$repo" add -A
    git -C "$repo" commit -qm two
    key2=$(flake_key "$repo" HEAD)
    gkey2=$(grader_key "$repo" HEAD)
    [[ "$key1" == "$key2" ]] || { echo "doc-only commit changed the key"; exit 1; }
    [[ "$gkey1" == "$gkey2" ]] || { echo "doc-only commit changed the grader key"; exit 1; }
    echo "pub const P: u32 = 2;" > "$repo/src/cost/x.rs"
    git -C "$repo" add -A
    git -C "$repo" commit -qm plumbing-edit
    key2b=$(flake_key "$repo" HEAD)
    gkey2b=$(grader_key "$repo" HEAD)
    [[ "$key2" != "$key2b" ]] || { echo "a plumbing edit kept the full key"; exit 1; }
    [[ "$gkey2" == "$gkey2b" ]] || { echo "a plumbing edit moved the grader key"; exit 1; }
    echo "version = 2" > "$repo/Cargo.lock"
    git -C "$repo" add -A
    git -C "$repo" commit -qm three
    key3=$(flake_key "$repo" HEAD)
    gkey3=$(grader_key "$repo" HEAD)
    [[ "$key2b" != "$key3" ]] || { echo "Cargo.lock edit kept the key"; exit 1; }
    [[ "$gkey2b" != "$gkey3" ]] || { echo "Cargo.lock edit kept the grader key"; exit 1; }
    echo "pub const X: u32 = 2;" > "$repo/src/scoring.rs"
    git -C "$repo" add -A
    git -C "$repo" commit -qm four
    key4=$(flake_key "$repo" HEAD)
    gkey4=$(grader_key "$repo" HEAD)
    [[ "$key3" != "$key4" ]] || { echo "graded edit kept the key"; exit 1; }
    [[ "$gkey3" != "$gkey4" ]] || { echo "graded edit kept the grader key"; exit 1; }
    mkdir -p "$repo/src/verifier/x"
    echo "test" > "$repo/src/verifier/x/tests.rs"
    git -C "$repo" add -A
    git -C "$repo" commit -qm tests-rs
    key5=$(flake_key "$repo" HEAD)
    gkey5=$(grader_key "$repo" HEAD)
    [[ "$key4" == "$key5" ]] || { echo "tests.rs moved the key"; exit 1; }
    [[ "$gkey4" == "$gkey5" ]] || { echo "tests.rs moved the grader key"; exit 1; }
    mkdir -p "$repo/src/pipeline"
    echo "proof" > "$repo/src/pipeline/tests.rs"
    git -C "$repo" add -A
    git -C "$repo" commit -qm pipeline-tests
    key6=$(flake_key "$repo" HEAD)
    gkey6=$(grader_key "$repo" HEAD)
    [[ "$key5" != "$key6" ]] || { echo "pipeline/tests.rs kept the key"; exit 1; }
    [[ "$gkey5" != "$gkey6" ]] || { echo "pipeline/tests.rs kept the grader key"; exit 1; }
    echo "pub fn y() {}" > "$repo/src/verifier/x.rs"
    git -C "$repo" add -A
    git -C "$repo" commit -qm verifier-edit
    key7=$(flake_key "$repo" HEAD)
    gkey7=$(grader_key "$repo" HEAD)
    [[ "$key6" != "$key7" ]] || { echo "production edit kept the key"; exit 1; }
    [[ "$gkey6" != "$gkey7" ]] || { echo "production edit kept the grader key"; exit 1; }
    echo "pub fn prompt() { let _ = 2; }" > "$repo/src/config.rs"
    git -C "$repo" add -A
    git -C "$repo" commit -qm config-edit
    key8=$(flake_key "$repo" HEAD)
    gkey8=$(grader_key "$repo" HEAD)
    [[ "$key7" != "$key8" ]] || { echo "src/config.rs edit kept the key"; exit 1; }
    [[ "$gkey7" != "$gkey8" ]] || { echo "src/config.rs edit kept the grader key"; exit 1; }
    # R48-5: the bar's lock holder blocks the probe, and releases on exit.
    lock="$dir/long-test.lock"
    (
        . scripts/long-test-lock.sh
        SDB_LONG_TEST_LOCK="$lock" hold_long_test_lock
        sleep 5
    ) &
    holder=$!
    sleep 0.2
    if ! SDB_LONG_TEST_LOCK="$lock" long_test_lock_busy; then
        echo "a running bar's long-test lock was not seen"
        kill "$holder" 2>/dev/null || true
        exit 1
    fi
    kill "$holder" 2>/dev/null || true
    wait "$holder" 2>/dev/null || true
    if SDB_LONG_TEST_LOCK="$lock" long_test_lock_busy; then
        echo "the released long-test lock is still held"
        exit 1
    fi

    hrc=0
    hout="$("$BAR_ROOT/scripts/flake-bar.sh" --harness omp 2>&1)" || hrc=$?
    [[ "$hrc" -eq 2 ]] || {
        echo "[self-test] --harness omp exited $hrc, want 2: $hout" >&2; exit 1; }
    grep -q 'omp was retired (round 124)' <<<"$hout" || {
        echo "[self-test] the --harness omp refusal did not name the retirement: $hout" >&2; exit 1; }
    [[ "$(grep -c . <<<"$hout")" -eq 1 ]] || {
        echo "[self-test] the --harness omp refusal was not one line: $hout" >&2; exit 1; }
    hrc=0
    hout="$(SDB_FLAKE_HARNESS=omp "$BAR_ROOT/scripts/flake-bar.sh" --key 2>&1)" || hrc=$?
    [[ "$hrc" -eq 2 ]] || {
        echo "[self-test] SDB_FLAKE_HARNESS=omp exited $hrc, want 2: $hout" >&2; exit 1; }
    grep -q 'omp was retired (round 124)' <<<"$hout" || {
        echo "[self-test] the env omp refusal did not name the retirement: $hout" >&2; exit 1; }
    echo "[self-test] --harness omp and SDB_FLAKE_HARNESS=omp refused with the retirement line"

    echo "RESULT: PASS (self-test, key=$key1)"
    exit 0
fi

# A dirty tree makes a commit-keyed record meaningless, as with gate.sh.
if [[ -n "$(git status --porcelain --untracked-files=no)" ]]; then
    echo "[flake] FATAL: uncommitted changes; commit first" >&2
    exit 1
fi

# R48-5: bar runs are long tests; hold the shared lock for the whole run.
. "$BAR_ROOT/scripts/long-test-lock.sh"
hold_long_test_lock

mapfile -t all_tests < <(tests_from_source)
[[ ${#all_tests[@]} -gt 0 ]] || { echo "[flake] no live proofs found" >&2; exit 1; }
summary_tests=("${all_tests[@]}")
run_tests=("${all_tests[@]}")
if [[ -n "$only" ]]; then
    match=0
    for t in "${all_tests[@]}"; do [[ "$t" == "$only" ]] && match=1; done
    [[ "$match" -eq 1 ]] || { echo "[flake] unknown test: $only" >&2; exit 1; }
    run_tests=("$only")
fi

commit="$(git rev-parse --short=12 HEAD)"
full_key="$(flake_key "$(git rev-parse --show-toplevel)" HEAD)"
key="$(grader_key "$(git rev-parse --show-toplevel)" HEAD)"
dir="$(git rev-parse --path-format=absolute --git-common-dir)/sdb-gates"
mkdir -p "$dir"
load_suffix=""
[[ "$load" -gt 0 ]] && load_suffix="-load$load"
record="$dir/flake-$key$load_suffix.txt"
if [[ ! -f "$record" ]]; then
    {
        echo "commit:  $(git rev-parse HEAD)"
        echo "campaign: ${SDB_CAMPAIGN:-sdb-sql}"
        echo "key:     flake-$key$load_suffix"
        echo "full:    flake-$full_key"
        echo "load:    $load"
        echo "branch:  $(git rev-parse --abbrev-ref HEAD)"
        echo "subject: $(git log -1 --format=%s)"
        echo "started: $(date -u +%FT%TZ)"
    } > "$record"
else
    echo "resumed: $(date -u +%FT%TZ) commit $commit (passes requested: $passes)" >> "$record"
fi
# R91 B2: pin the targets once, at start; a resume reads them back.
bar_write_targets "$record" "$(git rev-parse --show-toplevel)" "${all_tests[@]}"
log="$(mktemp)"
load_key=""
cleanup() {
    if [[ -n "$load_key" ]]; then
        scripts/flake-load.sh stop "$load_key" || true
    fi
    rm -f "$log"
}
trap cleanup EXIT INT TERM
if [[ "$load" -gt 0 ]]; then
    load_key="bar-$key-$$"
    scripts/flake-load.sh start "$load" "$load_key"
fi

failed=0
if [[ "$lanes" -gt 1 ]]; then
    run_lanes "$record" "$passes" "${run_tests[@]}" || failed=1
else
    run_chunk "$record" "$passes" "${run_tests[@]}"
fi

{
    echo "finished: $(date -u +%FT%TZ)"
    summary "$record" "${summary_tests[@]}" || true
} >> "$record"
tail -n 80 "$record"
echo "[flake] record: $record"
[[ "$failed" -eq 0 ]] || exit 1
