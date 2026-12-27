#!/usr/bin/env bash
# R103 E2: regrade saved careers on the current code.
#
# Usage: scripts/regrade.sh <campaign id...> [--runs-dir DIR] [--twice]
#        [--same-seed] [--worker N] [--bin PATH] [--keep]
#        scripts/regrade.sh <campaign id> --ticket N [--worker N]
#        scripts/regrade.sh --self-test
#
# Each campaign id names a phase cell of a finished career. The script
# takes the career's phase cells, seeds the phase's saved workspace (with
# .git, for ticket 15) into an eval-only campaign run, and compares every
# ticket's verdict with the recorded one. A changed verdict exits 1 and
# names the ticket and its repro. --twice repeats the regrade and checks
# the two passes agree; --same-seed reuses the recorded campaign id as
# the stage run id base, so the pass is a replay (identical statements)
# rather than a retest. Catch-ups recorded in the saved cell are replayed
# even when they passed. The replay seed is the recorded stage run id; the
# pipeline's repair-round seeds (`_repairN`) are not replayed because an
# eval-only regrade has no agent repair rounds. Every ticket is graded
# against the saved cell's end-of-phase workspace; only the last ticket was
# originally graded on the code it ran with.
#
# --ticket N (R147 Z3, R104-3) grades one ticket on the code its last failed
# full attempt was graded on (the commit in its record), with the tickets
# passed before it, on the store the phase started from, with new random
# statements. It prints `TICKET N pass|fail` and exits 0 or 1.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
exec python3 - "$ROOT" "$@" <<'PY'
import fcntl
import json
import os
import shutil
import subprocess
import sys
import tempfile

ROOT = sys.argv[1]
args = sys.argv[2:]
ids = []
runs_dir = os.path.join(ROOT, "runs")
twice = False
same_seed = False
worker = 8
bin_path = os.environ.get("SDB_REGRADE_BIN", os.path.join(ROOT, "target", "release", "subdollarbench"))
keep = False
work_dir = os.environ.get("SDB_REGRADE_WORK_DIR", "/var/tmp/sdb-regrade")
do_self_test = False
ticket = None
i = 0
while i < len(args):
    a = args[i]

    def value(option):
        # R107 T3: a trailing flag without a value is a usage error (2),
        # not a traceback.
        if i + 1 >= len(args):
            print(f"[regrade] {option} needs a value", file=sys.stderr)
            raise SystemExit(2)
        return args[i + 1]

    if a == "--runs-dir":
        runs_dir = value(a); i += 2
    elif a == "--twice":
        twice = True; i += 1
    elif a == "--same-seed":
        same_seed = True; i += 1
    elif a == "--worker":
        worker = int(value(a)); i += 2
    elif a == "--ticket":
        ticket = int(value(a)); i += 2
    elif a == "--bin":
        bin_path = value(a); i += 2
    elif a == "--keep":
        keep = True; i += 1
    elif a == "--work-dir":
        work_dir = value(a); i += 2
    elif a == "--self-test":
        do_self_test = True; i += 1
    elif a.startswith("--"):
        print(f"[regrade] unknown argument: {a}", file=sys.stderr)
        raise SystemExit(2)
    else:
        ids.append(a); i += 1


def load(path):
    try:
        return json.load(open(path))
    except Exception:
        return None


def share_grading_lock(trial_runs):
    """R147: a trial has its own runs folder, and the grader's lock lives in
    that folder, so trials graded beside each other (and beside a paid cell)
    and shared the grading cores. Point the trial at the host's one lock."""
    os.makedirs(trial_runs, exist_ok=True)
    os.symlink(os.path.join(os.path.realpath(runs_dir), ".grading.lock"),
               os.path.join(trial_runs, ".grading.lock"))


def state_dir_problem(d):
    """R107 T3: a set state dir without its ladder_state.json is an error
    naming it; no prior state is the variable being unset, not a silent
    fallback."""
    if d and not os.path.isfile(os.path.join(d, "ladder_state.json")):
        return f"SDB_REGRADE_STATE_DIR {d} has no ladder_state.json"
    return None


def exit_code(diffs):
    return 1 if diffs else 0


def last_by_id(stages):
    out = {}
    for st in stages or []:
        out[st.get("id")] = st
    return out


