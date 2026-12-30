#!/usr/bin/env bash
# R123: one read-only watchdog pass over the grids, cells, verdicts, board,
# money and host; writes runs/watchdog/status.json and status.md and exits 1
# when anything needs a human.
#
#   scripts/watchdog.sh                 one pass
#   scripts/watchdog.sh --triage-check  score the triage endpoint on the known cases
#   scripts/watchdog.sh --self-test     fixtures and a stub endpoint, no network
#
# W2: each open harness/unclear verdict gets a triage DRAFT from an
# OpenAI-style endpoint (SDB_TRIAGE_URL, default the local llama-server on
# 127.0.0.1:8000; SDB_TRIAGE=0 turns it off). A draft is advisory: this
# script never writes docs/verdict-waivers.txt, a hold, a STOP or a ledger.
# It writes only under its output directory.
# R126 W1: a new ALERT runs SDB_WATCHDOG_NOTIFY (environment or .env; a
# command, unset or empty = off) once with the alert line on stdin; the
# alert text is remembered in state.json. Its command and output are never
# written to status.md.
#
# Inputs for tests (all optional): SDB_WATCHDOG_RUNS, SDB_WATCHDOG_OUT,
# SDB_WATCHDOG_PORTAL, SDB_WATCHDOG_NOW (epoch), SDB_WATCHDOG_AUDIT_JSON (a
# verdict-audit --json file), SDB_WATCHDOG_CREDITS (dollars left),
# SDB_WATCHDOG_FREE_LEFT, SDB_WATCHDOG_CI (success|failure|in_progress),
# SDB_WATCHDOG_GRIDS (lines "lanes worker_base age_min [ledger careers hold
# max_phase]"), SDB_WATCHDOG_DISK (percent), SDB_WATCHDOG_GENERATIONS (a
# generation-record fixture), SDB_TRIAGE_CASES.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export SDB_WATCHDOG_ROOT="$ROOT"

