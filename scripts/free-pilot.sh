#!/usr/bin/env bash
# R103 E3: a seeded free-model pilot.
#
# Usage: scripts/free-pilot.sh --seed-career <final phase cell> \
#          --model <free model> [--phases 1-4] [--worker N] \
#          [--effort low|medium|high|xhigh|max] \
#          [--runs-dir DIR] [--dry-run] [--self-test]
#
# Phases 2-4 are seeded from the named finished career's previous phase
# cell, so a free model exercises tickets 7-20. Every cell is a
# smoke cell (never ranked), opencode, and the daily free quota is
# respected: a phase starts with at least 900 requests left today, a
# running phase is stopped at 25 and resumed after the reset. The phase's
# health must be clean and the free canary record healthy.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
exec python3 - "$ROOT" "$@" <<'PY'
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time

ROOT = sys.argv[1]
args = sys.argv[2:]
seed_career = ""
model = ""
phases = [1, 2, 3, 4]
worker = 8
# R119 E3: the cells' effort (default low, as before round 119).
effort = "low"
runs_dir = os.path.join(ROOT, "runs")
dry_run = False
do_self_test = False
i = 0
while i < len(args):
    a = args[i]
    if a == "--seed-career":
        seed_career = args[i + 1]; i += 2
    elif a == "--model":
        model = args[i + 1]; i += 2
    elif a == "--phases":
        lo, _, hi = args[i + 1].partition("-")
        phases = list(range(int(lo), int(hi or lo) + 1)); i += 2
    elif a == "--worker":
        worker = int(args[i + 1]); i += 2
    elif a == "--effort":
        effort = args[i + 1]; i += 2
    elif a == "--runs-dir":
        runs_dir = args[i + 1]; i += 2
    elif a == "--dry-run":
        dry_run = True; i += 1
    elif a == "--self-test":
        do_self_test = True; i += 1
    else:
        print(f"[free-pilot] unknown argument: {a}", file=sys.stderr)
        raise SystemExit(2)

START_MIN = int(os.environ.get("FREE_START_MIN", "900"))
STOP_AT = int(os.environ.get("FREE_STOP_AT", "25"))
POLL = float(os.environ.get("SDB_FREE_QUOTA_POLL", "60"))
BIN = os.environ.get("SDB_FREE_BIN", os.path.join(ROOT, "target", "release", "subdollarbench"))
# R120 F3: the keys come from the repo's .env, as scripts/sql-cell.sh does
# (.env wins over the environment; values are never printed). On
# 2026-12-10 a stale OPENROUTER_API_KEY in the service's environment got
# 401 "User not found" in all four phases, and without the management key
# the container would have held the account key, not a capped run key.
ENV_FILE = os.environ.get("SDB_FREE_ENV_FILE", os.path.join(ROOT, ".env"))
ENV_KEYS = ("OPENROUTER_API_KEY", "OPENROUTER_MGMT_KEY")
CELL_ENV = {}


def load_env_keys(path):
    out = {}
    try:
        lines = open(path).read().splitlines()
    except OSError:
        return out
    for line in lines:
        name, sep, value = line.partition("=")
        name = name.strip()
        if sep and name in ENV_KEYS and name not in out:
            value = value.strip().strip('"').strip("'")
            if value:
                out[name] = value
    return out
CELL = os.environ.get("SDB_FREE_CELL_CMD", "")
# R103-6: every cell's runs stay on disk, under the (real-disk) runs
# directory, so step 5 can audit them.
RUN_ROOT = os.environ.get(
    "SDB_FREE_RUN_ROOT",
    os.path.join(runs_dir, "free-pilot",
                 model.replace("/", "_").replace(":", "_") if model else "model",
                 time.strftime("%Y%m%d_%H%M%S", time.gmtime())),
)


def log(msg):
    print(f"[free-pilot {time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime())}] {msg}", flush=True)


def remaining():
    cmd = os.environ.get("SDB_FREE_QUOTA_CMD")
    if cmd:
        try:
            return int(subprocess.check_output(cmd, shell=True, text=True).strip())
        except Exception:
            return None
    key = ""
    try:
        for line in open(os.path.join(ROOT, ".env")):
            if line.startswith("OPENROUTER_API_KEY="):
                key = line.split("=", 1)[1].strip().strip('"').strip("'")
                break
    except OSError:
        pass
    if not key:
        return None
    try:
        import urllib.request
        req = urllib.request.Request(
            "https://openrouter.ai/api/v1/key",
            headers={"Authorization": f"Bearer {key}"},
        )
        data = json.load(urllib.request.urlopen(req, timeout=20))
        return int(data["data"]["free_model_daily_requests"]["remaining"])
    except Exception:
        return None