def git_tree(workspace, commit):
    try:
        out = subprocess.check_output(
            ["git", "-C", workspace, "rev-parse", commit + "^{tree}"],
            text=True, stderr=subprocess.DEVNULL)
        return out.strip()
    except Exception:
        return None


def not_comparable_catch_ups(workspace, stages):
    """R104-2: a catch-up's code is not the end-of-phase code; compare
    the commit tree with the workspace HEAD tree. A different (or
    unknown) tree is not comparable."""
    head = git_tree(workspace, "HEAD")
    out = {}
    for st in stages or []:
        if (st.get("status") or "") != "catch-up":
            continue
        commit = st.get("git_commit")
        tree = git_tree(workspace, commit) if commit else None
        if tree is None or head is None or tree != head:
            out[st.get("id")] = commit or "(unknown)"
    return out


def compare_stages(saved, regraded, skip=()):
    a = last_by_id(saved)
    b = last_by_id(regraded)
    diffs = []
    skip = set(skip)
    for sid in sorted(a, key=lambda x: (x is None, x)):
        if sid in skip:
            continue
        old = a[sid]
        new = b.get(sid)
        if new is None:
            diffs.append({
                "ticket": sid,
                "title": old.get("title") or "",
                "recorded": bool(old.get("passed")),
                "regraded": None,
                "repro": "(ticket not graded by the regrade)",
            })
            continue
        if bool(old.get("passed")) != bool(new.get("passed")):
            f = new.get("failure") or old.get("failure") or {}
            repro = f.get("detail") or f.get("line") or "(no repro recorded)"
            diffs.append({
                "ticket": sid,
                "title": old.get("title") or "",
                "recorded": bool(old.get("passed")),
                "regraded": bool(new.get("passed")),
                "repro": repro.strip().replace("\n", " ")[:300],
            })
    return diffs


def catch_up_ids(rollup):
    """The saved cell's catch-up tickets, deduped, in record order."""
    out = []
    for st in rollup.get("stages") or []:
        if (st.get("status") or "").lower() != "catch-up":
            continue
        sid = st.get("id")
        if sid is not None and sid not in out:
            out.append(sid)
    return out


def seed_diffs(saved, regraded):
    """R104 F4: a same-seed pass must reuse each stage's recorded run id."""
    a = last_by_id(saved)
    b = last_by_id(regraded)
    out = []
    for sid in sorted(a, key=lambda x: (x is None, x)):
        old = a[sid] or {}
        new = b.get(sid)
        if not new:
            # compare_stages already reports the missing ticket.
            continue
        if (old.get("status") or "") == "skipped" or (new.get("status") or "") == "skipped":
            continue
        old_run = old.get("run_id")
        # The new run id names its own sandbox; the recorded run id lives
        # in seed_run_id now, so the two can stay separate.
        new_seed = new.get("seed_run_id")
        if old_run and not new_seed:
            out.append({
                "ticket": sid,
                "title": old.get("title") or "",
                "recorded": bool(old.get("passed")),
                "regraded": bool(new.get("passed")),
                "repro": "same-seed run id %s was not recorded" % old_run,
            })
        elif old_run and new_seed and old_run != new_seed:
            out.append({
                "ticket": sid,
                "title": old.get("title") or "",
                "recorded": bool(old.get("passed")),
                "regraded": bool(new.get("passed")),
                "repro": "same-seed run id %s -> %s" % (old_run, new_seed),
            })
    return out


def ticket_record(rollup, sid):
    """The index of the ticket's last failed attempt at the full version (a
    catch-up counts), or None."""
    found = None
    for n, st in enumerate(rollup.get("stages") or []):
        if (st.get("id") == sid and not st.get("passed") and st.get("git_commit")
                and st.get("variant") == "full"):
            found = n
    return found


def state_before(prior, stages, liters):
    """The ladder state before `stages[-1] + 1`: the previous phase's state
    plus the outcome of each attempt recorded since."""
    prior = prior or {}
    outcomes = {str(k): v for k, v in (prior.get("outcomes") or {}).items()}
    lite = {str(k): v for k, v in (prior.get("liters") or {}).items()}
    for st in stages:
        sid = str(st.get("id"))
        status = (st.get("status") or "").lower()
        if st.get("passed"):
            short = st.get("variant") == "lite" or status == "catch-up"
            outcomes[sid] = "lite" if short else "full"
            if st.get("variant") == "lite" and sid in liters:
                lite[sid] = liters[sid]
        elif status == "skipped":
            outcomes[sid] = "skipped"
        else:
            outcomes[sid] = "failed"
    passed = sorted(int(k) for k, v in outcomes.items() if v in ("full", "lite"))
    return {"outcomes": outcomes, "passed": passed, "liters": lite,
            "best": {k: int(k) in passed for k in outcomes},
            "dirty": False, "last_green": None}