run_py() {
    python3 -I - "$@" <<'PY'
import datetime, glob, json, os, re, shutil, statistics, subprocess, sys, time, urllib.request, urllib.parse

ROOT = os.environ["SDB_WATCHDOG_ROOT"]
RUNS = os.environ.get("SDB_WATCHDOG_RUNS", os.path.join(ROOT, "runs"))
OUT = os.environ.get("SDB_WATCHDOG_OUT", os.path.join(RUNS, "watchdog"))
PORTAL = os.environ.get("SDB_WATCHDOG_PORTAL", os.path.join(ROOT, "portal"))
NOW = float(os.environ.get("SDB_WATCHDOG_NOW") or time.time())
TRIAGE_URL = os.environ.get("SDB_TRIAGE_URL", "http://127.0.0.1:8000/v1/chat/completions")
TRIAGE_ON = os.environ.get("SDB_TRIAGE", "1") != "0"
CASES = os.environ.get("SDB_TRIAGE_CASES", os.path.join(ROOT, "scripts", "triage-cases.json"))
mode = sys.argv[1] if len(sys.argv) > 1 else "pass"

def env_key(name):
    try:
        for l in open(os.path.join(ROOT, ".env")):
            if l.startswith(name + "="):
                return l.split("=", 1)[1].strip().strip('"').strip("'")
    except OSError:
        pass
    return ""

def notify_command():
    if "SDB_WATCHDOG_NOTIFY" in os.environ:
        return os.environ.get("SDB_WATCHDOG_NOTIFY", "").strip()
    return env_key("SDB_WATCHDOG_NOTIFY").strip()
os.makedirs(OUT, exist_ok=True)
STATE = os.path.join(OUT, "state.json")
try:
    state = json.load(open(STATE))
except Exception:
    state = {}
lines = []  # (check, level, message)
def add(check, level, msg, alert_id=None):
    item = {"check": check, "level": level, "msg": msg}
    if alert_id:
        item["id"] = alert_id
    lines.append(item)

# R126 W3/W4: the off-peak windows match scripts/peak-window.sh.
def model_family(model):
    mid = model[len("openrouter/"):] if model.startswith("openrouter/") else model
    if mid.startswith("minimax/"):
        return "minimax"
    if mid.startswith("deepseek/"):
        return "deepseek"
    return ""

def model_peak(fam, dt):
    if fam == "minimax":
        return 1 <= dt.hour < 15
    if fam == "deepseek":
        if dt.weekday() >= 5:
            return False
        return 1 <= dt.hour < 4 or 6 <= dt.hour < 10
    return False

def next_transition(fam, dt, want_peak):
    t = dt.replace(minute=0, second=0, microsecond=0) + datetime.timedelta(hours=1)
    for _ in range(24 * 8):
        if model_peak(fam, t) == want_peak:
            return t
        t += datetime.timedelta(hours=1)
    return None

def fmt_utc(dt):
    return dt.strftime("%Y-%m-%d %H:%M UTC")

def offpeak_window_text(model, now):
    fam = model_family(model)
    if not fam:
        return ""
    dt = datetime.datetime.fromtimestamp(now, datetime.timezone.utc)
    if model_peak(fam, dt):
        opens = next_transition(fam, dt, False)
        closes = next_transition(fam, opens, True) if opens else None
        return "off-peak window opens %s, closes %s" % (
            fmt_utc(opens), fmt_utc(closes) if closes else "?")
    closes = next_transition(fam, dt, True)
    return "off-peak window closes %s" % (fmt_utc(closes) if closes else "?")

SYS = ("You audit a benchmark. A candidate SQL server written by an AI model is graded by a "
 "harness against SQLite (the reference). For one failed ticket, decide who is at fault: "
 "MODEL (the candidate server's own bug: wrong answer, crash, lost data, bad protocol, its "
 "own build or tests), HARNESS (the grader or infrastructure failed: proxy, spawn, timeout of "
 "the harness itself, a wrong expectation), or UNCLEAR. Statements named zz_nocol are the "
 "grader's deliberate unknown-column probe; a shrunk reproduction may omit a CREATE. "
 'Answer only JSON: {"verdict":"MODEL|HARNESS|UNCLEAR","reason":"one sentence"}')

def evidence(cid, sid):
    try:
        j = json.load(open(os.path.join(RUNS, cid, "campaign.json")))
    except Exception:
        return None
    for s in j.get("stages") or []:
        if s.get("id") == sid and not s.get("passed"):
            f = s.get("failure") or {}
            return ("status: %s\nkind: %s\nline: %s\ndetail: %s\nharness_fault: %s" % (
                s.get("status"), f.get("kind"), f.get("line"), (f.get("detail") or "")[:1100],
                j.get("harness_fault")))[:1500]
    return None

# R126 W2: the finish reasons of a cell's last calls, from OpenRouter's
# generation records ($0; ids from billed.jsonl). SDB_WATCHDOG_GENERATIONS
# is the self-test fixture (id -> record); live records are cached under OUT.
GEN_CACHE_PATH = os.path.join(OUT, "generation-cache.json")
try:
    gen_cache = json.load(open(GEN_CACHE_PATH))
except Exception:
    gen_cache = {}
GEN_FIXTURE = None
if os.environ.get("SDB_WATCHDOG_GENERATIONS"):
    try:
        GEN_FIXTURE = json.load(open(os.environ["SDB_WATCHDOG_GENERATIONS"]))
    except Exception:
        GEN_FIXTURE = {}

def generation_record(gid, fixture=None):
    if fixture is not None:
        return fixture.get(gid)
    if GEN_FIXTURE is not None:
        return GEN_FIXTURE.get(gid)
    rec = gen_cache.get(gid)
    if rec is not None or not gid:
        return rec
    key = env_key("OPENROUTER_API_KEY")
    if not key:
        return None
    try:
        req = urllib.request.Request(
            "https://openrouter.ai/api/v1/generation?" + urllib.parse.urlencode({"id": gid}),
            headers={"Authorization": "Bearer " + key})
        data = json.load(urllib.request.urlopen(req, timeout=20)).get("data") or {}
        if not data.get("id"):
            return None
        rec = {k: data.get(k) for k in (
            "id", "finish_reason", "native_finish_reason", "tokens_completion",
            "native_tokens_completion", "native_tokens_reasoning")}
        gen_cache[gid] = rec
        return rec
    except Exception:
        return None

def session_calls(cid, fixture=None):
    base = os.path.join(RUNS, cid)
    bills = []
    try:
        for raw in open(os.path.join(base, "billed.jsonl"), errors="replace"):
            raw = raw.strip()
            if not raw:
                continue
            try:
                b = json.loads(raw)
            except Exception:
                continue
            if b.get("id"):
                bills.append(b["id"])
    except OSError:
        pass
    if not bills:
        return []
    # The session's last calls; a round's end is the last billed call of
    # each [BILLED] N call(s) block, plus the final call.
    round_ends = set()
    try:
        cum = 0
        for raw in open(os.path.join(base, "live.log"), errors="replace"):
            m = re.search(r"\[BILLED\]\s+(\d+)\s+call\(s\)", raw)
            if not m:
                continue
            cum += int(m.group(1))
            if 1 <= cum <= len(bills):
                round_ends.add(bills[cum - 1])
    except OSError:
        pass
    round_ends.add(bills[-1])
    calls = []
    for gid in bills[-5:]:
        rec = generation_record(gid, fixture)
        if not rec:
            continue
        finish = rec.get("finish_reason") or rec.get("native_finish_reason") or "?"
        nfinish = rec.get("native_finish_reason")
        cap_tokens = rec.get("native_tokens_completion") or rec.get("tokens_completion") or 0
        calls.append({
            "id": gid, "finish_reason": finish, "native_finish_reason": nfinish,
            "tokens_completion": rec.get("tokens_completion"),
            "native_tokens_completion": rec.get("native_tokens_completion"),
            "cap_tokens": int(cap_tokens or 0),
            "length": finish == "length" or nfinish == "length",
            "round_end": gid in round_ends,
        })
    return calls

def finish_text(calls):
    if not calls:
        return ""
    out = ["Finish reasons of the session's last calls (OpenRouter generation records):"]
    for c in calls:
        line = "- call %s: finish_reason=%s" % (c["id"], c["finish_reason"])
        if c.get("native_finish_reason"):
            line += " native_finish_reason=%s" % c["native_finish_reason"]
        if c.get("cap_tokens"):
            line += " completion_tokens=%d" % c["cap_tokens"]
        if c["length"]:
            line += " (LENGTH STOP at %d tokens%s)" % (
                c["cap_tokens"], ", round end" if c["round_end"] else "")
        elif c["round_end"]:
            line += " (round end)"
        out.append(line)
    return "\n".join(out)

def cap_reason(calls):
    caps = [c for c in calls if c["length"] and c["round_end"]]
    if not caps:
        return ""
    c = caps[0]
    return "last call %s ended finish_reason length at %d tokens (round end)%s" % (
        c["id"], c["cap_tokens"],
        "" if len(caps) == 1 else "; %d length stops at round ends" % len(caps))

def length_note(calls):
    caps = [c for c in calls if c["length"]]
    return ", ".join(
        "%s at %d tokens%s" % (c["id"], c["cap_tokens"],
                               " round end" if c["round_end"] else "")
        for c in caps)

def triage(cid, sid, generations=None):
    ev = evidence(cid, sid)
    if ev is None:
        return {"verdict": "?", "reason": "no evidence in campaign.json"}
    calls = session_calls(cid, generations)
    fin = finish_text(calls)
    if fin:
        ev = ev + "\n" + fin
    reason = cap_reason(calls)
    body = {"messages": [{"role": "system", "content": SYS},
                         {"role": "user", "content": "Ticket %d of a failed phase:\n%s" % (sid, ev)}],
            "max_tokens": 160, "temperature": 0,
            "chat_template_kwargs": {"enable_thinking": False}}
    req = urllib.request.Request(TRIAGE_URL, data=json.dumps(body).encode(),
                                 headers={"Content-Type": "application/json"})
    try:
        d = json.load(urllib.request.urlopen(req, timeout=180))
        out = (d["choices"][0]["message"].get("content") or "").strip()
        try:
            result = json.loads(out[out.index("{"):out.rindex("}") + 1])
        except Exception:
            result = {"verdict": "?", "reason": out[:150]}
    except Exception:
        if not reason:
            raise
        result = {"verdict": "possible harness cap", "reason": reason}
    if reason:
        return {"verdict": "possible harness cap", "reason": reason}
    return result

if mode == "triage-check":
    cases = json.load(open(CASES))
    ok = 0
    for c in cases:
        try:
            got = triage(c["campaign"], c["stage"], c.get("generations")).get("verdict")
        except Exception as e:
            got = "unavailable (%s)" % e.__class__.__name__
        hit = got == c["verdict"]
        ok += hit
        print("%-5s want %-7s got %-7s %s" % ("OK" if hit else "WRONG", c["verdict"], got, c.get("note", "")))
    good = ok >= len(cases) - 1
    json.dump({"score": ok, "of": len(cases), "reliable": good, "time": NOW},
              open(os.path.join(OUT, "triage-check.json"), "w"))
    json.dump(gen_cache, open(GEN_CACHE_PATH, "w"))
    print("score %d/%d%s" % (ok, len(cases), "" if good else " (drafts marked unreliable)"))
    sys.exit(0 if good else 1)

# ---- Grids: holds, STOPs, non-ok rows newer than the last pass.
last = float(state.get("last_pass") or (NOW - 6 * 3600))
# A hold or STOP is an ALERT when it appeared since the last pass; one that
# was already there (an operator's standing hold) stays an INFO line, and a
# rotated copy (`.<UTC stamp>` suffix) is an archive, not a state.
for f in sorted(glob.glob(os.path.join(RUNS, ".grid-hold*")) + glob.glob(os.path.join(RUNS, ".grid-stop.*"))):
    if re.search(r"\.\d{8}T\d{6}Z$", f):
        continue
    first = (open(f).readline().strip() or "(empty)")[:160]
    # A hold the grid wrote ("hold: ...", a guard or a fault) waits for a
    # decision: it stays an ALERT until resolved. An operator's own standing
    # hold or an old STOP is INFO unless it is new.
    grid_hold = os.path.basename(f).startswith(".grid-hold") and first.startswith("hold:") \
        and "operator" not in first
    level = "ALERT" if (grid_hold or os.path.getmtime(f) > last) else "INFO"
    kind = "stop" if ".grid-stop." in os.path.basename(f) else "hold"
    add("grids", level, "%s: %s" % (os.path.basename(f), first),
        alert_id="grids:%s:%s" % (kind, os.path.basename(f)))
for led in sorted(glob.glob(os.path.join(RUNS, ".grid-*-ledger.tsv"))):
    for row in open(led).read().splitlines()[1:]:
        p = row.split("\t")
        if len(p) < 9 or p[7] == "ok":
            continue
        try:
            ts = datetime.datetime.fromisoformat(p[8].replace("Z", "+00:00")).timestamp()
        except Exception:
            continue
        if ts > last:
            add("grids", "ALERT", "%s: %s phase %s stopped '%s'" % (os.path.basename(led), p[1], p[2], p[7]),
                alert_id="grids:ledger:%s:%s:%s" % (os.path.basename(led), p[0], p[2]))

# ---- Cells: running ones, their life and pace.
def status(d):
    try:
        return json.load(open(os.path.join(d, "status.json")))
    except Exception:
        return {}
def health(d):
    try:
        return json.load(open(os.path.join(d, "health.json")))
    except Exception:
        return {}
cells = [d for d in glob.glob(os.path.join(RUNS, "campaign_*")) if os.path.isdir(d)]
running = []
for d in cells:
    if os.path.exists(os.path.join(d, "campaign.json")):
        continue
    # R134 V5: a hidden cell (a killed or stopped partial phase) is not live.
    if os.path.exists(os.path.join(d, ".portal_hidden")):
        continue
    if status(d).get("state") != "running" or NOW - os.path.getmtime(d) > 24 * 3600:
        continue
    log = os.path.join(d, "live.log")
    idle = NOW - os.path.getmtime(log) if os.path.exists(log) else 1e9
    if idle > 20 * 60:
        add("cells", "ALERT", "%s: no log activity for %d min" % (os.path.basename(d), idle // 60),
            alert_id="cells:quiet:%s" % os.path.basename(d))
    else:
        running.append(d)
def model_of(d):
    m = re.match(r"campaign_sdb-sql_(.+)_\d{8}_\d{6}_w\d+$", os.path.basename(d))
    return m.group(1) if m else os.path.basename(d)
finished_p50 = {}
for d in cells:
    if os.path.exists(os.path.join(d, "campaign.json")):
        p50 = health(d).get("turn_secs_p50")
        if p50:
            finished_p50.setdefault(model_of(d), []).append(float(p50))
for d in running:
    h = health(d)
    base = finished_p50.get(model_of(d))
    if base and (h.get("turns") or 0) >= 20 and h.get("turn_secs_p50"):
        med = statistics.median(base)
        if float(h["turn_secs_p50"]) > 2.5 * med:
            add("cells", "ALERT", "%s: %.0f s a turn, %.1fx its finished median %.0f s" % (
                os.path.basename(d), h["turn_secs_p50"], h["turn_secs_p50"] / med, med),
                alert_id="cells:slow:%s" % os.path.basename(d))
add("cells", "INFO", "%d running" % len(running))

# ---- Lanes: why an idle lane is idle (R125 G1 shared queue).
def resolve_grid_path(arg, cwd):
    if not arg:
        return None
    if os.path.isabs(arg):
        return arg
    p = os.path.join(cwd or ROOT, arg)
    if os.path.exists(p):
        return p
    return os.path.join(ROOT, arg)

def parse_grid_args(pid, args, age):
    def arg(name, default=None):
        m = re.search(r"--%s\s+(\S+)" % re.escape(name), args)
        return m.group(1) if m else default
    lanes = int(arg("lanes", "1"))
    wb = int(arg("worker-base", "1"))
    max_phase = int(arg("max-phase", "4"))
    try:
        cwd = os.readlink("/proc/%s/cwd" % pid)
    except OSError:
        cwd = ROOT
    ledger_arg = arg("ledger")
    if ledger_arg:
        ledger = resolve_grid_path(ledger_arg, cwd)
    elif "--rehearsal" in args:
        ledger = os.path.join(RUNS, ".grid-rehearsal-ledger.tsv")
    else:
        ledger = os.path.join(RUNS, ".grid-ledger.tsv")
    hold_arg = arg("hold")
    hold = resolve_grid_path(hold_arg, cwd) if hold_arg else os.path.join(RUNS, ".grid-hold")
    careers = resolve_grid_path(arg("careers"), cwd)
    return {"lanes": lanes, "wb": wb, "age": age, "ledger": ledger,
            "careers": careers, "hold": hold, "max_phase": max_phase}

grids = os.environ.get("SDB_WATCHDOG_GRIDS")
grid_items = []
if grids is None:
    try:
        ps = subprocess.run(["ps", "-eo", "pid=,etimes=,args="], capture_output=True, text=True).stdout
        oldest = {}
        for l in ps.splitlines():
            m = re.match(r"\s*(\d+)\s+(\d+)\s+(?:(?:\S*/)?bash\s+)?(?:\S*/)?scripts/grid\.sh\s+(.*)", l)
            if not m:
                continue
            pid, age, args = int(m.group(1)), int(m.group(2)) // 60, m.group(3)
            if "--self-test" in args or "--rehearsal" in args:
                continue
            item = parse_grid_args(pid, args, age)
            key = (item["lanes"], item["wb"], item["ledger"])
            if key not in oldest or age > oldest[key]["age"]:
                oldest[key] = item
        grid_items = list(oldest.values())
    except Exception:
        grid_items = []
else:
    for g in [l for l in grids.splitlines() if l.strip()]:
        parts = g.split()
        lanes, wb, age = int(parts[0]), int(parts[1]), int(parts[2])
        item = {"lanes": lanes, "wb": wb, "age": age, "ledger": None,
                "careers": None, "hold": None, "max_phase": 4}
        if len(parts) >= 6:
            item["ledger"] = resolve_grid_path(parts[3], ROOT)
            item["careers"] = resolve_grid_path(parts[4], ROOT)
            item["hold"] = resolve_grid_path(parts[5], ROOT)
            if len(parts) >= 7:
                item["max_phase"] = int(parts[6])
        grid_items.append(item)

def ledger_latest(ledger):
    latest = {}
    try:
        rows = open(ledger, errors="replace").read().splitlines()[1:]
    except OSError:
        return latest
    for row in rows:
        p = row.split("\t")
        if len(p) < 8 or not p[0].isdigit():
            continue
        try:
            ph = int(p[2] or 0)
        except ValueError:
            continue
        idx = int(p[0])
        if idx not in latest or ph >= latest[idx][0]:
            latest[idx] = (ph, p[4] if len(p) > 4 else "", p[7])
    return latest

def grid_career_models(ledger, careers_path):
    path = ledger + ".careers"
    if not os.path.isfile(path):
        path = careers_path
    models = []
    try:
        for raw in open(path, errors="replace"):
            raw = raw.strip()
            if raw and not raw.startswith("#"):
                models.append(raw.split()[0])
    except OSError:
        pass
    return models

def hold_state(hold_path):
    career_holds = set()
    shared = False
    try:
        st = os.stat(hold_path)
        raw = open(hold_path, errors="replace").read().splitlines()
        if st.st_size == 0:
            shared = True
    except OSError:
        return set(), False
    for line in raw:
        if not line.strip():
            continue
        m = re.match(r"^hold:\s+career\s+(\d+)(?:\s|$)", line)
        if m:
            career_holds.add(int(m.group(1)))
        else:
            shared = True
    return career_holds, shared

def idle_reason(item, live):
    ledger = item["ledger"]
    models = grid_career_models(ledger, item["careers"])
    latest = ledger_latest(ledger)
    claims = set()
    try:
        for name in os.listdir(ledger + ".running"):
            m = re.fullmatch(r"career-(\d+)", name)
            if m:
                claims.add(int(m.group(1)))
    except OSError:
        pass
    career_holds, shared_hold = hold_state(item["hold"])
    dt = datetime.datetime.fromtimestamp(NOW, datetime.timezone.utc)
    runnable, offpeak, held = [], [], []
    for idx, model in enumerate(models):
        if idx in claims:
            continue
        ph, cid, stop = latest.get(idx, (0, "", ""))
        if ph:
            if stop != "ok":
                continue
            start = ph + 1
        else:
            start = 1
        if start > item["max_phase"]:
            continue
        if shared_hold or idx in career_holds:
            held.append((idx, model))
            continue
        fam = model_family(model)
        # R160 M2: a phase starts only with 6 off-peak hours ahead.
        fits = lambda t: not any(model_peak(fam, t + datetime.timedelta(hours=h)) for h in range(7))
        if fam and not fits(dt):
            hour = dt.replace(minute=0, second=0, microsecond=0)
            later = (hour + datetime.timedelta(hours=h) for h in range(1, 24 * 8))
            offpeak.append((idx, model, next((t for t in later if fits(t)), None)))
        else:
            runnable.append((idx, model))
    return runnable, offpeak, held

for item in grid_items:
    lanes, wb, age = item["lanes"], item["wb"], item["age"]
    live = sum(1 for d in running if any(d.endswith("_w%d" % w) for w in range(wb, wb + lanes)))
    if live >= lanes:
        continue
    head = "a %d-lane grid (workers %d-%d, up %d min) runs %d cell(s)" % (
        lanes, wb, wb + lanes - 1, age, live)
    idle = lanes - live
    if item["ledger"] and item["careers"]:
        runnable, offpeak, held = idle_reason(item, live)
        if runnable:
            idx, model = runnable[0]
            add("lanes", "ALERT", "%s: %d lane(s) idle while career %d (%s) could run" % (
                head, idle, idx, model),
                alert_id="lanes:runnable:%s:%s" % (os.path.basename(item["ledger"]), idx))
        elif offpeak:
            idx, model, opens = min(offpeak, key=lambda x: x[2] or datetime.datetime.max.replace(tzinfo=datetime.timezone.utc))
            add("lanes", "INFO", "%s: %d lane(s) idle; career %d (%s) waits for an off-peak window (starts %s)" % (
                head, idle, idx, model, fmt_utc(opens) if opens else "?"))
        elif held:
            add("lanes", "INFO", "%s: %d lane(s) idle, waiting on a hold (see Decisions)" % (head, idle))
        else:
            add("lanes", "INFO", "%s: %d lane(s) idle, no careers left" % (head, idle))
    elif lanes > 1 and live <= 1 and age > 45:
        add("lanes", "ALERT", "%s: a canary that never opened the lanes, a lane ended by a guard, or an off-peak wait (see its journal)" % head,
            alert_id="lanes:fallback:%d:%d" % (lanes, wb))
    else:
        add("lanes", "INFO", head)

# ---- Verdicts, each with a triage draft.
aj = os.environ.get("SDB_WATCHDOG_AUDIT_JSON")
try:
    if aj:
        audit = json.load(open(aj))
    else:
        # Only the current rules: older seasons' open verdicts are history.
        rules = re.search(r'RULES_VERSION: &str = "([^"]+)"',
                          open(os.path.join(ROOT, "src", "report", "rules.rs")).read()).group(1)
        out = subprocess.run([os.path.join(ROOT, "scripts", "verdict-audit.sh"), "--json",
                              "--runs-dir", RUNS, "--rules", rules],
                             capture_output=True, text=True, timeout=900).stdout
        audit = json.loads(out)
    open_f = [f for f in audit.get("findings") or []
              if f.get("verdict") in ("harness", "unclear") and not f.get("waived") and f.get("stage") is not None]
except Exception as e:
    open_f = []
    add("verdicts", "ALERT", "the audit did not run: %s" % e, alert_id="verdicts:audit")
cache_p = os.path.join(OUT, "triage-cache.json")
try:
    cache = json.load(open(cache_p))
except Exception:
    cache = {}
try:
    reliable = json.load(open(os.path.join(OUT, "triage-check.json"))).get("reliable", True)
except Exception:
    reliable = True
drafts = []
for f in open_f:
    key = "%s:%s" % (f["campaign"], f["stage"])
    calls = session_calls(f["campaign"])
    reason = cap_reason(calls)
    draft = cache.get(key)
    if draft is None and TRIAGE_ON:
        try:
            draft = triage(f["campaign"], f["stage"])
            cache[key] = draft
        except Exception:
            draft = None
    if reason:
        # R126 W2: a length stop at a round's end is never reported as a
        # model verdict, cached or fresh.
        draft = {"verdict": "possible harness cap", "reason": reason}
        cache[key] = draft
    if not TRIAGE_ON:
        note = "triage: off"
    elif reason:
        note = "possible harness cap: %s" % reason
    elif draft is None:
        note = "triage: unavailable"
    else:
        note = "triage draft, not a verdict%s: %s, %s" % (
            "" if reliable else " (UNRELIABLE: the last triage check failed)",
            draft.get("verdict"), (draft.get("reason") or "")[:160])
    lnote = length_note(calls)
    if lnote and not reason:
        note += "; length stop: %s" % lnote
    add("verdicts", "ALERT", "%s ticket %s: %s (%s)" % (f["campaign"], f["stage"], f["verdict"], note),
        alert_id="verdicts:%s:%s" % (f["campaign"], f["stage"]))
    drafts.append({"campaign": f["campaign"], "stage": f["stage"], "audit": f["verdict"],
                   "draft": draft, "note": note, "length_stops": lnote})
json.dump(cache, open(cache_p, "w"))
json.dump(gen_cache, open(GEN_CACHE_PATH, "w"))
if not open_f:
    add("verdicts", "OK", "no open verdict")

# ---- Board.
idx = os.path.join(PORTAL, "index.html")
fin = [os.path.getmtime(os.path.join(d, "campaign.json")) for d in cells
       if os.path.exists(os.path.join(d, "campaign.json"))]
if os.path.exists(idx):
    html = open(idx, errors="replace").read()
    newest = max(fin) if fin else 0
    if newest - os.path.getmtime(idx) > 2 * 3600:
        add("board", "ALERT", "portal/index.html is %d h older than the newest finished cell" % ((newest - os.path.getmtime(idx)) // 3600),
            alert_id="board:stale")
    elif re.search(r"Careers\s*(<[^>]*>\s*)*0\s*(<[^>]*>\s*)*across", html) and fin:
        add("board", "ALERT", "the board lists 0 careers while finished cells exist", alert_id="board:zero")
    else:
        add("board", "OK", "fresh")
else:
    add("board", "ALERT", "no portal/index.html", alert_id="board:missing")

# ---- Money and quota (no key value is ever printed).
def api(path):
    req = urllib.request.Request("https://openrouter.ai/api/v1/" + path,
                                 headers={"Authorization": "Bearer " + env_key("OPENROUTER_API_KEY")})
    return json.load(urllib.request.urlopen(req, timeout=20))["data"]
try:
    left = os.environ.get("SDB_WATCHDOG_CREDITS")
    if left is None:
        d = api("credits")
        left = float(d["total_credits"]) - float(d["total_usage"])
    left = float(left)
    add("money", "ALERT" if left < 10 else "OK", "credit left $%.2f" % left, alert_id="money:credit")
except Exception as e:
    add("money", "INFO", "credit not read (%s)" % e.__class__.__name__)
if any(":free" in os.path.basename(d) or "_free_" in os.path.basename(d) for d in running):
    try:
        fl = os.environ.get("SDB_WATCHDOG_FREE_LEFT")
        fl = int(fl) if fl is not None else int(api("key")["free_model_daily_requests"]["remaining"])
        add("money", "ALERT" if fl < 100 else "OK", "free requests left today: %d" % fl, alert_id="money:free")
    except Exception as e:
        add("money", "INFO", "free quota not read (%s)" % e.__class__.__name__)

# ---- Host.
disk = os.environ.get("SDB_WATCHDOG_DISK")
pct = float(disk) if disk else 100.0 * (lambda u: u.used / u.total)(shutil.disk_usage(ROOT))
add("host", "ALERT" if pct > 90 else "OK", "disk %.0f%% used" % pct, alert_id="host:disk")
ci = os.environ.get("SDB_WATCHDOG_CI")
if ci is None:
    try:
        r = subprocess.run(["gh", "run", "list", "--branch", "master", "--limit", "1", "--json",
                            "status,conclusion"], cwd=ROOT, capture_output=True, text=True, timeout=30)
        run = (json.loads(r.stdout or "[]") or [{}])[0]
        ci = run.get("conclusion") or run.get("status") or "unknown"
    except Exception:
        ci = "unknown"
add("host", "ALERT" if ci == "failure" else "OK" if ci == "success" else "INFO", "CI on master: %s" % ci, alert_id="host:ci")

# ---- Decisions: every hold with its age, cause, grid-decide commands and
# an off-peak window's closing time (R126 W4).
def display_path(path):
    if not path:
        return "<ledger>"
    try:
        rel = os.path.relpath(path, ROOT)
        if not rel.startswith(".."):
            return rel
    except Exception:
        pass
    return path

def age_text(seconds):
    mins = int(max(0, seconds) // 60)
    if mins < 60:
        return "%d min" % mins
    hours, rem = divmod(mins, 60)
    if hours < 48:
        return "%d h%s" % (hours, " %d min" % rem if rem else "")
    return "%d d" % (hours // 24)

def ledger_rows_for(ledgers, career, phase):
    for led in sorted(ledgers, key=lambda p: os.path.getmtime(p), reverse=True):
        try:
            raw = open(led, errors="replace").read().splitlines()[1:]
        except OSError:
            continue
        hit = None
        for row in raw:
            p = row.split("\t")
            if len(p) >= 8 and p[0] == str(career) and p[2] == str(phase):
                hit = (led, p)
        if hit:
            return hit
    return None, None

def prior_ok(ledger, career, phase):
    try:
        raw = open(ledger, errors="replace").read().splitlines()[1:]
    except OSError:
        return False
    for row in raw:
        p = row.split("\t")
        if len(p) >= 8 and p[0] == str(career) and p[7] == "ok":
            try:
                if int(p[2]) < int(phase):
                    return True
            except ValueError:
                pass
    return False

def parse_decision_hold(line):
    m = re.match(r"^hold:\s+career\s+(\d+)\s+phase\s+(\d+)\s+stopped:\s*(.*)$", line)
    if m:
        return int(m.group(1)), int(m.group(2)), m.group(3).strip(), True
    m = re.match(r"^hold:\s+career\s+(\d+)\s+phase\s+(\d+)\s*:\s*(.*)$", line)
    if m:
        return int(m.group(1)), int(m.group(2)), m.group(3).strip(), False
    return None

def build_decisions():
    ledgers = sorted(set(glob.glob(os.path.join(RUNS, ".grid-*-ledger.tsv"))
                         + glob.glob(os.path.join(RUNS, ".grid-ledger.tsv"))))
    decisions = []
    for f in sorted(glob.glob(os.path.join(RUNS, ".grid-hold*"))):
        if re.search(r"\.\d{8}T\d{6}Z$", f):
            continue
        try:
            raw_lines = open(f, errors="replace").read().splitlines()
            mtime = os.path.getmtime(f)
        except OSError:
            continue
        if not raw_lines:
            raw_lines = [""]
        for line in raw_lines:
            if not line.strip() and len(raw_lines) > 1:
                continue
            age = age_text(NOW - mtime)
            parsed = parse_decision_hold(line.strip())
            if not parsed:
                text = line.strip() or "(empty hold file)"
                if text.startswith("hold: "):
                    text = text[6:]
                kind = "operator hold" if not text.startswith(("provider fault", "infra:", "balance", "billed")) else "shared hold"
                decisions.append({
                    "file": os.path.basename(f), "kind": kind, "age": age,
                    "career": None, "phase": None, "cause": text[:200],
                    "model": "", "offpeak": "", "commands": [],
                })
                continue
            career, phase, cause, stopped = parsed
            led, fields = ledger_rows_for(ledgers, career, phase)
            model = ""
            campaign_id = ""
            if fields:
                model = fields[1]
                campaign_id = fields[4] if len(fields) > 4 else ""
            fault = None
            if campaign_id and campaign_id not in ("—", "-"):
                try:
                    cj = json.load(open(os.path.join(RUNS, campaign_id, "campaign.json")))
                    fault = cj.get("harness_fault")
                    if not model:
                        model = cj.get("model") or ""
                except Exception:
                    pass
            harness = (bool(fault)
                       or "harness fault" in cause.lower()
                       or (fields and len(fields) > 7 and fields[7] == "harness fault"))
            if harness:
                kind = "harness-fault hold"
                actions = ["skip", "rerun"]
            elif stopped:
                kind = "stopped hold"
                actions = ["rerun"]
            else:
                kind = "guard hold"
                actions = ["confirm", "rerun"]
            if led and prior_ok(led, career, phase):
                actions.append("end")
            cmds = [f"scripts/grid-decide.sh {display_path(led or (ledgers[0] if len(ledgers) == 1 else None))} "
                    f"{career} {phase} {a}" for a in actions]
            offpeak = offpeak_window_text(model, NOW) if model_family(model) else ""
            decisions.append({
                "file": os.path.basename(f), "kind": kind, "age": age,
                "career": career, "phase": phase, "cause": cause[:200],
                "model": model, "offpeak": offpeak, "commands": cmds,
            })
    return decisions

decisions = build_decisions()
alerts = [l for l in lines if l["level"] == "ALERT"]
stamp = datetime.datetime.fromtimestamp(NOW, datetime.timezone.utc).strftime("%Y-%m-%d %H:%M UTC")
json.dump({"time": stamp, "alerts": len(alerts), "lines": lines, "triage": drafts,
           "decisions": decisions},
          open(os.path.join(OUT, "status.json"), "w"), indent=1)
with open(os.path.join(OUT, "status.md"), "w") as f:
    f.write("# Watchdog %s: %s\n\n" % (stamp, "%d alert(s)" % len(alerts) if alerts else "all clear"))
    for l in lines:
        f.write("- %s %s: %s\n" % (l["level"], l["check"], l["msg"]))
    f.write("\n## Decisions\n\n")
    if not decisions:
        f.write("No pending decisions.\n")
    for d in decisions:
        if d["career"] is not None:
            text = "- %s: career %d phase %d, age %s, cause: %s" % (
                d["kind"], d["career"], d["phase"], d["age"], d["cause"])
        else:
            text = "- %s: %s, age %s, cause: %s" % (
                d["kind"], d["file"], d["age"], d["cause"])
        if d.get("model"):
            text += ", model: %s" % d["model"]
        if d.get("offpeak"):
            text += ", %s" % d["offpeak"]
        f.write(text + "\n")
        for cmd in d["commands"]:
            f.write("  - `%s`\n" % cmd)
# R126-1: deduplicate on each alert's stable id, prune ids that are no
# longer alerting (so a recurrence pushes again), and push the full current
# alert text.
raw_notified = state.get("notified")
if not isinstance(raw_notified, dict):
    raw_notified = {}
current = {}
for l in alerts:
    aid = l.get("id") or ("%s:%s" % (l["check"], l["msg"]))
    if aid not in current:
        current[aid] = "[watchdog] %s %s: %s" % (l["level"], l["check"], l["msg"])
notified = {k: v for k, v in raw_notified.items() if k in current}
notify_cmd = notify_command()
if notify_cmd:
    for aid, alert_text in current.items():
        if aid in notified:
            continue
        try:
            subprocess.run(notify_cmd, shell=True, input=alert_text + "\n", text=True,
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=30)
        except Exception:
            pass
        notified[aid] = {"text": alert_text, "since": NOW}
state["last_pass"] = NOW
state["notified"] = notified
json.dump(state, open(STATE, "w"))
for l in lines:
    if l["level"] != "OK":
        print("[watchdog] %s %s: %s" % (l["level"], l["check"], l["msg"]))
print("[watchdog] %s" % ("%d alert(s)" % len(alerts) if alerts else "all clear"))
sys.exit(1 if alerts else 0)
PY
}

self_test() {
    local dir rc out stub_pid port
    dir="$(mktemp -d)"
    # shellcheck disable=SC2064
    trap "rm -rf '$dir'; [[ -n \"\${stub_pid:-}\" ]] && kill \$stub_pid 2>/dev/null || true" RETURN
    local runs="$dir/runs" portal="$dir/portal" now
    now=$(date +%s)
    mkdir -p "$runs" "$portal"
    # A stub triage endpoint: MODEL for everything, unless the ticket text
    # names a proxy or a spawn failure.
    port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
    python3 -I - "$port" "${STUB_MODE:-smart}" "$dir/prompts.log" >/dev/null 2>&1 <<'PY' &
import http.server, json, sys
port, mode = int(sys.argv[1]), sys.argv[2]
prompts_log = sys.argv[3] if len(sys.argv) > 3 else ""
class H(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        text = body["messages"][-1]["content"]
        if prompts_log:
            with open(prompts_log, "a") as pf:
                pf.write(text + "\n---\n")
        v = "HARNESS" if mode == "smart" and ("proxy" in text or "spawn" in text) else "MODEL"
        out = json.dumps({"choices": [{"message": {"content": json.dumps({"verdict": v, "reason": "stub"})}}]})
        self.send_response(200); self.send_header("Content-Type", "application/json"); self.end_headers()
        self.wfile.write(out.encode())
    def log_message(self, *a): pass
http.server.HTTPServer(("127.0.0.1", port), H).serve_forever()
PY
    stub_pid=$!
    sleep 0.5
    # Fixtures: a hold, a STOP, a non-ok row, a stale running cell, a slow
    # running cell (against a finished one), a clean running cell, a board.
    echo "hold: career 4 phase 2: health: billed ratio 2.70" > "$runs/.grid-hold-x"
    touch -d "@$((now - 1800))" "$runs/.grid-hold-x"
    echo "hold: career 0 phase 2 stopped: harness fault" > "$runs/.grid-hold-hf"
    touch -d "@$((now - 120))" "$runs/.grid-hold-hf"
    echo "STOP: career 1 phase 4 faulted twice" > "$runs/.grid-stop.grid-x-ledger"
    printf 'career\tmodel\tphase\tworker\tcampaign_id\tpoints\tcost_usd\tstop\tts\tharness\tbilled_usd\n0\tm\t2\t1\tc\t0\t0\tharness fault\t%s\topencode\t0\n' \
        "$(date -u -d @"$now" +%FT%TZ)" > "$runs/.grid-x-ledger.tsv"
    printf '4\topenrouter/minimax/minimax-m3.1-flash\t1\t1\tc\t10\t0.1\tok\t2026-12-16T00:00:00Z\topencode\t0.1\n4\topenrouter/minimax/minimax-m3.1-flash\t2\t1\tc\t0\t0\tguard: health: billed ratio 2.70\t%s\topencode\t0\n' \
        "$(date -u -d @"$now" +%FT%TZ)" >> "$runs/.grid-x-ledger.tsv"
    mk() { mkdir -p "$runs/$1"; echo "$2" > "$runs/$1/status.json"; [[ -n "${3:-}" ]] && echo "$3" > "$runs/$1/health.json"; : > "$runs/$1/live.log"; }
    mk campaign_sdb-sql_m_slow_20261213_010101_w1 '{"state":"running"}' '{"turns":40,"turn_secs_p50":100}'
    mk campaign_sdb-sql_m_slow_20261212_010101_w1 '{"state":"done"}' '{"turns":40,"turn_secs_p50":20}'
    echo '{"stages":[{"id":3,"passed":false,"status":"failed","failure":{"kind":"own_stage","line":"billing proxy exited mid-run"}}],"harness_fault":"billing proxy exited mid-run"}' \
        > "$runs/campaign_sdb-sql_m_slow_20261212_010101_w1/campaign.json"
    mk campaign_sdb-sql_m_ok_20261213_010101_w2 '{"state":"running"}' '{"turns":40,"turn_secs_p50":20}'
    mk campaign_sdb-sql_m_stale_20261213_010101_w3 '{"state":"running"}'
    touch -d "@$((now - 3600))" "$runs/campaign_sdb-sql_m_stale_20261213_010101_w3/live.log"
    # R134 V5: a hidden quiet cell (a stopped partial phase) is not an ALERT.
    mk campaign_sdb-sql_m_hidden_20261213_010101_w4 '{"state":"running"}'
    touch -d "@$((now - 3600))" "$runs/campaign_sdb-sql_m_hidden_20261213_010101_w4/live.log"
    echo 'stop: max C ended by the operator' > "$runs/campaign_sdb-sql_m_hidden_20261213_010101_w4/.portal_hidden"
    echo '<html>Careers <b>0</b> across 0 models</html>' > "$portal/index.html"
    # R126 W2: a nemotron-shaped cell whose last call (a round end) ended
    # finish_reason length at 8192 tokens.
    nem="campaign_sdb-sql_openrouter_nvidia_nemotron-3.5-super-vl_20261214_165213_w3"
    mkdir -p "$runs/$nem"
    echo '{"stages":[{"id":0,"passed":false,"status":"failed","failure":{"kind":"own_stage","line":"own stage: [LANG] the server is not a Rust program: no Cargo.toml at the workspace root","detail":"no Cargo.toml"}}],"harness_fault":null}' \
        > "$runs/$nem/campaign.json"
    printf '{"id":"gen-w2-first","cost":0.001}\n{"id":"gen-w2-last","cost":0.002}\n' \
        > "$runs/$nem/billed.jsonl"
    printf '[BILLED] 2 call(s), $0.002\n' > "$runs/$nem/live.log"
    cat > "$dir/generations.json" <<'JSON'
{"gen-w2-first":{"id":"gen-w2-first","finish_reason":"tool_calls","native_finish_reason":"tool_calls","tokens_completion":100,"native_tokens_completion":120},
 "gen-w2-last":{"id":"gen-w2-last","finish_reason":"length","native_finish_reason":"length","tokens_completion":8542,"native_tokens_completion":8192}}
JSON
    echo "{\"findings\":[{\"campaign\":\"campaign_sdb-sql_m_slow_20261212_010101_w1\",\"stage\":3,\"verdict\":\"unclear\",\"waived\":false},{\"campaign\":\"$nem\",\"stage\":0,\"verdict\":\"unclear\",\"waived\":false},{\"campaign\":\"x\",\"stage\":5,\"verdict\":\"unclear\",\"waived\":true}]}" > "$dir/audit.json"
    export SDB_WATCHDOG_RUNS="$runs" SDB_WATCHDOG_OUT="$dir/out" SDB_WATCHDOG_PORTAL="$portal" \
        SDB_WATCHDOG_NOW="$now" SDB_WATCHDOG_AUDIT_JSON="$dir/audit.json" SDB_WATCHDOG_CREDITS=5 \
        SDB_WATCHDOG_CI=failure SDB_WATCHDOG_DISK=95 SDB_WATCHDOG_GRIDS="3 1 60" \
        SDB_WATCHDOG_GENERATIONS="$dir/generations.json" \
        SDB_WATCHDOG_NOTIFY="" \
        SDB_TRIAGE_URL="http://127.0.0.1:$port/v1/chat/completions"
    # The repo's own files (tracked and untracked, git-ignored runs/ aside)
    # must be the same before and after: a live grid writes runs/ meanwhile.
    local before; before=$(git -C "$ROOT" status --porcelain 2>/dev/null | sha256sum)
    rc=0; out="$(run_py pass 2>&1)" || rc=$?
    [[ "$rc" -eq 1 ]] || { echo "[self-test] the pass did not exit 1 (rc=$rc): $out" >&2; return 1; }
    for want in ".grid-hold-x: hold: career 4" ".grid-stop.grid-x-ledger: STOP" "phase 2 stopped 'harness fault'" \
        "m_stale_20261213_010101_w3: no log activity" "m_slow_20261213_010101_w1: 100 s a turn" \
        "the board lists 0 careers" "credit left \$5.00" "disk 95% used" "CI on master: failure" \
        "triage draft, not a verdict: HARNESS" "possible harness cap" "8192"; do
        grep -qF -- "$want" "$dir/out/status.md" || { echo "[self-test] missing: $want" >&2; cat "$dir/out/status.md" >&2; return 1; }
    done
    if grep -q "m_hidden_20261213" "$dir/out/status.md"; then
        echo "[self-test] a hidden quiet cell raised an alert" >&2; return 1; fi
    if grep -qE "m_ok_20261213|ticket 5" "$dir/out/status.md"; then
        echo "[self-test] a clean cell or a waived verdict raised an alert" >&2; return 1; fi
    if grep -q "MODEL" "$dir/out/status.md"; then
        echo "[self-test] a length stop was reported as MODEL" >&2; cat "$dir/out/status.md" >&2; return 1; fi
    grep -q '"draft"' "$dir/out/status.json" || { echo "[self-test] no draft in status.json" >&2; return 1; }
    grep -q 'finish_reason=length' "$dir/prompts.log" && grep -q 'LENGTH STOP at 8192 tokens' "$dir/prompts.log" || {
        echo "[self-test] the triage prompt lacks the length stop and its tokens" >&2; return 1; }
    grep -q '"verdict": "possible harness cap"' "$dir/out/status.json" || {
        echo "[self-test] status.json lacks the possible harness cap draft" >&2; return 1; }
    echo "[self-test] every fixture problem is an ALERT; the clean cell and the waived verdict are not; the draft is in both files; a length stop reaches the prompt and is possible harness cap"
    # R126 W4: the Decisions block lists each hold with age, cause,
    # grid-decide commands (no confirm for a harness-fault hold), and an
    # off-peak model's window.
    for want in "## Decisions" \
        "guard hold: career 4 phase 2, age 30 min, cause: health: billed ratio 2.70" \
        "harness-fault hold: career 0 phase 2, age 2 min, cause: harness fault" \
        "grid-decide.sh $runs/.grid-x-ledger.tsv 4 2 confirm" \
        "grid-decide.sh $runs/.grid-x-ledger.tsv 4 2 rerun" \
        "grid-decide.sh $runs/.grid-x-ledger.tsv 4 2 end" \
        "grid-decide.sh $runs/.grid-x-ledger.tsv 0 2 skip" \
        "grid-decide.sh $runs/.grid-x-ledger.tsv 0 2 rerun" \
        "off-peak window" "closes"; do
        grep -qF -- "$want" "$dir/out/status.md" || {
            echo "[self-test] Decisions missing: $want" >&2; cat "$dir/out/status.md" >&2; return 1; }
    done
    if grep -qF "grid-decide.sh $runs/.grid-x-ledger.tsv 0 2 confirm" "$dir/out/status.md"; then
        echo "[self-test] a harness-fault hold listed confirm" >&2; cat "$dir/out/status.md" >&2; return 1; fi
    grep -q '"decisions"' "$dir/out/status.json" || {
        echo "[self-test] status.json lacks decisions" >&2; return 1; }
    echo "[self-test] Decisions lists the guard and harness-fault holds with ages, causes, right commands and off-peak window"
    # Unreachable endpoint: the checks still run, the draft says unavailable.
    rm -f "$dir/out/triage-cache.json"
    SDB_TRIAGE_URL="http://127.0.0.1:9/none" run_py pass >/dev/null 2>&1 || true
    grep -q "triage: unavailable" "$dir/out/status.md" || { echo "[self-test] no 'triage: unavailable'" >&2; return 1; }
    echo "[self-test] an unreachable endpoint leaves 'triage: unavailable'"
    # Nothing outside the output dir was written.
    local after; after=$(git -C "$ROOT" status --porcelain 2>/dev/null | sha256sum)
    [[ "$after" == "$before" ]] || { echo "[self-test] files changed outside the output dir" >&2; return 1; }
    # W3: the triage check on fixture cases; the stub that answers MODEL to
    # all scores 1 of 2 here and exits 1.
    cat > "$dir/cases.json" <<EOF
[{"campaign":"campaign_sdb-sql_m_slow_20261212_010101_w1","stage":3,"verdict":"HARNESS","note":"proxy"},
 {"campaign":"campaign_sdb-sql_m_slow_20261212_010101_w1","stage":3,"verdict":"HARNESS","note":"proxy again"},
 {"campaign":"campaign_sdb-sql_m_slow_20261212_010101_w1","stage":3,"verdict":"HARNESS","note":"proxy thrice"},
 {"campaign":"$nem","stage":0,"verdict":"possible harness cap","note":"length fixture"}]
EOF
    rc=0; SDB_TRIAGE_CASES="$dir/cases.json" run_py triage-check >/dev/null 2>&1 || rc=$?
    [[ "$rc" -eq 0 ]] || { echo "[self-test] the smart stub failed the triage check" >&2; return 1; }
    kill "$stub_pid" 2>/dev/null; wait "$stub_pid" 2>/dev/null || true
    STUB_MODE=dumb python3 -I - "$port" dumb >/dev/null 2>&1 <<'PY' &
import http.server, json, sys
port = int(sys.argv[1])
class H(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        self.rfile.read(int(self.headers["Content-Length"]))
        out = json.dumps({"choices": [{"message": {"content": "{\"verdict\":\"MODEL\",\"reason\":\"stub\"}"}}]})
        self.send_response(200); self.send_header("Content-Type", "application/json"); self.end_headers()
        self.wfile.write(out.encode())
    def log_message(self, *a): pass
http.server.HTTPServer(("127.0.0.1", port), H).serve_forever()
PY
    stub_pid=$!
    sleep 0.5
    rc=0; SDB_TRIAGE_CASES="$dir/cases.json" run_py triage-check >/dev/null 2>&1 || rc=$?
    [[ "$rc" -eq 1 ]] || { echo "[self-test] an all-MODEL stub passed the triage check" >&2; return 1; }
    rm -f "$dir/out/triage-cache.json"
    run_py pass >/dev/null 2>&1 || true
    grep -q "UNRELIABLE" "$dir/out/status.md" || { echo "[self-test] drafts not marked unreliable after a failed check" >&2; return 1; }
    echo "[self-test] the triage check passes the right stub, fails the all-MODEL one, and marks drafts unreliable"

    # R126 W1: a new ALERT calls the hook once; the same ALERT on the next
    # pass does not; unset/empty hook is off and never errors.
    local w1="$dir/w1"
    mkdir -p "$w1/runs" "$w1/portal"
    echo '<html>fresh</html>' > "$w1/portal/index.html"
    echo '{"findings":[]}' > "$w1/audit.json"
    echo "hold: career 0 phase 1: 0 points on an ok phase" > "$w1/runs/.grid-hold-w1"
    cat > "$w1/hook.sh" <<EOF
#!/usr/bin/env bash
cat >> "$w1/hook.log"
printf 'HOOK-OUTPUT\n'
EOF
    chmod +x "$w1/hook.sh"
    # run_py is a shell function, so invoke it directly with assignments.
    rc=0
    SDB_WATCHDOG_RUNS="$w1/runs" SDB_WATCHDOG_OUT="$w1/out" SDB_WATCHDOG_PORTAL="$w1/portal" \
        SDB_WATCHDOG_NOW="$now" SDB_WATCHDOG_AUDIT_JSON="$w1/audit.json" \
        SDB_WATCHDOG_CREDITS=100 SDB_WATCHDOG_CI=success SDB_WATCHDOG_DISK=10 \
        SDB_WATCHDOG_GRIDS= SDB_TRIAGE=0 SDB_WATCHDOG_NOTIFY="$w1/hook.sh" \
        run_py pass >/dev/null 2>&1 || rc=$?
    [[ "$rc" -eq 1 ]] || { echo "[self-test] W1 hook pass exit $rc" >&2; return 1; }
    [[ "$(wc -l < "$w1/hook.log" 2>/dev/null || echo 0)" -eq 1 ]] || {
        echo "[self-test] W1 new ALERT did not call the hook once" >&2; cat "$w1/hook.log" 2>/dev/null >&2; return 1; }
    grep -qF 'ALERT grids: .grid-hold-w1' "$w1/hook.log" || {
        echo "[self-test] W1 hook did not receive the alert line" >&2; cat "$w1/hook.log" >&2; return 1; }
    if grep -qE 'HOOK-OUTPUT|hook\.sh' "$w1/out/status.md"; then
        echo "[self-test] W1 status.md printed the hook command or output" >&2; return 1; fi
    grep -q 'ALERT grids: .grid-hold-w1' "$w1/out/state.json" || {
        echo "[self-test] W1 state.json lacks the notified alert text" >&2; return 1; }
    rc=0
    SDB_WATCHDOG_RUNS="$w1/runs" SDB_WATCHDOG_OUT="$w1/out" SDB_WATCHDOG_PORTAL="$w1/portal" \
        SDB_WATCHDOG_NOW="$now" SDB_WATCHDOG_AUDIT_JSON="$w1/audit.json" \
        SDB_WATCHDOG_CREDITS=100 SDB_WATCHDOG_CI=success SDB_WATCHDOG_DISK=10 \
        SDB_WATCHDOG_GRIDS= SDB_TRIAGE=0 SDB_WATCHDOG_NOTIFY="$w1/hook.sh" \
        run_py pass >/dev/null 2>&1 || rc=$?
    [[ "$rc" -eq 1 ]] || { echo "[self-test] W1 second pass exit $rc" >&2; return 1; }
    [[ "$(wc -l < "$w1/hook.log" 2>/dev/null || echo 0)" -eq 1 ]] || {
        echo "[self-test] W1 the same ALERT called the hook again on the next pass" >&2; return 1; }
    echo "[self-test] W1 a new ALERT calls the hook once; the same ALERT next pass does not; status.md hides it"
    mkdir -p "$w1/runs-unset" "$w1/portal-unset" "$w1/out-unset"
    echo '<html>fresh</html>' > "$w1/portal-unset/index.html"
    echo "hold: career 0 phase 1: 0 points on an ok phase" > "$w1/runs-unset/.grid-hold-w1"
    rc=0
    (
        unset SDB_WATCHDOG_NOTIFY
        SDB_WATCHDOG_RUNS="$w1/runs-unset" SDB_WATCHDOG_OUT="$w1/out-unset" \
            SDB_WATCHDOG_PORTAL="$w1/portal-unset" SDB_WATCHDOG_NOW="$now" \
            SDB_WATCHDOG_AUDIT_JSON="$w1/audit.json" SDB_WATCHDOG_CREDITS=100 \
            SDB_WATCHDOG_CI=success SDB_WATCHDOG_DISK=10 SDB_WATCHDOG_GRIDS= SDB_TRIAGE=0 \
            run_py pass >/dev/null 2>&1
    ) || rc=$?
    [[ "$rc" -eq 1 ]] || { echo "[self-test] W1 unset hook pass exit $rc (want the ALERT's 1)" >&2; return 1; }
    [[ "$(wc -l < "$w1/hook.log" 2>/dev/null || echo 0)" -eq 1 ]] || {
        echo "[self-test] W1 unset hook called the fake hook" >&2; return 1; }
    [[ -f "$w1/out-unset/status.md" ]] || { echo "[self-test] W1 unset hook did not write status" >&2; return 1; }
    echo "[self-test] W1 unset hook runs no command and does not error"

    # R126-1: a changing number in an ALERT (a slow cell's turn time) does
    # not re-push; clearing then returning pushes again with the new text.
    mkdir -p "$w1/slow-runs/campaign_sdb-sql_m_slow_20261213_010101_w1" \
        "$w1/slow-runs/campaign_sdb-sql_m_slow_20261212_010101_w1" "$w1/slow-portal"
    echo '<html>fresh</html>' > "$w1/slow-portal/index.html"
    slow_run="$w1/slow-runs/campaign_sdb-sql_m_slow_20261213_010101_w1"
    slow_fin="$w1/slow-runs/campaign_sdb-sql_m_slow_20261212_010101_w1"
    echo '{"state":"running"}' > "$slow_run/status.json"
    echo '{"turns":40,"turn_secs_p50":100}' > "$slow_run/health.json"
    : > "$slow_run/live.log"
    echo '{"state":"done"}' > "$slow_fin/status.json"
    echo '{"stages":[]}' > "$slow_fin/campaign.json"
    echo '{"turns":40,"turn_secs_p50":20}' > "$slow_fin/health.json"
    cat > "$w1/slow-hook.sh" <<EOF
#!/usr/bin/env bash
cat >> "$w1/slow.log"
EOF
    chmod +x "$w1/slow-hook.sh"
    w1_slow_pass() {
        SDB_WATCHDOG_RUNS="$w1/slow-runs" SDB_WATCHDOG_OUT="$w1/slow-out" \
            SDB_WATCHDOG_PORTAL="$w1/slow-portal" SDB_WATCHDOG_NOW="$now" \
            SDB_WATCHDOG_AUDIT_JSON="$w1/audit.json" SDB_WATCHDOG_CREDITS=100 \
            SDB_WATCHDOG_CI=success SDB_WATCHDOG_DISK=10 SDB_WATCHDOG_GRIDS= SDB_TRIAGE=0 \
            SDB_WATCHDOG_NOTIFY="$w1/slow-hook.sh" run_py pass >/dev/null 2>&1
    }
    rc=0; w1_slow_pass || rc=$?
    [[ "$rc" -eq 1 ]] || { echo "[self-test] R126-1 slow first pass exit $rc" >&2; return 1; }
    [[ "$(wc -l < "$w1/slow.log" 2>/dev/null || echo 0)" -eq 1 ]] && \
        grep -q '100 s a turn' "$w1/slow.log" || {
        echo "[self-test] R126-1 slow ALERT did not push once with 100 s" >&2; return 1; }
    echo '{"turns":40,"turn_secs_p50":120}' > "$slow_run/health.json"
    rc=0; w1_slow_pass || rc=$?
    [[ "$rc" -eq 1 ]] || { echo "[self-test] R126-1 slow second pass exit $rc" >&2; return 1; }
    [[ "$(wc -l < "$w1/slow.log")" -eq 1 ]] || {
        echo "[self-test] R126-1 a changed turn time pushed again" >&2; cat "$w1/slow.log" >&2; return 1; }
    grep -q '120 s a turn' "$w1/slow-out/status.md" || {
        echo "[self-test] R126-1 status.md lacks the new turn time" >&2; return 1; }
    echo '{"turns":40,"turn_secs_p50":20}' > "$slow_run/health.json"
    rc=0; w1_slow_pass || rc=$?
    [[ "$rc" -eq 0 ]] || { echo "[self-test] R126-1 slow clear pass exit $rc" >&2; return 1; }
    [[ "$(wc -l < "$w1/slow.log")" -eq 1 ]] || {
        echo "[self-test] R126-1 clearing pushed" >&2; return 1; }
    if grep -q 'cells:slow:campaign_sdb-sql_m_slow_20261213_010101_w1' "$w1/slow-out/state.json"; then
        echo "[self-test] R126-1 a cleared ALERT stayed in notified" >&2; cat "$w1/slow-out/state.json" >&2; return 1; fi
    echo '{"turns":40,"turn_secs_p50":130}' > "$slow_run/health.json"
    rc=0; w1_slow_pass || rc=$?
    [[ "$rc" -eq 1 ]] || { echo "[self-test] R126-1 slow return pass exit $rc" >&2; return 1; }
    [[ "$(wc -l < "$w1/slow.log")" -eq 2 ]] && grep -q '130 s a turn' <<<"$(sed -n 2p "$w1/slow.log")" || {
        echo "[self-test] R126-1 a returning ALERT did not push again with the current text" >&2
        cat "$w1/slow.log" >&2; return 1; }
    echo "[self-test] R126-1 a changed turn time pushes once; clearing and returning pushes again"

    # R126 W3: the lanes line says why: off-peak INFO with its window's
    # start, no careers left INFO, an idle lane beside a runnable career ALERT.
    local w3="$dir/w3" w3now w3line w3hdr
    mkdir -p "$w3/runs" "$w3/portal"
    echo '<html>fresh</html>' > "$w3/portal/index.html"
    echo '{"findings":[]}' > "$w3/audit.json"
    w3now=$(date -u -d '2026-12-16T02:00:00Z' +%s)
    w3hdr='career\tmodel\tphase\tworker\tcampaign_id\tpoints\tcost_usd\tstop\tts\tharness\tbilled_usd'
    printf '%b\n' "$w3hdr" > "$w3/empty.tsv"
    printf 'openrouter/minimax/minimax-m3.1-flash\n' > "$w3/off.careers"
    w3line="2 1 60 $w3/empty.tsv $w3/off.careers $w3/off.hold 4"
    rc=0
    SDB_WATCHDOG_RUNS="$w3/runs" SDB_WATCHDOG_OUT="$w3/out-off" SDB_WATCHDOG_PORTAL="$w3/portal" \
        SDB_WATCHDOG_NOW="$w3now" SDB_WATCHDOG_AUDIT_JSON="$w3/audit.json" SDB_WATCHDOG_CREDITS=100 \
        SDB_WATCHDOG_CI=success SDB_WATCHDOG_DISK=10 SDB_WATCHDOG_GRIDS="$w3line" SDB_TRIAGE=0 \
        SDB_WATCHDOG_NOTIFY="" run_py pass >/dev/null 2>&1 || rc=$?
    [[ "$rc" -eq 0 ]] || {
        echo "[self-test] W3 off-peak case exited $rc" >&2; cat "$w3/out-off/status.md" >&2; return 1; }
    grep -qE '^- INFO lanes:.*off-peak window \(starts 2026-12-16 15:00 UTC\)' "$w3/out-off/status.md" || {
        echo "[self-test] W3 off-peak lane was not INFO with the window's start" >&2
        cat "$w3/out-off/status.md" >&2; return 1; }
    echo "[self-test] W3 off-peak lane is INFO with the window's start"

    printf '%b\n' "$w3hdr" > "$w3/done.tsv"
    for p in 1 2 3 4; do
        printf '0\tc1\t%s\t1\tid\t10\t0.1\tok\t2026-12-16T00:00:00Z\topencode\t0.1\n' "$p" >> "$w3/done.tsv"
    done
    printf 'c1\n' > "$w3/done.careers"
    w3line="2 1 60 $w3/done.tsv $w3/done.careers $w3/done.hold 4"
    rc=0
    SDB_WATCHDOG_RUNS="$w3/runs" SDB_WATCHDOG_OUT="$w3/out-done" SDB_WATCHDOG_PORTAL="$w3/portal" \
        SDB_WATCHDOG_NOW="$w3now" SDB_WATCHDOG_AUDIT_JSON="$w3/audit.json" SDB_WATCHDOG_CREDITS=100 \
        SDB_WATCHDOG_CI=success SDB_WATCHDOG_DISK=10 SDB_WATCHDOG_GRIDS="$w3line" SDB_TRIAGE=0 \
        SDB_WATCHDOG_NOTIFY="" run_py pass >/dev/null 2>&1 || rc=$?
    [[ "$rc" -eq 0 ]] || {
        echo "[self-test] W3 no-careers case exited $rc" >&2; cat "$w3/out-done/status.md" >&2; return 1; }
    grep -qE '^- INFO lanes:.*no careers left' "$w3/out-done/status.md" || {
        echo "[self-test] W3 no careers left lane was not INFO" >&2
        cat "$w3/out-done/status.md" >&2; return 1; }
    echo "[self-test] W3 lane with no careers left is INFO"

    printf 'c1\n' > "$w3/run.careers"
    w3line="2 1 60 $w3/empty.tsv $w3/run.careers $w3/run.hold 4"
    rc=0
    SDB_WATCHDOG_RUNS="$w3/runs" SDB_WATCHDOG_OUT="$w3/out-run" SDB_WATCHDOG_PORTAL="$w3/portal" \
        SDB_WATCHDOG_NOW="$w3now" SDB_WATCHDOG_AUDIT_JSON="$w3/audit.json" SDB_WATCHDOG_CREDITS=100 \
        SDB_WATCHDOG_CI=success SDB_WATCHDOG_DISK=10 SDB_WATCHDOG_GRIDS="$w3line" SDB_TRIAGE=0 \
        SDB_WATCHDOG_NOTIFY="" run_py pass >/dev/null 2>&1 || rc=$?
    [[ "$rc" -eq 1 ]] || {
        echo "[self-test] W3 runnable-career case did not alert (rc=$rc)" >&2
        cat "$w3/out-run/status.md" >&2; return 1; }
    grep -qE '^- ALERT lanes:.*career 0 \(c1\) could run' "$w3/out-run/status.md" || {
        echo "[self-test] W3 idle lane beside a runnable career was not an ALERT" >&2
        cat "$w3/out-run/status.md" >&2; return 1; }
    echo "[self-test] W3 idle lane with a runnable career is an ALERT"
    echo "RESULT: PASS (watchdog self-test)"
}

case "${1:-}" in
    --self-test) self_test ;;
    --triage-check) run_py triage-check ;;
    "") run_py pass ;;
    *) sed -n '2,22p' "$0"; exit 2 ;;
esac
