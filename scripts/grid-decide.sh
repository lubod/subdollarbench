#!/usr/bin/env bash
# R125 G3: the operator's grid decisions as commands.
#
# Usage: scripts/grid-decide.sh <ledger> <career> <phase> confirm|skip|rerun|end
#        scripts/grid-decide.sh --self-test
#
# confirm  a model-caused zero: row ok, unhide, remove the career's hold;
#          refused when the phase's campaign.json has harness_fault.
# skip     a harness fault (not scored): row "harness fault", hide, remove hold.
# rerun    remove the row and later rows of the career, hide the phase, remove hold.
# end      end the career at its last ok phase.
# Each changed file is backed up in <git-common-dir>/sdb-gates/holds/ (or
# SDB_GRID_HOLDS_DIR). It clears the grid's STOP only when the STOP was written
# by that career's hold. SDB_RUNS_DIR, SDB_GRID_HOLD and SDB_GRID_STOP override
# the default paths; the grid's default ledger/stop names are derived from it.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
exec python3 - "$ROOT" "$@" <<'PY'
import fcntl, json, os, re, shutil, subprocess, sys, time

ROOT = sys.argv[1]
args = sys.argv[2:]

if "--self-test" in args:
    pass

def ledger_slug(ledger):
    base = os.path.basename(ledger)
    if base.endswith(".tsv"):
        base = base[:-4]
    if base.startswith("."):
        base = base[1:]
    return re.sub(r"[^A-Za-z0-9._-]", "_", base)

def default_common_dir(path):
    for start in (os.path.dirname(os.path.abspath(path)), ROOT):
        try:
            out = subprocess.check_output(
                ["git", "-C", start, "rev-parse", "--path-format=absolute",
                 "--git-common-dir"], text=True, stderr=subprocess.DEVNULL).strip()
            if out:
                return out
        except Exception:
            pass
    return os.path.join(ROOT, ".git")