def lone_phase(ids, sid):
    """A partition of the ladder with `sid` alone in one phase, and that
    phase's id."""
    parts = [[i for i in ids if i < sid], [sid], [i for i in ids if i > sid]]
    parts = [p for p in parts if p]
    return ([{"id": n + 1, "title": f"part {n + 1}", "stages": p}
             for n, p in enumerate(parts)], parts.index([sid]) + 1)


def regrade_ticket(cell_dir, sid):
    """Grade one ticket on its own commit; returns its new record."""
    rollup = load(os.path.join(cell_dir, "campaign.json"))
    if not rollup:
        raise RuntimeError(f"{cell_dir}: no campaign.json")
    at = ticket_record(rollup, sid)
    if at is None:
        raise RuntimeError(f"{cell_dir}: ticket {sid} has no failed full attempt")
    rec = rollup["stages"][at]
    catch_up = (rec.get("status") or "") == "catch-up"
    cells = career_cells(cell_dir, rollup)
    here = [os.path.basename(c) for c in cells].index(os.path.basename(cell_dir))
    before = cells[here - 1] if here > 0 else None
    prior = load(os.path.join(before, "ladder_state.json")) if before else None
    own = load(os.path.join(cell_dir, "ladder_state.json")) or {}
    state = state_before(prior, rollup["stages"][:at],
                         {str(k): v for k, v in (own.get("liters") or {}).items()})
    tmp = tempfile.mkdtemp(prefix=f"sdb-regrade-t{sid}-", dir=work_dir)
    try:
        # A repository root whose campaign holds this ticket alone in its phase.
        home = os.path.join(tmp, "home")
        spec_dir = os.path.join(home, "campaigns", "sdb-sql")
        os.makedirs(spec_dir)
        for n in os.listdir(ROOT):
            if n not in ("campaigns", "runs", ".git"):
                os.symlink(os.path.join(ROOT, n), os.path.join(home, n))
        src = os.path.join(ROOT, "campaigns", "sdb-sql")
        for n in os.listdir(src):
            if n != "campaign.json":
                os.symlink(os.path.join(src, n), os.path.join(spec_dir, n))
        spec = load(os.path.join(src, "campaign.json"))
        ids = [s["id"] for s in spec["stages"]]
        # A catch-up is replayed before the phase; the last ticket stands in
        # for the phase and is skipped or graded after it.
        spec["phases"], phase = lone_phase(ids, ids[-1] if catch_up else sid)
        json.dump(spec, open(os.path.join(spec_dir, "campaign.json"), "w"))
        # The cell as it was when the ticket was graded.
        cell = os.path.join(tmp, "cell")
        os.makedirs(cell)
        ws = os.path.join(cell, "workspace")
        shutil.copytree(os.path.join(cell_dir, "workspace"), ws, symlinks=True,
                        ignore=lambda d, names: {"target", "data"} & set(names))
        subprocess.run(["git", "-C", ws, "checkout", "-q", "-f", "-B", "regrade",
                        rec["git_commit"]], check=True)
        # An eval-only run does not compile; do it as the harness does
        # (`run_workspace_command_capped` and `build_rust_candidate`,
        # src/sandbox/docker.rs).
        build = subprocess.run(
            ["timeout", "-k", "5", "310", "docker", "run", "--rm", "--network", "none",
             "--memory=2g", "--cpus=2.0", "--pids-limit=256", "--cap-drop", "ALL",
             "--security-opt", "no-new-privileges", "-v", f"{ws}:/workspace",
             "-w", "/workspace", "subdollar-sandbox", "bash", "-c",
             "cargo build --release --offline --locked 2>&1"],
            capture_output=True, text=True)
        if build.returncode != 0:
            raise RuntimeError(f"{cell_dir}: ticket {sid}'s code does not build:\n"
                               + "\n".join(build.stdout.splitlines()[-8:]))
        json.dump(state, open(os.path.join(cell, "ladder_state.json"), "w"))
        json.dump({**rollup, "phase": phase, "stages": rollup["stages"][:at]},
                  open(os.path.join(cell, "campaign.json"), "w"))
        runs = os.path.join(tmp, "runs")
        os.makedirs(runs)
        share_grading_lock(runs)
        env = {**os.environ, "SDB_HOME": home, "SDB_RUNS_DIR": runs,
               "SDB_CAMPAIGN_TEST_WORKER_MAX": "99",
               "SDB_REGRADE_STATE_DIR": cell,
               "SDB_REGRADE_STORE_DIR": before or os.path.join(tmp, "no-store"),
               # An id outside the ladder replays nothing and keeps the
               # ordinary catch-ups off.
               "SDB_REGRADE_CATCH_UPS": str(sid if catch_up else 99)}
        env.pop("SDB_REGRADE_SEED_ID", None)
        proc = subprocess.run(
            [bin_path, "campaign", "run", "--name", "sdb-sql", "--model",
             rollup.get("model") or "regrade", "--eval-only", "--workspace", cell,
             "--phase", str(phase), "--worker", str(worker), "--smoke",
             "--wall-min", "0", "--timeout-min", "60", "--budget-usd", "1.0"],
            env=env, capture_output=True, text=True, cwd=home)
        out = [load(os.path.join(runs, n, "campaign.json")) for n in os.listdir(runs)]
        got = [st for r in out if r for st in r.get("stages") or []
               if st.get("id") == sid and st.get("variant") == "full"]
        if not got:
            tail = (proc.stdout + proc.stderr).strip().splitlines()[-8:]
            raise RuntimeError(f"ticket {sid} was not graded (rc {proc.returncode}):\n"
                               + "\n".join(tail))
        return got[0]
    finally:
        if keep:
            print(f"[regrade] kept {tmp}", file=sys.stderr)
        else:
            shutil.rmtree(tmp, ignore_errors=True)