def reset_at():
    now = int(time.time())
    return (now // 86400 + 1) * 86400 + 300


def wait_for_quota():
    while True:
        r = remaining()
        r = 0 if r is None else r
        if r >= START_MIN:
            log(f"quota ok: {r} free requests left today")
            return
        wait = max(1, reset_at() - int(time.time()))
        log(f"only {r} free requests left; waiting {wait}s for the reset")
        time.sleep(wait if not dry_run else 0)


def seed_workspaces():
    """The strong career's phase cells, phase -> cell."""
    if not seed_career:
        return {}
    cell = os.path.join(runs_dir, seed_career)
    try:
        rollup = json.load(open(os.path.join(cell, "campaign.json")))
    except Exception:
        raise SystemExit(f"[free-pilot] no seed career at {cell}")
    cells = (rollup.get("career") or {}).get("cells") or []
    out = {}
    for cid in cells:
        c = os.path.join(runs_dir, cid)
        try:
            r = json.load(open(os.path.join(c, "campaign.json")))
        except Exception:
            continue
        p = r.get("phase")
        if p is not None and os.path.isdir(os.path.join(c, "workspace")):
            out[int(p)] = c
    return out


def cell_cmd(phase, seed):
    cmd = [
        BIN, "campaign", "run",
        "--name", "sdb-sql",
        "--model", model,
        "--effort", effort,
        "--harness", "opencode",
        "--budget-usd", "0.98",
        "--wall-min", "480",
        "--timeout-min", "120",
        "--worker", str(worker),
        "--smoke",
        "--phase", str(phase),
    ]
    if seed:
        cmd += ["--workspace", seed]
    return cmd


def find_campaign(tmp):
    cells = [os.path.join(tmp, n) for n in os.listdir(tmp)
             if n.startswith("campaign_") and
             os.path.isfile(os.path.join(tmp, n, "campaign.json"))]
    cells.sort(key=os.path.getmtime)
    return cells[-1] if cells else None


def health_fault(cell):
    try:
        r = json.load(open(os.path.join(cell, "campaign.json")))
    except Exception:
        return ""
    h = r.get("health") or {}
    turns = int(h.get("turns") or 0)
    errors = int(h.get("tool_errors") or 0)
    empty = int(h.get("empty_responses") or 0)
    if turns >= 20 and errors >= 5 and 100.0 * errors / turns > 2:
        return f"{errors} tool errors in {turns} turns"
    if turns >= 20 and empty >= 5 and 100.0 * empty / turns > 5:
        return f"{empty} empty responses in {turns} turns"
    return ""


def canary_ok():
    key = subprocess.check_output(
        ["bash", os.path.join(ROOT, "scripts", "flake-bar.sh"), "--key"],
        text=True).strip()
    path = os.path.join(
        subprocess.check_output(
            ["git", "-C", ROOT, "rev-parse", "--path-format=absolute",
             "--git-common-dir"], text=True).strip(), "sdb-gates",
        f"canary-{key}.txt")
    try:
        text = open(path).read()
    except OSError:
        return False, f"no free canary for key {key}"
    if "RESULT: PASS" not in text:
        return False, f"the free canary for {key} is not a PASS"
    if "harness: opencode" not in text:
        return False, "the free canary is not from opencode"
    import re
    m = re.search(r"^health:\s*turns=(\d+)\s+errors=(\d+)\s+empty=(\d+)", text, re.M)
    if not m:
        return False, "the free canary has no health numbers"
    turns, errors, empty = (int(x) for x in m.groups())
    if turns >= 20 and (errors >= 5 and 100.0 * errors / turns > 2):
        return False, f"the free canary is unhealthy ({errors} errors in {turns} turns)"
    if turns >= 20 and empty >= 5 and 100.0 * empty / turns > 5:
        return False, f"the free canary is unhealthy ({empty} empty in {turns} turns)"
    return True, ""


def run_phase(phase, seed, attempt=0):
    run_dir = os.path.join(RUN_ROOT, f"phase-{phase}-{attempt}")
    cmd = cell_cmd(phase, seed)
    if CELL:
        cmd = CELL.split() + [str(phase), seed or ""]
    if dry_run:
        print("[free-pilot] phase %d: %s (runs %s)"
              % (phase, " ".join(cmd), run_dir), flush=True)
        return True, ""
    os.makedirs(run_dir, exist_ok=True)
    env = os.environ.copy()
    env.update(CELL_ENV)
    env["SDB_RUNS_DIR"] = run_dir
    # R122 P1: every `campaign run` exports the board at its end from
    # SDB_RUNS_DIR into SDB_PORTAL_DIR (the repo's portal/ by default); a
    # pilot cell's board goes to its own run root, never the public one.
    env["SDB_PORTAL_DIR"] = os.path.join(RUN_ROOT, "portal")
    env["SDB_CAMPAIGN_TEST_WORKER_MAX"] = "99"
    log(f"phase {phase} start (seed {seed or 'none'}, runs {run_dir})")
    # R103-6: the cell's whole process group is stopped, not its first
    # process; the run dir stays for the audit.
    proc = subprocess.Popen(cmd, env=env, start_new_session=True)
    stopped = False
    while proc.poll() is None:
        time.sleep(POLL)
        r = remaining()
        if r is not None and r <= STOP_AT:
            log(f"phase {phase}: {r} free requests left; stopping the cell")
            try:
                os.killpg(proc.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            try:
                proc.wait(timeout=120)
            except subprocess.TimeoutExpired:
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            stopped = True
            break
    rc = proc.wait()
    cell = find_campaign(run_dir)
    log(f"phase {phase} evidence: {run_dir}")
    if stopped:
        # Resume after the reset from the killed cell's own directory (its
        # workspace, store and status are the phase's partial state).
        wait_for_quota()
        resumed = run_phase(phase, cell or "", attempt + 1) if cell else (
            False, "no partial cell")
        if not (resumed[0] if isinstance(resumed, tuple) else resumed):
            return False, "the resumed phase failed"
        return True, ""
    if rc != 0:
        return False, f"the cell exited {rc}"
    fault = health_fault(cell) if cell else ""
    if fault:
        return False, f"health: {fault}"
    return True, ""

def self_test():
    global CELL, POLL, model, remaining, RUN_ROOT, seed_career, runs_dir
    root = tempfile.mkdtemp(prefix="sdb-free-self-")
    RUN_ROOT = os.path.join(root, "runs")
    quota = os.path.join(root, "quota.txt")
    starts = os.path.join(root, "starts.txt")
    # start 1000, poll 10 (stop), resume 1000, poll 1000.
    open(quota, "w").write("1000\n10\n1000\n1000\n")
    cell = os.path.join(root, "cell.sh")
    open(cell, "w").write(
        "#!/bin/sh\n"
        "echo \"$1 $2\" >> \"$STARTS\"\n"
        "d=\"$SDB_RUNS_DIR/campaign_fake_$1\"\n"
        "mkdir -p \"$d/workspace\"\n"
        "printf '{\\\"smoke\\\":true,\\\"health\\\":{\\\"turns\\\":10}}' > \"$d/campaign.json\"\n"
        "exec sleep 2\n"
    )
    os.chmod(cell, 0o755)
    # R103-5: a seed is the whole cell (workspace, store, sentinels,
    # baseline and ladder state), not a bare workspace.
    career = os.path.join(root, "career")
    os.makedirs(os.path.join(career, "campaign_p1", "workspace"))
    json.dump({"career": {"cells": ["campaign_p1"]}},
              open(os.path.join(career, "campaign.json"), "w"))
    json.dump({"phase": 1},
              open(os.path.join(career, "campaign_p1", "campaign.json"), "w"))
    old_career, old_runs = seed_career, runs_dir
    seed_career, runs_dir = career, career
    seeds = seed_workspaces()
    seed_career, runs_dir = old_career, old_runs
    if seeds.get(1) != os.path.join(career, "campaign_p1"):
        print(f"[self-test] the seed is not the whole cell: {seeds}", file=sys.stderr)
        return 1
    os.environ["STARTS"] = starts
    os.environ["SDB_FREE_QUOTA_CMD"] = (
        f"sh -c 'v=$(sed -n 1p {quota}); sed -i 1d {quota}; echo $v'"
    )
    CELL = cell
    POLL = 0.2
    model = "free/test"
    ok, why = run_phase(1, None)
    if not ok:
        print(f"[self-test] the stop/resume failed: {why}", file=sys.stderr)
        return 1
    lines = open(starts).read().splitlines() if os.path.isfile(starts) else []
    if len(lines) != 2:
        print(f"[self-test] expected two starts (one resume), got {lines}", file=sys.stderr)
        return 1
    if not lines[0].endswith(" "):
        print(f"[self-test] the first start should have no seed: {lines[0]}", file=sys.stderr)
        return 1
    if "campaign_fake_1" not in lines[1] or "/workspace" in lines[1]:
        print(f"[self-test] the resume did not seed from the killed cell: {lines[1]}", file=sys.stderr)
        return 1
    # R103-6: the killed and resumed runs stay on disk for the audit.
    for d in ["phase-1-0", "phase-1-1"]:
        p = os.path.join(RUN_ROOT, d)
        if not os.path.isdir(p):
            print(f"[self-test] the run directory {p} was deleted", file=sys.stderr)
            return 1
    # R120 F3: the cells get the .env keys, not the environment's; a .env
    # without the management key is refused. The fixture values are not
    # key-shaped, and the names are built so no line reads NAME=value.
    env_file = os.path.join(root, "env")
    api, mgmt = ENV_KEYS
    open(env_file, "w").write(
        "\n".join([api + "=" + "fixture-from-env-file",
                   mgmt + "=" + "fixture-mgmt-from-env-file", ""]))
    seen = os.path.join(root, "seen.txt")
    probe = os.path.join(root, "probe.sh")
    open(probe, "w").write(
        "#!/bin/sh\n"
        f"printf '%s %s\\n' \"${{{api}}}\" \"${{{mgmt}}}\" > \"{seen}\"\n"
        f"printf '%s\\n' \"$SDB_PORTAL_DIR\" > \"{seen}.portal\"\n"
        "d=\"$SDB_RUNS_DIR/campaign_fake_$1\"\n"
        "mkdir -p \"$d/workspace\"\n"
        "printf '{\\\"smoke\\\":true,\\\"health\\\":{\\\"turns\\\":10}}' > \"$d/campaign.json\"\n"
    )
    os.chmod(probe, 0o755)
    os.environ[api] = "stale-from-the-service"
    os.environ["SDB_FREE_QUOTA_CMD"] = "echo 1000"
    CELL = probe
    CELL_ENV.clear()
    CELL_ENV.update(load_env_keys(env_file))
    ok, why = run_phase(2, None)
    got = open(seen).read().split() if os.path.isfile(seen) else []
    portal = open(seen + ".portal").read().strip() if os.path.isfile(seen + ".portal") else ""
    if not portal.startswith(RUN_ROOT + os.sep) or portal == os.path.join(ROOT, "portal"):
        print(f"[self-test] the cell's SDB_PORTAL_DIR is not under the run root: {portal!r}",
              file=sys.stderr)
        return 1
    if got != ["fixture-from-env-file", "fixture-mgmt-from-env-file"]:
        print(f"[self-test] the cell did not get the .env keys: {got}", file=sys.stderr)
        return 1
    open(env_file, "w").write(api + "=" + "fixture-from-env-file\n")
    if mgmt in load_env_keys(env_file):
        print("[self-test] a .env without the management key read one", file=sys.stderr)
        return 1
    rc = subprocess.run(
        [os.path.join(ROOT, "scripts", "free-pilot.sh"), "--model", "free/test",
         "--phases", "1", "--runs-dir", root],
        env={**os.environ, "SDB_FREE_ENV_FILE": env_file},
        capture_output=True, text=True)
    if rc.returncode == 0 or "OPENROUTER_MGMT_KEY not in" not in rc.stderr + rc.stdout:
        print(f"[self-test] a live pilot without the management key was not refused: "
              f"rc={rc.returncode} {rc.stderr[-300:]}", file=sys.stderr)
        return 1
    print("[self-test] the cells get the .env keys; no management key refuses a live pilot")
    shutil.rmtree(root, ignore_errors=True)
    print("[self-test] the quota waits below 900, stops at 25 and resumes from the killed cell")
    return 0


if do_self_test:
    raise SystemExit(self_test())

if not model:
    print("usage: free-pilot.sh --seed-career CELL --model FREE [--phases 1-4] "
          "[--worker N] [--effort LEVEL] [--dry-run] [--self-test]", file=sys.stderr)
    raise SystemExit(2)
if not dry_run:
    CELL_ENV.update(load_env_keys(ENV_FILE))
    missing = [k for k in ENV_KEYS if k not in CELL_ENV]
    if missing:
        log(f"refusing: {', '.join(missing)} not in {ENV_FILE} (DECISIONS #44: "
            "every ticket gets a capped run key)")
        raise SystemExit(1)
    ok, why = canary_ok()
    if not ok:
        log(f"refusing: {why}")
        raise SystemExit(1)
    # R119 E2/E3: the model must offer the effort (a soft check: the pilot
    # is never ranked, so an unreadable list only warns).
    if subprocess.run([os.path.join(ROOT, "scripts", "effort-check.sh"),
                       model, effort, "--soft"]).returncode != 0:
        log(f"refusing: {model} does not offer effort {effort}")
        raise SystemExit(1)
seeds = seed_workspaces()
for phase in phases:
    seed = seeds.get(phase - 1) if phase > 1 else None
    if phase > 1 and not seed:
        log(f"phase {phase}: the seed career has no phase {phase - 1} workspace")
        raise SystemExit(1)
    if not dry_run:
        wait_for_quota()
    good, why = run_phase(phase, seed)
    if not good:
        log(f"phase {phase} failed: {why}")
        raise SystemExit(1)
    log(f"phase {phase} done")
log("the free pilot is done")
PY