def load_ledger(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        lines = f.read().splitlines()
    return lines

def row_fields(line):
    return line.split("\t")

def is_header(fields):
    return not fields or fields[0] in ("career", "")

def parse_ledger_rows(lines):
    return [row_fields(l) for l in lines[1:] if l.strip()]

def next_phase_message(rows, career):
    mine = [r for r in rows if len(r) > 7 and r[0] == str(career)]
    if not mine:
        return f"career {career} starts at phase 1"
    last = max(mine, key=lambda r: int(r[2]) if r[2].isdigit() else 0)
    phase = int(last[2]) if last[2].isdigit() else 0
    stop = last[7] if len(last) > 7 else ""
    if stop == "ended":
        oks = [int(r[2]) for r in mine if len(r) > 7 and r[7] == "ok" and r[2].isdigit()]
        return f"career {career} ends at phase {max(oks) if oks else 0}; next grid start skips it"
    if stop == "ok":
        if phase >= 4:
            return f"career {career} is complete (phase {phase} ok)"
        return f"career {career} continues at phase {phase + 1}"
    return f"career {career} skips (phase {phase} ended '{stop}') until its row is removed"

def run_decide(ledger, career, phase, action, runs_dir=None, hold=None, stop=None,
               backup_dir=None, quiet=False):
    # R125 G3: a grid lane may append another career's row while the
    # operator decides; hold the ledger's flock for the whole read/change,
    # the same lock grid.sh writes under.
    ledger = os.path.abspath(ledger)
    os.makedirs(os.path.dirname(ledger), exist_ok=True)
    with open(ledger + ".lock", "a") as lock_file:
        fcntl.flock(lock_file, fcntl.LOCK_EX)
        try:
            return run_decide_locked(ledger, career, phase, action, runs_dir,
                                     hold, stop, backup_dir, quiet)
        finally:
            fcntl.flock(lock_file, fcntl.LOCK_UN)

def run_decide_locked(ledger, career, phase, action, runs_dir=None, hold=None,
                      stop=None, backup_dir=None, quiet=False):
    ledger = os.path.abspath(ledger)
    runs_dir = runs_dir or os.environ.get("SDB_RUNS_DIR") or os.path.dirname(ledger)
    # R134 V4 (R130-5): the grid records its hold path beside the ledger.
    recorded = None
    try:
        recorded = open(ledger + ".hold-path").read().strip() or None
    except OSError:
        pass
    hold = hold or os.environ.get("SDB_GRID_HOLD") or recorded or os.path.join(runs_dir, ".grid-hold")
    stop = stop or os.environ.get("SDB_GRID_STOP") or os.path.join(
        runs_dir, ".grid-stop." + ledger_slug(ledger))
    backup_dir = backup_dir or os.environ.get("SDB_GRID_HOLDS_DIR") or os.path.join(
        default_common_dir(ledger), "sdb-gates", "holds")
    if action not in ("confirm", "skip", "rerun", "end"):
        print(f"[grid-decide] unknown action {action!r} (want confirm|skip|rerun|end)",
              file=sys.stderr)
        return 2
    if not str(career).isdigit() or not str(phase).isdigit():
        print("[grid-decide] career and phase must be numbers", file=sys.stderr)
        return 2
    career = int(career)
    phase = int(phase)
    if not os.path.isfile(ledger):
        print(f"[grid-decide] no ledger at {ledger}", file=sys.stderr)
        return 1
    lines = load_ledger(ledger)
    rows = parse_ledger_rows(lines)
    hits = [i for i, r in enumerate(rows)
            if len(r) > 2 and r[0] == str(career) and r[2] == str(phase)]
    if not hits:
        print(f"[grid-decide] no row for career {career} phase {phase} in {ledger}",
              file=sys.stderr)
        return 1
    if action != "rerun" and len(hits) > 1:
        print(f"[grid-decide] duplicate rows for career {career} phase {phase}",
              file=sys.stderr)
        return 1
    target = rows[hits[-1]]
    cid = target[4] if len(target) > 4 else ""
    cell_dir = os.path.join(runs_dir, cid) if cid and cid not in ("—", "-") else ""
    campaign_path = os.path.join(cell_dir, "campaign.json") if cell_dir else ""
    portal = os.path.join(cell_dir, ".portal_hidden") if cell_dir else ""

    stamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime()) + f"-{os.getpid()}"
    backed = set()
    counter = [0]
    def backup(path):
        if path in backed:
            return
        os.makedirs(backup_dir, exist_ok=True)
        name = os.path.basename(path)
        dest = os.path.join(backup_dir, f"{stamp}-{action}-c{career}-p{phase}-{name}")
        while os.path.exists(dest) or os.path.exists(dest + ".absent"):
            counter[0] += 1
            dest = os.path.join(backup_dir,
                               f"{stamp}-{counter[0]}-{action}-c{career}-p{phase}-{name}")
        if os.path.exists(path):
            shutil.copy2(path, dest)
        else:
            with open(dest + ".absent", "w") as f:
                f.write("absent before this decision\n")
        backed.add(path)

    def write_ledger(new_rows):
        backup(ledger)
        with open(ledger, "w", encoding="utf-8") as f:
            if lines:
                f.write(lines[0] + "\n")
            else:
                f.write("career\tmodel\tphase\tworker\tcampaign_id\tpoints\tcost_usd\tstop\tts\tharness\tbilled_usd\n")
            for r in new_rows:
                f.write("\t".join(r) + "\n")

    def career_hold_present():
        if not os.path.isfile(hold):
            return False
        pat = re.compile(rf"^hold:\s+career\s+{career}(\s|$)")
        return any(pat.match(l) for l in open(hold, errors="replace").read().splitlines())

    def remove_career_hold():
        if not os.path.isfile(hold):
            return
        lines_h = open(hold, errors="replace").read().splitlines()
        pat = re.compile(rf"^hold:\s+career\s+{career}(\s|$)")
        kept = [l for l in lines_h if not pat.match(l)]
        if len(kept) == len(lines_h):
            return
        backup(hold)
        if any(l.strip() for l in kept):
            tmp = hold + f".tmp-{os.getpid()}"
            with open(tmp, "w") as f:
                f.write("\n".join(kept) + "\n")
            os.replace(tmp, hold)
        else:
            os.remove(hold)

    def clear_stop_if_ours(had_career_hold):
        if not os.path.isfile(stop):
            return False
        content = open(stop, errors="replace").read()
        text_lines = content.splitlines()
        named = any(re.search(rf"(^|[^A-Za-z0-9_])career\s+{career}(\s|$)", l)
                    for l in text_lines)
        # R134 V4 (R130-7): only a STOP that names this career is cleared;
        # an empty one may belong to any career and is left to the operator.
        if named:
            backup(stop)
            os.remove(stop)
            return True
        return False

    def hide_phase():
        if not portal:
            return
        if not os.path.exists(portal):
            os.makedirs(cell_dir, exist_ok=True)
            backup(portal)
            with open(portal, "w") as f:
                f.write("hidden by grid-decide\n")
        else:
            backup(portal)

    def unhide_phase():
        if portal and os.path.exists(portal):
            backup(portal)
            os.remove(portal)

    had_hold = career_hold_present()
    if action == "confirm":
        fault = None
        if campaign_path and os.path.isfile(campaign_path):
            try:
                campaign = json.load(open(campaign_path))
            except Exception:
                campaign = {}
            fault = campaign.get("harness_fault")
        if fault:
            print(f"[grid-decide] REFUSED: career {career} phase {phase} ({cid}) "
                  f"is a harness fault ({str(fault)[:120]}); use rerun or skip",
                  file=sys.stderr)
            return 1
        new_rows = []
        target_row = dict()
        for r in rows:
            if r[0] == str(career) and r[2] == str(phase):
                while len(r) < 11:
                    r.append("")
                r[7] = "ok"
            new_rows.append(r)
        write_ledger(new_rows)
        unhide_phase()
        remove_career_hold()
        clear_stop_if_ours(had_hold)
        msg = next_phase_message(new_rows, career)
    elif action == "skip":
        new_rows = []
        for r in rows:
            if r[0] == str(career) and r[2] == str(phase):
                while len(r) < 11:
                    r.append("")
                r[7] = "harness fault"
            new_rows.append(r)
        write_ledger(new_rows)
        hide_phase()
        remove_career_hold()
        clear_stop_if_ours(had_hold)
        msg = next_phase_message(new_rows, career)
    elif action == "rerun":
        removed = []
        new_rows = []
        for r in rows:
            if r[0] == str(career) and r[2].isdigit() and int(r[2]) >= phase:
                removed.append(r)
            else:
                new_rows.append(r)
        write_ledger(new_rows)
        hide_phase()
        remove_career_hold()
        clear_stop_if_ours(had_hold)
        msg = next_phase_message(new_rows, career)
    else:  # end
        mine = [r for r in rows if r[0] == str(career) and len(r) > 7]
        oks = [r for r in mine if r[7] == "ok" and r[2].isdigit()]
        if not oks:
            print(f"[grid-decide] REFUSED: career {career} has no ok phase to end at",
                  file=sys.stderr)
            return 1
        last_ok = max(int(r[2]) for r in oks)
        last_row = max([r for r in mine if r[2].isdigit()],
                       key=lambda r: int(r[2]))
        new_rows = [r for r in rows
                    if not (r[0] == str(career) and r[2].isdigit()
                            and int(r[2]) > last_ok)]
        if last_ok < 4:
            model = last_row[1] if len(last_row) > 1 else ""
            new_rows.append([str(career), model, str(last_ok + 1), "",
                             "—", "0", "0.00000000", "ended",
                             time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
                             "opencode", "0.0"])
        write_ledger(new_rows)
        remove_career_hold()
        clear_stop_if_ours(had_hold)
        msg = next_phase_message(new_rows, career)
    if not quiet:
        print(f"[grid-decide] {action} career {career} phase {phase}")
        print(f"[grid-decide] next grid start: {msg}")
    return 0