def regrade_cell(cell_dir, pass_no, state_dir=None, same_seed=False):
    """Run one saved phase cell through the eval-only pipeline."""
    rollup = load(os.path.join(cell_dir, "campaign.json"))
    if not rollup:
        raise RuntimeError(f"{cell_dir}: no campaign.json")
    phase = rollup.get("phase")
    model = rollup.get("model") or "regrade"
    ws = os.path.join(cell_dir, "workspace")
    if not os.path.isdir(ws):
        raise RuntimeError(f"{cell_dir}: no saved workspace")
    tmp = tempfile.mkdtemp(prefix=f"sdb-regrade-p{phase}-{pass_no}-", dir=work_dir)
    share_grading_lock(tmp)
    env = os.environ.copy()
    env["SDB_RUNS_DIR"] = tmp
    env["SDB_CAMPAIGN_TEST_WORKER_MAX"] = "99"
    env["SDB_REGRADE_PASS"] = str(pass_no)
    if same_seed:
        env["SDB_REGRADE_SEED_ID"] = (
            rollup.get("campaign_id") or os.path.basename(cell_dir))
    # R104 F1: the replay starts from the previous phase cell's end
    # state, not this cell's end-of-phase ladder state (which already
    # includes the phase's later tickets and the catch-up itself). Phase
    # 1 starts from an empty state.
    # R107 T3: no prior state means the variable is unset; a set variable
    # always names a real state dir (the binary errors on a missing file).
    env.pop("SDB_REGRADE_STATE_DIR", None)
    if state_dir:
        env["SDB_REGRADE_STATE_DIR"] = state_dir
    # R104-1: a same-seed replay starts from the phase-start store (a
    # same-seed retest against the end store collides with its tables);
    # a retest keeps the saved cell's end store, as the original regrade
    # did and as master's record passes ticket 20.
    env["SDB_REGRADE_STORE_DIR"] = (
        (state_dir or os.path.join(cell_dir, "__no_prior_state__"))
        if same_seed else cell_dir)
    ids = catch_up_ids(rollup)
    if ids:
        env["SDB_REGRADE_CATCH_UPS"] = ",".join(str(i) for i in ids)
    cmd = [
        bin_path, "campaign", "run",
        "--name", "sdb-sql",
        "--model", model,
        "--eval-only",
        "--workspace", cell_dir,
        "--phase", str(phase if phase is not None else 1),
        "--worker", str(worker),
        "--smoke",
        "--wall-min", "0",
        "--timeout-min", "60",
        "--budget-usd", "1.0",
    ]
    proc = subprocess.run(cmd, env=env, capture_output=True, text=True)
    if proc.returncode != 0:
        tail = (proc.stdout + proc.stderr).strip().splitlines()[-8:]
        shutil.rmtree(tmp, ignore_errors=True)
        raise RuntimeError(
            f"eval-only regrade of {cell_dir} failed (rc {proc.returncode}):\n"
            + "\n".join(tail)
        )
    regraded = None
    line = None
    for out in (proc.stdout, proc.stderr):
        for l in out.splitlines():
            if l.startswith("rollup:"):
                line = l.split(":", 1)[1].strip()
    if line and os.path.isfile(line):
        regraded = load(line)
    if regraded is None:
        # The newest campaign cell the run wrote.
        cells = [os.path.join(tmp, n) for n in os.listdir(tmp)
                 if n.startswith("campaign_") and
                 os.path.isfile(os.path.join(tmp, n, "campaign.json"))]
        cells.sort(key=os.path.getmtime)
        if cells:
            regraded = load(os.path.join(cells[-1], "campaign.json"))
    if keep:
        print(f"[regrade] kept the eval-only run in {tmp}", file=sys.stderr)
    else:
        shutil.rmtree(tmp, ignore_errors=True)
    if not regraded:
        raise RuntimeError(f"{cell_dir}: the eval-only run wrote no campaign.json")
    return regraded


def report(cell_dir, diffs, pass_no, seed_id=None, not_comparable=None):
    name = os.path.basename(cell_dir)
    mode = f", same-seed {seed_id}" if seed_id else ", retest"
    print(f"[regrade] {name} (pass {pass_no}{mode}): {len(diffs)} difference(s)")
    for sid, commit in sorted((not_comparable or {}).items()):
        print(f"  ticket {sid}: not comparable (other code at {commit})")
    for d in diffs:
        print(f"  ticket {d['ticket']} ({d['title']}): recorded "
              f"{'pass' if d['recorded'] else 'fail'}, regraded "
              f"{'missing' if d['regraded'] is None else ('pass' if d['regraded'] else 'fail')}")
        print(f"    repro: {d['repro']}")


def career_cells(cell_dir, rollup):
    cells = (rollup.get("career") or {}).get("cells") or []
    out = []
    for cid in cells or [os.path.basename(cell_dir)]:
        c = os.path.join(runs_dir, cid)
        if os.path.isdir(c):
            out.append(c)
    if not out:
        out = [cell_dir]
    return out


def regrade_one(cell_dir):
    rollup = load(os.path.join(cell_dir, "campaign.json"))
    if not rollup:
        raise RuntimeError(f"{cell_dir}: no campaign.json")
    diffs_all = []
    cells = career_cells(cell_dir, rollup)
    for idx, cell in enumerate(cells):
        saved_rollup = load(os.path.join(cell, "campaign.json"))
        seed_id = (saved_rollup.get("campaign_id") or os.path.basename(cell)) \
            if same_seed else None
        state_dir = cells[idx - 1] if idx > 0 else None
        not_comparable = not_comparable_catch_ups(
            os.path.join(cell, "workspace"), saved_rollup.get("stages"))
        regraded = regrade_cell(cell, 1, state_dir, same_seed)
        diffs = compare_stages(saved_rollup.get("stages"),
                               regraded.get("stages"), not_comparable)
        if same_seed:
            diffs += seed_diffs(saved_rollup.get("stages"), regraded.get("stages"))
        report(cell, diffs, 1, seed_id, not_comparable)
        diffs_all.extend(diffs)
        if twice:
            regraded2 = regrade_cell(cell, 2, state_dir, same_seed)
            diffs2 = compare_stages(saved_rollup.get("stages"),
                                    regraded2.get("stages"), not_comparable)
            if same_seed:
                diffs2 += seed_diffs(saved_rollup.get("stages"),
                                     regraded2.get("stages"))
            report(cell, diffs2, 2, seed_id, not_comparable)
            diffs_all.extend(diffs2)
            if compare_stages(regraded.get("stages"), regraded2.get("stages")):
                print(f"[regrade] {cell}: the two passes disagree", file=sys.stderr)
                diffs_all.append({"ticket": "twice", "title": "", "recorded": False,
                                  "regraded": False, "repro": "the two passes disagree"})
    return diffs_all