def self_test():
    root = os.path.join("/tmp", f"sdb-grid-decide-self-{os.getpid()}")
    shutil.rmtree(root, ignore_errors=True)
    os.makedirs(root)
    runs = os.path.join(root, "runs")
    os.makedirs(runs)
    holds_backup = os.path.join(root, "holds-backup")
    script = os.path.join(ROOT, "scripts", "grid-decide.sh")
    ledger = os.path.join(runs, ".grid-ledger.tsv")
    hold = os.path.join(runs, ".grid-hold")
    stop = os.path.join(runs, ".grid-stop.grid-ledger")
    header = ("career\tmodel\tphase\tworker\tcampaign_id\tpoints\tcost_usd\t"
              "stop\tts\tharness\tbilled_usd\n")
    def cell(cid, fault=None, hidden=False):
        d = os.path.join(runs, cid)
        os.makedirs(d, exist_ok=True)
        r = {"campaign_id": cid, "phase": 1, "points": 0.0,
             "harness_fault": fault}
        json.dump(r, open(os.path.join(d, "campaign.json"), "w"))
        if hidden:
            open(os.path.join(d, ".portal_hidden"), "w").write("stop: guard: 0 points on an ok phase\n")
    def rows(text):
        open(ledger, "w").write(header + text)
    def run(action, career=0, phase=1):
        env = os.environ.copy()
        env["SDB_GRID_HOLDS_DIR"] = holds_backup
        env["SDB_RUNS_DIR"] = runs
        env["SDB_GRID_HOLD"] = hold
        env["SDB_GRID_STOP"] = stop
        return subprocess.run([script, ledger, str(career), str(phase), action],
                              env=env, text=True, capture_output=True)
    def backups():
        if not os.path.isdir(holds_backup):
            return []
        return sorted(os.listdir(holds_backup))
    def reset():
        for n in (hold, stop):
            if os.path.isfile(n):
                os.remove(n)
        shutil.rmtree(holds_backup, ignore_errors=True)
        for d in os.listdir(runs):
            p = os.path.join(runs, d)
            if d.startswith("campaign_"):
                shutil.rmtree(p, ignore_errors=True)

    # 1) confirm on a harness_fault phase is refused (minimax phase-3 shape)
    reset()
    cell("campaign_mini_p3", fault="ticket 15: infrastructure error", hidden=True)
    rows("0\tm\t1\t1\tcampaign_mini_p1\t10.0\t0.1\tok\t2026-01-01T00:00:00Z\topencode\t0.1\n"
         "0\tm\t2\t1\tcampaign_mini_p2\t13.2\t0.9\tok\t2026-01-01T00:00:00Z\topencode\t0.9\n"
         "0\tm\t3\t2\tcampaign_mini_p3\t0.4\t0.1\tguard: x\t2026-01-01T00:00:00Z\topencode\t0.1\n")
    open(hold, "w").write("hold: career 0 phase 3: x\n")
    before = open(ledger).read()
    res = run("confirm", 0, 3)
    if res.returncode == 0:
        print("[self-test] confirm accepted a harness-fault phase", file=sys.stderr)
        return 1
    if "rerun" not in (res.stderr + res.stdout) or "skip" not in (res.stderr + res.stdout):
        print("[self-test] the harness-fault refusal does not name rerun or skip:",
              res.stderr, file=sys.stderr)
        return 1
    if open(ledger).read() != before or backups():
        print("[self-test] a refused confirm changed the ledger or made a backup", file=sys.stderr)
        return 1
    if not os.path.exists(os.path.join(runs, "campaign_mini_p3", ".portal_hidden")):
        print("[self-test] a refused confirm unhid the phase", file=sys.stderr)
        return 1
    print("[self-test] confirm on a harness-fault phase is refused (rerun or skip)")

    # 2) confirm model zero: row ok, unhidden, hold removed, STOP cleared, backups
    reset()
    cell("campaign_zero_p1", hidden=True)
    rows("0\tm\t1\t1\tcampaign_zero_p1\t0.0\t0.1\tguard: 0 points on an ok phase\t2026-01-01T00:00:00Z\topencode\t0.1\n")
    open(hold, "w").write("hold: career 0 phase 1: 0 points on an ok phase\n")
    open(stop, "w").write("STOP: career 0 m phase 1 provider fault twice\nfault: x\n")
    res = run("confirm", 0, 1)
    if res.returncode != 0:
        print("[self-test] confirm failed:", res.stderr, file=sys.stderr); return 1
    r = parse_ledger_rows(load_ledger(ledger))[0]
    if r[7] != "ok":
        print(f"[self-test] confirm did not set row ok: {r}", file=sys.stderr); return 1
    if os.path.exists(os.path.join(runs, "campaign_zero_p1", ".portal_hidden")):
        print("[self-test] confirm did not unhide the phase", file=sys.stderr); return 1
    if os.path.exists(hold):
        print("[self-test] confirm did not remove the career hold", file=sys.stderr); return 1
    if os.path.exists(stop):
        print("[self-test] confirm did not clear its career's STOP", file=sys.stderr); return 1
    bk = backups()
    if not any("ledger" in b for b in bk) or not any("hold" in b for b in bk) \
            or not any("grid-stop" in b for b in bk) or not any("portal_hidden" in b for b in bk):
        print("[self-test] confirm backups missing:", bk, file=sys.stderr); return 1
    if "continues at phase 2" not in res.stdout:
        print("[self-test] confirm did not print the next grid behaviour:", res.stdout,
              file=sys.stderr); return 1
    print("[self-test] confirm sets ok, unhides, removes hold/STOP, backs up")

    # 3) skip: row harness fault, hidden, hold removed; non-matching STOP stays
    reset()
    cell("campaign_skip_p1", hidden=False)
    rows("0\tm\t1\t1\tcampaign_skip_p1\t0.0\t0.1\tharness fault\t2026-01-01T00:00:00Z\topencode\t0.1\n")
    open(hold, "w").write("hold: career 0 phase 1 stopped: harness fault\n")
    open(stop, "w").write("STOP: career 9 other phase 1 provider fault twice\n")
    res = run("skip", 0, 1)
    if res.returncode != 0:
        print("[self-test] skip failed:", res.stderr, file=sys.stderr); return 1
    r = parse_ledger_rows(load_ledger(ledger))[0]
    if r[7] != "harness fault":
        print(f"[self-test] skip row stop: {r[7]!r}", file=sys.stderr); return 1
    if not os.path.exists(os.path.join(runs, "campaign_skip_p1", ".portal_hidden")):
        print("[self-test] skip did not hide the phase", file=sys.stderr); return 1
    if os.path.exists(hold):
        print("[self-test] skip did not remove the career hold", file=sys.stderr); return 1
    if not os.path.exists(stop):
        print("[self-test] skip cleared another career's STOP", file=sys.stderr); return 1
    if not backups():
        print("[self-test] skip wrote no backups", file=sys.stderr); return 1
    if "skips" not in res.stdout:
        print("[self-test] skip did not print the next grid behaviour:", res.stdout,
              file=sys.stderr); return 1
    print("[self-test] skip sets harness fault, hides, removes hold, keeps foreign STOP")

    # 4) rerun: remove row and later rows, hide phase, remove hold, clear own STOP
    reset()
    cell("campaign_rerun_p2", hidden=False)
    cell("campaign_rerun_p3", hidden=True)
    rows("0\tm\t1\t1\tcampaign_rerun_p1\t10.0\t0.1\tok\t2026-01-01T00:00:00Z\topencode\t0.1\n"
         "0\tm\t2\t1\tcampaign_rerun_p2\t10.0\t0.1\tguard: x\t2026-01-01T00:00:00Z\topencode\t0.1\n"
         "1\tm\t1\t2\tcampaign_other\t10.0\t0.1\tok\t2026-01-01T00:00:00Z\topencode\t0.1\n"
         "0\tm\t3\t1\tcampaign_rerun_p3\t0.0\t0.1\tguard: y\t2026-01-01T00:00:00Z\topencode\t0.1\n")
    open(hold, "w").write("hold: career 0 phase 2: x\nhold: career 1 phase 1: other\n")
    open(stop, "w").write("STOP: career 0 m phase 2 provider fault twice\n")
    res = run("rerun", 0, 2)
    if res.returncode != 0:
        print("[self-test] rerun failed:", res.stderr, file=sys.stderr); return 1
    rs = parse_ledger_rows(load_ledger(ledger))
    got = [(r[0], r[2]) for r in rs]
    if got != [("0", "1"), ("1", "1")]:
        print(f"[self-test] rerun left rows {got}", file=sys.stderr); return 1
    if not os.path.exists(os.path.join(runs, "campaign_rerun_p2", ".portal_hidden")):
        print("[self-test] rerun did not hide the phase", file=sys.stderr); return 1
    if os.path.exists(hold) and "career 1" not in open(hold).read():
        print("[self-test] rerun removed another career's hold", file=sys.stderr); return 1
    if "career 0" in open(hold).read():
        print("[self-test] rerun did not remove the career hold", file=sys.stderr); return 1
    if os.path.exists(stop):
        print("[self-test] rerun did not clear its STOP", file=sys.stderr); return 1
    if not backups():
        print("[self-test] rerun wrote no backups", file=sys.stderr); return 1
    if "continues at phase 2" not in res.stdout:
        print("[self-test] rerun did not print the next grid behaviour:", res.stdout,
              file=sys.stderr); return 1
    print("[self-test] rerun removes the row and later rows, hides, removes hold/STOP")

    # 5) end: career ends at its last ok phase; hold removed; backups
    reset()
    cell("campaign_end_p3", fault=None, hidden=True)
    rows("0\tm\t1\t1\tcampaign_end_p1\t10.0\t0.1\tok\t2026-01-01T00:00:00Z\topencode\t0.1\n"
         "0\tm\t2\t1\tcampaign_end_p2\t13.2\t0.9\tok\t2026-01-01T00:00:00Z\topencode\t0.9\n"
         "0\tm\t3\t2\tcampaign_end_p3\t0.4\t0.1\tguard: x\t2026-01-01T00:00:00Z\topencode\t0.1\n")
    open(hold, "w").write("hold: career 0 phase 3: x\n")
    res = run("end", 0, 3)
    if res.returncode != 0:
        print("[self-test] end failed:", res.stderr, file=sys.stderr); return 1
    rs = parse_ledger_rows(load_ledger(ledger))
    oks = [r for r in rs if r[0] == "0" and r[7] == "ok"]
    if [r[2] for r in oks] != ["1", "2"]:
        print(f"[self-test] end changed the ok phases: {rs}", file=sys.stderr); return 1
    if not any(r[0] == "0" and r[7] == "ended" for r in rs):
        print(f"[self-test] end wrote no ended marker: {rs}", file=sys.stderr); return 1
    if os.path.exists(hold):
        print("[self-test] end did not remove the career hold", file=sys.stderr); return 1
    if "skips" not in res.stdout and "ends" not in res.stdout:
        print("[self-test] end did not print the next grid behaviour:", res.stdout, file=sys.stderr)
        return 1
    if not backups():
        print("[self-test] end wrote no backups", file=sys.stderr); return 1
    print("[self-test] end keeps the last ok phase and skips the career next start")

    # R134 V4 (R130-5, R130-7): without SDB_GRID_HOLD the hold path the grid
    # recorded beside the ledger is used; an empty STOP and a STOP naming
    # another career survive a confirm.
    reset()
    own_hold = os.path.join(root, "own-hold")
    open(ledger + ".hold-path", "w").write(own_hold + "\n")
    cell("campaign_v4_p1", hidden=True)
    rows("0\tm\t1\t1\tcampaign_v4_p1\t0.0\t0.1\tguard: 0 points on an ok phase\t2026-01-01T00:00:00Z\topencode\t0.1\n")
    open(own_hold, "w").write("hold: career 0 phase 1: 0 points on an ok phase\n")
    open(stop, "w").write("")
    env = os.environ.copy()
    env["SDB_GRID_HOLDS_DIR"] = holds_backup
    env["SDB_RUNS_DIR"] = runs
    env.pop("SDB_GRID_HOLD", None)
    env["SDB_GRID_STOP"] = stop
    res = subprocess.run([script, ledger, "0", "1", "confirm"], env=env, text=True, capture_output=True)
    if res.returncode != 0:
        print("[self-test] V4 confirm failed:", res.stderr, file=sys.stderr); return 1
    if os.path.exists(own_hold) and "career 0" in open(own_hold).read():
        print("[self-test] V4 confirm did not use the recorded hold path", file=sys.stderr); return 1
    if not os.path.exists(stop):
        print("[self-test] V4 confirm cleared an empty STOP", file=sys.stderr); return 1
    open(stop, "w").write("stop: career 3 phase 2: harness fault\n")
    rows("0\tm\t1\t1\tcampaign_v4_p1\t0.0\t0.1\tguard: 0 points on an ok phase\t2026-01-01T00:00:00Z\topencode\t0.1\n")
    open(own_hold, "w").write("hold: career 0 phase 1: 0 points on an ok phase\n")
    res = subprocess.run([script, ledger, "0", "1", "confirm"], env=env, text=True, capture_output=True)
    if res.returncode != 0 or not os.path.exists(stop):
        print("[self-test] V4 confirm cleared another career's STOP", file=sys.stderr); return 1
    os.remove(ledger + ".hold-path")
    print("[self-test] V4: the recorded hold path is used; empty and foreign STOPs survive")


    shutil.rmtree(root, ignore_errors=True)
    print("RESULT: PASS (grid-decide self-test)")
    return 0

if "--self-test" in args:
    raise SystemExit(self_test())

if len(args) != 4:
    print("usage: scripts/grid-decide.sh <ledger> <career> <phase> confirm|skip|rerun|end",
          file=sys.stderr)
    raise SystemExit(2)
ledger, career, phase, action = args
raise SystemExit(run_decide(ledger, career, phase, action))
PY