def self_test():
    # A saved phase cell with two tickets; a fake regrade result.
    root = tempfile.mkdtemp(prefix="sdb-regrade-self-")
    runs = os.path.join(root, "runs")
    cell = os.path.join(runs, "campaign_fake_phase1")
    os.makedirs(os.path.join(cell, "workspace"))
    saved = {
        "phase": 1,
        "model": "test/model",
        "career": {"cells": ["campaign_fake_phase1"]},
        "stages": [
            {"id": 0, "title": "Genesis", "passed": True},
            {"id": 1, "title": "Expressions", "passed": False,
             "failure": {"line": "ticket 1: ERR syntax",
                         "detail": "Minimal reproduction. Start from an empty database and send these statements in order, one per line:\n   1. CREATE TABLE t (a INTEGER, b TEXT)\n   2. SELECT b FROM t;"}},
        ],
    }
    json.dump(saved, open(os.path.join(cell, "campaign.json"), "w"))
    # Matching: no differences.
    same = {"stages": [{"id": 0, "passed": True}, {"id": 1, "passed": False}]}
    diffs = compare_stages(saved["stages"], same["stages"])
    if diffs:
        print("[self-test] a matching regrade reported differences", file=sys.stderr)
        return 1
    # A changed verdict: named, with the repro.
    changed = {"stages": [{"id": 0, "passed": True}, {"id": 1, "passed": True}]}
    diffs = compare_stages(saved["stages"], changed["stages"])
    if not diffs or diffs[0]["ticket"] != 1:
        print("[self-test] a changed verdict was not named", file=sys.stderr)
        return 1
    if exit_code(diffs) != 1 or exit_code([]) != 0:
        print("[self-test] the exit code does not follow the verdicts", file=sys.stderr)
        return 1
    if "repro" not in diffs[0] or "CREATE TABLE" not in diffs[0]["repro"]:
        print("[self-test] the changed verdict has no repro", file=sys.stderr)
        return 1
    # A missing ticket: named.
    missing = {"stages": [{"id": 0, "passed": True}]}
    diffs = compare_stages(saved["stages"], missing["stages"])
    if not diffs or diffs[0]["regraded"] is not None:
        print("[self-test] a missing ticket was not named", file=sys.stderr)
        return 1
    # The two-pass comparison sees a disagreement.
    if not compare_stages(same["stages"], changed["stages"]):
        print("[self-test] two disagreeing passes were not caught", file=sys.stderr)
        return 1
    # R104 F1: a saved catch-up is collected and compared even though it
    # passed (the normal phase never retries a pass).
    catch_saved = {"stages": [
        {"id": 1, "title": "Expressions", "passed": True, "status": "catch-up",
         "run_id": "campaign_fake_s1_full"},
        {"id": 7, "title": "Aggregates", "passed": True, "status": "passed",
         "run_id": "campaign_fake_s7_full"},
    ]}
    if catch_up_ids(catch_saved) != [1]:
        print(f"[self-test] the catch-up was not collected: {catch_up_ids(catch_saved)}",
              file=sys.stderr)
        return 1
    if compare_stages(catch_saved["stages"], catch_saved["stages"]):
        print("[self-test] an identical catch-up regrade reported a difference",
              file=sys.stderr)
        return 1
    no_catch = {"stages": [catch_saved["stages"][1]]}
    diffs = compare_stages(catch_saved["stages"], no_catch["stages"])
    if not diffs or diffs[0]["ticket"] != 1:
        print("[self-test] a missing catch-up was not named", file=sys.stderr)
        return 1
    # R104-2: a catch-up on older code is not comparable, not a change.
    repo = os.path.join(root, "coderepo")
    os.makedirs(repo)
    subprocess.run(["git", "-C", repo, "init", "-q"], check=True)
    open(os.path.join(repo, "f"), "w").write("one\n")
    subprocess.run(["git", "-C", repo, "add", "f"], check=True)
    subprocess.run(["git", "-C", repo, "-c", "user.name=t", "-c", "user.email=t@t",
                    "commit", "-qm", "one"], check=True)
    old_commit = subprocess.check_output(
        ["git", "-C", repo, "rev-parse", "HEAD"], text=True).strip()
    open(os.path.join(repo, "f"), "w").write("two\n")
    subprocess.run(["git", "-C", repo, "add", "f"], check=True)
    subprocess.run(["git", "-C", repo, "-c", "user.name=t", "-c", "user.email=t@t",
                    "commit", "-qm", "two"], check=True)
    old_catch = {"stages": [{"id": 3, "title": "Update", "passed": False,
                             "status": "catch-up", "git_commit": old_commit}]}
    nc = not_comparable_catch_ups(repo, old_catch["stages"])
    if 3 not in nc:
        print(f"[self-test] the older catch-up code was comparable: {nc}", file=sys.stderr)
        return 1
    regraded_pass = {"stages": [{"id": 3, "title": "Update", "passed": True}]}
    if not compare_stages(old_catch["stages"], regraded_pass["stages"]):
        print("[self-test] a changed catch-up verdict was not named", file=sys.stderr)
        return 1
    if compare_stages(old_catch["stages"], regraded_pass["stages"], nc):
        print("[self-test] an older-code catch-up was a difference", file=sys.stderr)
        return 1
    head = subprocess.check_output(["git", "-C", repo, "rev-parse", "HEAD"],
                                   text=True).strip()
    same_catch = {"stages": [{"id": 3, "passed": False, "status": "catch-up",
                              "git_commit": head}]}
    if not_comparable_catch_ups(repo, same_catch["stages"]):
        print("[self-test] the end-code catch-up was not comparable", file=sys.stderr)
        return 1
    # R104 F4: same-seed requires the recorded run id; a retest differs.
    same_run = {"stages": [
        {"id": 7, "title": "Aggregates", "passed": True,
         "seed_run_id": "campaign_fake_s7_full"}]}
    if seed_diffs(catch_saved["stages"], same_run["stages"]):
        print("[self-test] a matching same-seed run id was reported", file=sys.stderr)
        return 1
    new_run = {"stages": [
        {"id": 7, "title": "Aggregates", "passed": True,
         "seed_run_id": "campaign_new_s7_full"}]}
    if not seed_diffs(catch_saved["stages"], new_run["stages"]):
        print("[self-test] a changed same-seed run id was not reported", file=sys.stderr)
        return 1
    # R147 Z3: one ticket on its own commit. The record is the last failed
    # full attempt, the state is what came before it, the phase is its own.
    recs = [
        {"id": 7, "variant": "full", "status": "failed", "git_commit": "a"},
        {"id": 8, "variant": "full", "status": "failed", "git_commit": "b"},
        {"id": 8, "variant": "lite", "status": "passed", "passed": True, "git_commit": "c"},
        {"id": 9, "variant": "full", "status": "failed", "git_commit": "d"},
        {"id": 9, "variant": "lite", "status": "failed", "git_commit": "e"},
        {"id": 10, "variant": "full", "status": "skipped"},
    ]
    at = [ticket_record({"stages": recs}, t) for t in (8, 9, 10, 11)]
    if at != [1, 3, None, None]:
        print(f"[self-test] the ticket's record: {at}", file=sys.stderr)
        return 1
    st = state_before({"outcomes": {"5": "lite", "6": "full"}, "liters": {"5": ["x"]}},
                      recs[:3], {"8": ["join-inner-only"]})
    if (st["passed"] != [5, 6, 8] or st["outcomes"]["7"] != "failed"
            or st["outcomes"]["8"] != "lite"
            or st["liters"] != {"5": ["x"], "8": ["join-inner-only"]}):
        print(f"[self-test] the state before the ticket: {st}", file=sys.stderr)
        return 1
    parts = [lone_phase(list(range(21)), t) for t in (0, 9, 20)]
    if ([p[1] for p in parts] != [1, 2, 2]
            or any(sum((x["stages"] for x in p[0]), []) != list(range(21)) for p in parts)):
        print(f"[self-test] the ticket's own phase: {parts}", file=sys.stderr)
        return 1
    # R147: two trials contend for the same lock.
    global runs_dir
    real, runs_dir = runs_dir, os.path.join(root, "host-runs")
    os.makedirs(runs_dir)
    trials = [os.path.join(root, f"trial-{n}") for n in (1, 2)]
    for t in trials:
        share_grading_lock(t)
    held = open(os.path.join(trials[0], ".grading.lock"), "w")
    fcntl.flock(held, fcntl.LOCK_EX)
    with open(os.path.join(trials[1], ".grading.lock"), "w") as other:
        try:
            fcntl.flock(other, fcntl.LOCK_EX | fcntl.LOCK_NB)
            print("[self-test] two trials don't share the grading lock", file=sys.stderr)
            return 1
        except BlockingIOError:
            pass
    held.close()
    runs_dir = real
    # R107 T3: a trailing flag without a value exits 2; a set state dir
    # without ladder_state.json is an error naming it.
    script = os.path.join(ROOT, "scripts", "regrade.sh")
    probe = subprocess.run(
        [script, "--runs-dir"], capture_output=True, text=True,
        env={**os.environ, "SDB_REGRADE_STATE_DIR": ""})
    if probe.returncode != 2:
        print("[self-test] a trailing --runs-dir did not exit 2: rc %d"
              % probe.returncode, file=sys.stderr)
        return 1
    bad_state = os.path.join(root, "state")
    os.makedirs(bad_state, exist_ok=True)
    probe = subprocess.run(
        [script, "campaign_missing"], capture_output=True, text=True,
        env={**os.environ, "SDB_REGRADE_STATE_DIR": bad_state})
    if probe.returncode != 2 or bad_state not in probe.stderr:
        print("[self-test] a missing ladder_state.json was not named: rc %d: %s"
              % (probe.returncode, probe.stderr.strip()), file=sys.stderr)
        return 1
    shutil.rmtree(root, ignore_errors=True)
    print("[self-test] regrade differences are named, with repro; the two passes are compared")
    return 0


def mount_type(path):
    path = os.path.realpath(path)
    best = ("", "")
    try:
        lines = open("/proc/mounts")
    except OSError:
        return ""
    for line in lines:
        parts = line.split()
        if len(parts) < 3:
            continue
        mp = parts[1].replace("\\040", " ")
        fstype = parts[2]
        if path == mp or path.startswith(mp.rstrip("/") + "/"):
            if len(mp) >= len(best[0]):
                best = (mp, fstype)
    return best[1]


if do_self_test:
    raise SystemExit(self_test())

problem = state_dir_problem(os.environ.get("SDB_REGRADE_STATE_DIR", ""))
if problem:
    print(f"[regrade] {problem}", file=sys.stderr)
    raise SystemExit(2)

os.makedirs(work_dir, exist_ok=True)
fstype = mount_type(work_dir)
if fstype in ("tmpfs", "ramfs"):
    print(
        f"[regrade] work dir {work_dir} is {fstype}; ticket 16's store needs a "
        "real disk (set --work-dir or SDB_REGRADE_WORK_DIR)",
        file=sys.stderr,
    )
    raise SystemExit(2)

if not ids:
    print("usage: regrade.sh <campaign id...> [--runs-dir DIR] [--twice] "
          "[--self-test]", file=sys.stderr)
    raise SystemExit(2)

failed = False
try:
    for cid in ids:
        cell = cid if os.path.isdir(cid) else os.path.join(runs_dir, cid)
        if not os.path.isdir(cell):
            hits = [n for n in os.listdir(runs_dir)
                    if n.startswith(cid) and
                    os.path.isdir(os.path.join(runs_dir, n))]
            if len(hits) != 1:
                print(f"[regrade] no unique campaign for {cid}", file=sys.stderr)
                raise SystemExit(2)
            cell = os.path.join(runs_dir, hits[0])
        if ticket is not None:
            got = regrade_ticket(cell, ticket)
            line = str((got.get("failure") or {}).get("line") or "").replace("\n", " ")
            print(f"{os.path.basename(cell)} TICKET {ticket} "
                  f"{'pass' if got.get('passed') else 'fail'} {line[:400]}".rstrip())
            failed = failed or not got.get("passed")
            continue
        if regrade_one(cell):
            failed = True
except RuntimeError as e:
    print(f"[regrade] {e}", file=sys.stderr)
    raise SystemExit(2)
if failed:
    raise SystemExit(1)
if ticket is None:
    print("[regrade] no verdict changed")

PY
