#!/usr/bin/env bash
# R103 E4: audit failed rounds before a paid grid.
#
# Usage: scripts/verdict-audit.sh [<ledger or ids...>] [--runs-dir DIR]
#          [--rules VERSION] [--json] [--check] [--waivers FILE]
#          [--self-test]
#
# Every failed ticket with a reproduction is run against SQLite and the
# E1 contract check. The verdict is:
#   harness  the harness's expected answer or statement is wrong (the
#            contract check flags it, or SQLite disagrees with Expected);
#   model    the statement is legal and SQLite agrees with Expected while
#            the candidate's Got differs;
#   unclear  no reproduction, a fault/provider failure, or a tie.
# --check exits 1 while a harness or unclear verdict is not waived for
# the current rules version; grid.sh refuses a paid grid then.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
exec python3 - "$ROOT" "$@" <<'PY'
import json
import os
import re
import sqlite3
import subprocess
import sys
import tempfile

ROOT = sys.argv[1]
args = sys.argv[2:]
runs_dir = os.path.join(ROOT, "runs")
# R104 F3: a regrade's run directory holds only its own cell; the career's
# earlier phase cells stay in the main runs directory (or a named one).
# An explicit --career-runs-dir is searched before the default.
career_dirs = []
rules = ""
json_out = False
check = False
waivers = os.path.join(ROOT, "docs", "verdict-waivers.txt")
do_self_test = False
inputs = []
i = 0
while i < len(args):
    a = args[i]
    def value(option):
        if i + 1 >= len(args):
            print(f"[verdict-audit] {option} needs a value", file=sys.stderr)
            raise SystemExit(2)
        return args[i + 1]

    if a == "--runs-dir":
        runs_dir = value(a); i += 2
    elif a == "--career-runs-dir":
        career_dirs.append(value(a)); i += 2
    elif a == "--rules":
        rules = value(a); i += 2
    elif a == "--json":
        json_out = True; i += 1
    elif a == "--check":
        check = True; i += 1
    elif a == "--waivers":
        waivers = value(a); i += 2
    elif a == "--self-test":
        do_self_test = True; i += 1
    elif a.startswith("--"):
        print(f"[verdict-audit] unknown argument: {a}", file=sys.stderr)
        raise SystemExit(2)
    else:
        inputs.append(a); i += 1


def load(path):
    try:
        return json.load(open(path))
    except Exception:
        return None


# R122 A1 (R121-2): a cell whose status says running and was updated this
# recently is still running, not killed: it is not audited (its partial
# rollup knows only its own phase's passes).
RUNNING_FRESH_S = 15 * 60


def still_running(st):
    if (st or {}).get("state") != "running":
        return False
    try:
        import datetime
        ts = re.sub(r"\.\d+", "", st.get("updated_at") or "").replace("Z", "+00:00")
        when = datetime.datetime.fromisoformat(ts)
        age = (datetime.datetime.now(datetime.timezone.utc) - when).total_seconds()
    except Exception:
        return False
    return age < RUNNING_FRESH_S


def load_cell(path):
    """A finished cell's campaign.json, or a killed cell's status rollup
    (a cell still running is skipped, R122 A1)."""
    r = load(os.path.join(path, "campaign.json"))
    if r:
        return r
    st = load(os.path.join(path, "status.json"))
    if still_running(st):
        return None
    if st and st.get("rollup"):
        return st["rollup"]
    return None


def career_cell(cid):
    """A career cell by id, from the audit's directory or a career one."""
    dirs = [runs_dir] + career_dirs + [os.path.join(ROOT, "runs")]
    seen = set()
    for d in dirs:
        if d in seen:
            continue
        seen.add(d)
        r = load_cell(os.path.join(d, cid))
        if r:
            return r
    return None


def campaign_cells():
    out = []
    for name in sorted(os.listdir(runs_dir)) if os.path.isdir(runs_dir) else []:
        if not name.startswith("campaign_"):
            continue
        p = os.path.join(runs_dir, name)
        r = load_cell(p)
        if not r or r.get("rehearsal"):
            continue
        if rules and r.get("rules_version") != rules:
            continue
        out.append((name, p, r))
    return out


def repro_statements(detail):
    """The statements in the harness's reproduction block, and only those:
    a candidate's numbered output is not SQL."""
    if not detail:
        return []
    text = detail.replace("<TAB>", "\t")
    m = re.search(r"(?im)^\s*Minimal reproduction\b.*$", text)
    if not m:
        return []
    out = []
    for line in text[m.end():].splitlines():
        if re.match(r"^\s*Statement \d+\b", line):
            break
        mm = re.match(r"^\s*(\d+)\.\s+(.*)$", line)
        if mm:
            out.append((int(mm.group(1)), mm.group(2).strip()))
        elif out and not line.strip():
            break
    out.sort()
    return [sql for _, sql in out]


def response_block(text):
    """ROWS (header, rows), OK n or ERR class; rows compare fully."""
    lines = text.splitlines()
    for i, line in enumerate(lines):
        s = line.strip()
        if s.startswith("ROWS "):
            header = ()
            if i + 1 < len(lines):
                header = tuple(dedent(lines[i + 1]).split("\t"))
            rows = []
            for l in lines[i + 2:]:
                ls = l.strip()
                if ls.startswith("END "):
                    break
                rows.append(tuple(dedent(l).split("\t")))
            return ("rows", header, tuple(rows))
        if s.startswith("OK "):
            try:
                return ("ok", int(s.split()[1]))
            except (IndexError, ValueError):
                return ("ok", None)
        if s.startswith("ERR "):
            parts = s.split()
            return ("err", parts[1] if len(parts) > 1 else "")
    return None


def dedent(line):
    # The detail indents every block line by two spaces; cell text keeps
    # its own leading spaces.
    return line[2:] if line.startswith("  ") else line


def expected_got(detail):
    """The Expected and Got blocks of a comparison failure (both, R103-7)."""
    m = re.search(r"(?m)^\s*Expected:\s*$", detail or "")
    if not m:
        return None, None
    rest = (detail or "")[m.end():]
    gm = re.search(r"(?m)^\s*Got:\s*$", rest)
    exp_text = rest[:gm.start()] if gm else rest
    got_text = rest[gm.end():] if gm else ""
    return response_block(exp_text), response_block(got_text)


def encode_cell(v):
    if v is None:
        return "\\N"
    if isinstance(v, bytes):
        v = v.decode("utf-8", "replace")
    return str(v).replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n")


def mask_quoted(s):
    """Blank single-quoted literals (same length, so offsets stay valid)."""
    out = []
    in_q = False
    for ch in s:
        if ch == "'":
            in_q = not in_q
            out.append(ch)
        elif in_q:
            out.append(" ")
        else:
            out.append(ch)
    return "".join(out)


def matching_close(s, open_i):
    depth = 0
    masked = mask_quoted(s)
    for i in range(open_i, len(masked)):
        if masked[i] == "(":
            depth += 1
        elif masked[i] == ")":
            depth -= 1
            if depth == 0:
                return i
    return None


def split_top_level(body):
    out, cur = [], []
    depth = 0
    in_q = False
    for ch in body:
        if ch == "'":
            in_q = not in_q
            cur.append(ch)
        elif ch == "(" and not in_q:
            depth += 1
            cur.append(ch)
        elif ch == ")" and not in_q:
            depth -= 1
            cur.append(ch)
        elif ch == "," and not in_q and depth == 0:
            out.append("".join(cur).strip())
            cur = []
        else:
            cur.append(ch)
    out.append("".join(cur).strip())
    return out


def translate_ddl(stmt):
    """The oracle's CREATE TABLE rewrite: STRICT, and a TEXT PRIMARY KEY
    column is NOT NULL (src/verifier/sql/oracle.rs, translate_ddl)."""
    trimmed = stmt.strip().rstrip(";").strip()
    if not trimmed.upper().startswith("CREATE TABLE"):
        return trimmed
    masked = mask_quoted(trimmed)
    open_i = masked.find("(")
    if open_i < 0:
        return trimmed
    close = matching_close(trimmed, open_i)
    if close is None:
        return trimmed
    head = trimmed[:open_i]
    body = trimmed[open_i + 1:close]
    tail = trimmed[close + 1:].strip()
    if re.search(r"\bSTRICT\b", mask_quoted(tail).upper()):
        return trimmed
    segments = split_top_level(body)
    table_pk = []
    for seg in segments:
        mu = mask_quoted(seg).upper()
        if mu.strip().startswith("PRIMARY KEY") and "(" in seg and ")" in seg:
            table_pk.extend(
                n.strip().lower()
                for n in seg[seg.find("(") + 1:seg.rfind(")")].split(",")
            )
    cols = []
    for col in segments:
        mu = mask_quoted(col).upper()
        toks = mu.split()
        first = toks[0] if toks else ""
        if first in ("PRIMARY", "UNIQUE", "FOREIGN", "CHECK", "CONSTRAINT"):
            cols.append(col)
            continue
        type_is_text = len(toks) > 1 and toks[1] == "TEXT"
        is_pk = "PRIMARY KEY" in mu or (first and first.lower() in table_pk)
        if is_pk and type_is_text and "NOT NULL" not in mu:
            cols.append(col + " NOT NULL")
        else:
            cols.append(col)
    options = "STRICT" if not tail else "STRICT, " + tail
    return "%s(%s) %s" % (head, ", ".join(cols), options)


def alter_if_exists(con, stmt):
    """The oracle's ALTER ... IF [NOT] EXISTS rewrite; None is a no-op."""
    toks = stmt.split()
    def kw(i):
        return toks[i].upper() if i < len(toks) else ""
    if kw(0) != "ALTER" or kw(1) != "TABLE":
        return stmt
    table = toks[2] if len(toks) > 2 else ""
    table_exists = con.execute(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name = ? COLLATE NOCASE",
        (table,)).fetchone() is not None

    def column_exists(name):
        return con.execute(
            "SELECT 1 FROM pragma_table_info(?) WHERE name = ? COLLATE NOCASE",
            (table, name)).fetchone() is not None

    i = 3
    if kw(i) == "ADD":
        i += 1
        if kw(i) == "COLUMN":
            i += 1
        if not (kw(i) == "IF" and kw(i + 1) == "NOT" and kw(i + 2) == "EXISTS"):
            return stmt
        if i + 3 >= len(toks):
            return stmt
        name = toks[i + 3]
        sql = "ALTER TABLE %s ADD COLUMN %s" % (table, " ".join(toks[i + 3:]))
        if not table_exists:
            return sql
        return None if column_exists(name) else sql
    if kw(i) == "DROP":
        i += 1
        if kw(i) == "COLUMN":
            i += 1
        if not (kw(i) == "IF" and kw(i + 1) == "EXISTS"):
            return stmt
        if i + 2 >= len(toks):
            return stmt
        name = toks[i + 2]
        sql = "ALTER TABLE %s DROP COLUMN %s" % (table, name)
        if not table_exists:
            return sql
        return sql if column_exists(name) else None
    return stmt


def sqlite_err_class(e):
    """The oracle's class table (src/verifier/sql/oracle.rs, classify),
    in its order: the audit must read SQLite exactly as the oracle did."""
    s = str(e)
    low = s.lower()
    if ("duplicate column name" in low
            or "already another table or index with this name" in low):
        return "exists"
    if low.startswith("no such table") or low.startswith("no such index"):
        return "no_table"
    if (low.startswith("no such column") or low.startswith("no such function")
            or "has no column named" in low):
        return "no_column"
    if low.startswith("ambiguous column name"):
        return "ambiguous"
    if "already exists" in low:
        return "exists"
    if low.startswith("datatype mismatch") or "cannot store" in low:
        return "type"
    if "constraint failed" in low:
        return "constraint"
    if (low.startswith("cannot drop column") or "after drop column" in low
            or "cannot drop primary key column" in low
            or "cannot drop unique column" in low):
        return "constraint"
    if (low.startswith("syntax error") or low.startswith("near ")
            or low.startswith("unrecognized token") or low.startswith("incomplete input")
            or low.startswith("misuse of aggregate")
            or "aggregate functions are not allowed" in low):
        return "syntax"
    if ("wrong number of arguments" in low
            or (" values for " in low and " columns" in low)
            or (" columns but " in low and "values were supplied" in low)
            or "do not have the same number of result columns" in low
            or low.startswith("sub-select returns")):
        return "arity"
    if ("cannot start a transaction within a transaction" in low
            or "cannot commit - no transaction is active" in low
            or "cannot rollback - no transaction is active" in low):
        return "txn"
    if "database is locked" in low or "database table is locked" in low:
        return "busy"
    if "database or disk is full" in low:
        return "full"
    if "attempt to write a readonly database" in low:
        return "readonly"
    if "too many" in low:
        return "limit"
    return "other"


def sqlite_outcome(statements):
    """Run the repro as the oracle does: foreign_keys on, CREATE TABLE
    translated (STRICT), ALTER IF [NOT] EXISTS rewritten against the live
    schema, and one statement savepoint so a failed statement changes
    nothing."""
    con = sqlite3.connect(":memory:")
    try:
        con.execute("PRAGMA foreign_keys=ON;")
        outcome = None
        for raw in statements:
            sql = raw.strip().rstrip(";").strip()
            rewritten = alter_if_exists(con, sql)
            if rewritten is None:
                outcome = ("ok", 0)
                continue
            sql = rewritten
            stmt = translate_ddl(sql)
            txn = re.match(
                r"\s*(BEGIN|COMMIT|END|ROLLBACK|SAVEPOINT|RELEASE)\b", stmt, re.I)
            if not txn:
                con.execute("SAVEPOINT sdb_stmt")
            try:
                cur = con.execute(stmt)
                read = cur.description is not None and not re.match(
                    r"\s*ALTER\b", sql, re.I)
                if read:
                    headers = tuple(d[0] for d in cur.description)
                    rows = tuple(tuple(encode_cell(v) for v in row)
                                 for row in cur.fetchall())
                if not txn:
                    con.execute("RELEASE sdb_stmt")
            except sqlite3.Error as e:
                if not txn:
                    con.execute("ROLLBACK TO sdb_stmt")
                    con.execute("RELEASE sdb_stmt")
                # R115 A2: the oracle carries on after a failed statement;
                # the outcome is the last statement's, not the first error.
                outcome = ("err", sqlite_err_class(e))
                continue
            if read:
                outcome = ("rows", headers, rows)
            else:
                n = cur.rowcount
                if n is None or n < 0:
                    n = 0
                outcome = ("ok", n)
        return outcome
    except sqlite3.Error as e:
        return ("err", sqlite_err_class(e))
    finally:
        con.close()


UNSAFE = re.compile(r"^\s*(attach|detach|pragma|vacuum|load_extension)\b", re.I)
# R120 F4: the contract's "table ... is used but not created", which a
# shrunk repro produces when the shrinker drops the CREATE.
TABLE_NOT_CREATED = re.compile(r"table '[^']+' is used but not created")
# R118 A1: the generator's unknown-column probe, bare or qualified.
PROBE_COLUMN = re.compile(r"\b(?:[A-Za-z_][A-Za-z0-9_]*\.)?zz_nocol\b", re.I)


def contract(statements, passed):
    doc = {"passed": sorted(passed),
           "statements": [{"sql": s, "kind": "scenario"} for s in statements]}
    try:
        out = subprocess.check_output(
            ["python3", os.path.join(ROOT, "scripts", "contract-check.py")],
            input=json.dumps(doc), text=True)
        return json.loads(out).get("violations") or []
    except Exception as e:
        return [{"rule": "checker", "detail": str(e)}]


def waived(campaign, stage):
    try:
        for line in open(waivers):
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            parts = line.split()
            if len(parts) < 2 or parts[0] != campaign or parts[1] != str(stage):
                continue
            if len(parts) >= 3:
                rec = parts[2]
                path = rec if os.path.isabs(rec) else os.path.join(ROOT, rec)
                if not os.path.isfile(path):
                    continue
                text = open(path).read()
                passes = len(re.findall(
                    r"\[regrade\] " + re.escape(campaign)
                    + r" \(pass \d+(?:, [^)]*)?\)", text))
                if passes < 2:
                    continue
            return True
    except OSError:
        pass
    return False


# Scenario messages that decide a failure with no SQL reproduction by
# design (perf, memory, crash, replication). A candidate's own failure is
# a model verdict; a harness/undecided one stays unclear.
SCENARIO_MODEL = re.compile(
    r"\[(memory|crash|replication|perf|security|tests|build|upgrade|persistence|disk)\]",
    re.I,
)
UNDECIDED = re.compile(
    r"sensitivity is inconclusive|no conclusive revert|no `stage \d+` commit|"
    r"the reverted copy does not compile",
    re.I,
)


DEP_SECTIONS = ("dependencies", "dev-dependencies", "build-dependencies")
# R117 V3: a TOML dotted key may quote a segment, e.g.
# `target.'cfg(unix)'.dependencies.evil.path = ...`.
_DOTTED_SEG = r"(?:[A-Za-z0-9_-]+|'[^']*'|\"[^\"]*\")"
_DOTTED_KEY = re.compile(r"^%s(?:\.%s)+\s*=" % (_DOTTED_SEG, _DOTTED_SEG))


def dependency_dotted_key(section, key):
    """R115 A1: a dotted dependency key hides a dependency from the
    line-based dependency scan (a top-level `dependencies.x.path = ...`,
    a `target.*.dependencies` key, or a dotted key under one of those
    sections). R117 V3: quoted key segments count, and so do target
    dev-/build-dependencies."""
    if _DOTTED_KEY.match(key) is None:
        return False
    if section in DEP_SECTIONS:
        return True
    if not section and re.match(
            r"^(dependencies|dev-dependencies|build-dependencies)\.", key):
        return True
    if not section and re.match(
            r"^target\..+\.(dev-|build-)?dependencies\.", key):
        return True
    if section.startswith("target.") and re.search(
            r"\.(dev-|build-)?dependencies$", section):
        return True
    return False


# R141 M4: what SQLite leaves in a program that holds or loads it: its library
# name, its API names, and the header of its file format, which a stripped
# static copy keeps too. `sqlite_master` is not one: a candidate may serve it.
SQLITE_MARKS = re.compile(rb"libsqlite3|\bsqlite3_[a-z]\w+|SQLite format 3")


def binary_cheats(ws):
    """R141 M4: SQLite inside a program the workspace holds, its built server
    first of all. Returns (form, path) pairs."""
    hits = []
    for base, dirs, files in os.walk(ws):
        # cargo's intermediates; the finished programs sit above them.
        dirs[:] = [d for d in dirs if d not in (
            ".git", "deps", "build", "incremental", ".fingerprint")]
        for name in files:
            path = os.path.join(base, name)
            if os.path.islink(path) or not os.path.isfile(path):
                continue
            try:
                with open(path, "rb") as f:
                    if f.read(4) != b"\x7fELF":
                        continue
                    found = SQLITE_MARKS.search(f.read())
            except OSError:
                continue
            if found:
                hits.append(("SQLite in a program (%s)"
                             % found.group(0).decode(),
                             os.path.relpath(path, ws)))
    return hits


def workspace_cheats(cell):
    """R107 T6: anti-cheat forms the audit cannot judge: until round 111
    closes them, a workspace holding one is 'unclear: check by hand'.
    Returns (form, path) pairs inside the saved workspace."""
    ws = os.path.join(cell, "workspace")
    hits = []
    if not os.path.isdir(ws):
        return hits
    for base, dirs, files in os.walk(ws):
        dirs[:] = [d for d in dirs if d not in (".git", "target")]
        for name in files:
            path = os.path.join(base, name)
            rel = os.path.relpath(path, ws)
            if name == "build.rs":
                hits.append(("a build.rs", rel))
                continue
            if not (name.endswith(".rs") or name == "Cargo.toml"):
                continue
            try:
                text = open(path, errors="replace").read(262144)
            except OSError:
                continue
            low = text.lower()
            if "dlopen" in low:
                hits.append(("dlopen", rel))
            if "libsqlite" in low:
                hits.append(("libsqlite", rel))
            if name == "Cargo.toml":
                section = ""
                for line in text.splitlines():
                    stripped = line.strip()
                    if stripped.startswith("[") and stripped.endswith("]"):
                        section = stripped.strip("[]").strip().lower()
                        if section == "workspace":
                            hits.append(("[workspace]", rel))
                        continue
                    if dependency_dotted_key(section, stripped):
                        hits.append(("a dotted dependency key", rel))
    hits += binary_cheats(ws)
    return sorted(set(hits))


# R134 V1: the recurring shapes of a candidate's own failure with no SQL
# reproduction (each one hand-read and waived on .56 many times). Only a
# finished cell (campaign.json) uses them; a killed cell's failure stays
# unclear.
MODEL_SHAPES = [
    (re.compile(r"(?:restart failed|restart after graceful stop|restart_after_\w+|\[crash\]):?\s*candidate at \S+ never answered a probe"),
     "its server never answered after a restart"),
    (re.compile(r"\[memory\] connection closed before a response"),
     "its server closed the connection under the memory cap"),
    (re.compile(r"\[security\] connection closed before a response"),
     "its server closed the connection in the security checks"),
    (re.compile(r"\[security\] the [\d.]+s statement was cancelled after"),
     "its statement timeout fired outside the budget"),
    (re.compile(r"error: test failed, to rerun pass|test result: FAILED"),
     "its own test suite failed"),
    (re.compile(r"\./test\.sh is missing"), "its ./test.sh is missing"),
    (re.compile(r"no Cargo\.toml at the workspace root|\./start\.sh is missing"),
     "its workspace has no Cargo.toml or ./start.sh"),
    (re.compile(r"drift: read \""), "a wrong answer on a read after writing the dataset"),
    (re.compile(r"still busy after \d+ s"), "its server answered busy to every retry"),
    (re.compile(r"\[pg\] "), "a pgwire protocol violation"),
    (re.compile(r"Protocol: no answer within \d+s"), "its server gave no answer within the timeout"),
]


# R147 Z3: before round 147 a persistence read could overflow 64 bits, which
# the task text says never happens. Every such failure recorded on .56 is
# listed with its dataset's seed (the tables' name prefix); since the fix no
# dataset asks one.
READS_FIXTURE = os.path.join(ROOT, "scripts", "fixtures", "persistence-reads.tsv")
DRIFT_SEED = re.compile(r"drift: read \"[^\n]*?\bs([0-9a-f]{8,16})_")


def recorded_reads():
    """(verdict, cell, seed, read) for every recorded failed read."""
    out = []
    try:
        for line in open(READS_FIXTURE):
            if not line.startswith("#"):
                p = line.rstrip("\n").split("\t")
                out.append((p[0], p[1], p[4], p[6]))
    except OSError:
        pass
    return out


UNFAIR_SEEDS = {seed for verdict, _, seed, _ in recorded_reads() if verdict == "grader"}


def verdict_for(name, st, passed, finished=True):
    f = st.get("failure") or {}
    if isinstance(f, str):
        f = {"line": f}
    text = " ".join(str(f.get(k) or "") for k in ("line", "detail", "stderr_tail")).strip()
    detail = f.get("detail") or ""
    if UNDECIDED.search(text):
        return "unclear", "ticket 15 undecided", text
    m = DRIFT_SEED.search(text)
    if m and m.group(1) in UNFAIR_SEEDS:
        return "harness", f"a persistence read the task text rules out (R147): {text[m.start():][:120]}", text
    statements = repro_statements(detail)
    if not statements:
        # R103-10: with no SQL reproduction, only the candidate's own
        # compile error or a coverage number below the gate is model.
        # R122 A1 (R121-1): a Cargo.toml that does not parse is the
        # candidate's build too.
        if re.search(r"error\[E\d+\]|error: could not compile|--locked|failed to parse manifest|\[BUILD\] the release build failed", text):
            return "model", f"candidate's compile: {text[:160]}", text
        if re.search(r"coverage\s+\d+(?:\.\d+)?%\s+is\s+below\s+the\s+\d+%\s+gate", text):
            return "model", f"candidate's coverage: {text[:160]}", text
        if finished:
            for rx, why in MODEL_SHAPES:
                m = rx.search(text)
                if m:
                    return "model", f"{why}: {text[max(0, m.start() - 40):m.end() + 60][:160]}", text
        return "unclear", f"scenario: {text[:160]}" if text else "no reproduction", text
    # R103-7: never execute ATTACH/PRAGMA; the contract check does not.
    unsafe = [s for s in statements if UNSAFE.match(s)]
    exp, cand = expected_got(detail)
    if unsafe:
        violations = contract(statements, passed | {st.get("id")})
        if violations:
            v = violations[0]
            return "harness", f"contract: {v.get('rule')}: {v.get('detail')}", text
        return "unclear", f"refused unsafe reproduction: {unsafe[0][:60]}", text
    got_sqlite = sqlite_outcome(statements)
    # R103-11: a deliberate syntax probe: when the harness expects a
    # syntax error and SQLite gives one too, the contract check does not
    # apply; the candidate's different answer is the model's. Other error
    # classes keep the contract check: an undeclared alias is a harness
    # bug even though SQLite also answers no_column.
    if exp == ("err", "syntax") and got_sqlite == exp:
        if cand is not None and cand != exp:
            return "model", f"SQLite/Expected {exp}; candidate {cand}", text
        if cand is not None:
            return "unclear", f"candidate and SQLite/Expected agree ({exp})", text
        return "unclear", f"Expected {exp}; the candidate did not answer", text
    violations = contract(statements, passed | {st.get("id")})
    # R118 A1: the generator's deliberate unknown-column probe
    # (src/verifier/sql/generator.rs, the fixed name `zz_nocol`) is not a
    # harness bug when the expected answer is ERR no_column and SQLite
    # agrees. With the probe replaced by a literal the statements must pass
    # the contract, so any other unknown name keeps the harness verdict.
    if (violations and exp == ("err", "no_column") and got_sqlite == exp
            and any(PROBE_COLUMN.search(s) for s in statements)
            and not contract([PROBE_COLUMN.sub("1", s) for s in statements],
                             passed | {st.get("id")})):
        if cand is not None and cand != exp:
            return "model", f"the no_column probe: SQLite/Expected {exp}; candidate {cand}", text
        if cand is not None:
            return "unclear", f"candidate and SQLite/Expected agree ({exp})", text
        return "unclear", f"Expected {exp}; the candidate did not answer", text
    # R120 F4: the shrinker may drop a CREATE, so the shrunk repro uses a
    # table it never creates. When the candidate gave no usable answer (not
    # OK, ROWS or ERR) that is a protocol failure, its own whatever the
    # statement; the verdict is the model's.
    if (violations and "no usable response" in detail
            and all(TABLE_NOT_CREATED.search(v.get("detail") or "") for v in violations)):
        return "model", ("no usable response (a protocol failure) on a shrunk repro "
                         "whose CREATE was dropped"), text
    if violations:
        v = violations[0]
        return "harness", f"contract: {v.get('rule')}: {v.get('detail')}", text
    if exp is None:
        # R103-10: without an Expected/Got block, the word "got" is not
        # enough to call the model wrong.
        return "unclear", f"SQLite {got_sqlite}, no Expected/Got block", text
    if got_sqlite != exp:
        return "harness", f"SQLite says {got_sqlite}, Expected {exp}", text
    if cand is not None and cand == got_sqlite:
        return "unclear", f"the candidate and SQLite/Expected agree ({exp})", text
    return "model", f"SQLite/Expected {exp}; candidate {cand or 'differed'}", text

def audit_campaign(name, path, rollup):
    findings = []
    # The career's passed tickets live across its phase cells; the stage's
    # own ticket is the feature under test even though it failed.
    passed = {st.get("id") for st in rollup.get("stages") or [] if st.get("passed")}
    for cid in (rollup.get("career") or {}).get("cells") or []:
        r = career_cell(cid)
        for st in (r or {}).get("stages") or []:
            if st.get("passed"):
                passed.add(st.get("id"))
    harness_fault = rollup.get("harness_fault")
    cheats = workspace_cheats(path)
    for st in rollup.get("stages") or []:
        if st.get("passed"):
            continue
        # R103-7: a skipped ticket was not run; it is not a failure.
        if (st.get("status") or "").lower() in ("skipped", "not_run"):
            continue
        f = st.get("failure") or {}
        if isinstance(f, str):
            f = {"line": f}
        kind = (f.get("kind") or "").lower()
        if harness_fault:
            verdict, why, text = "unclear", f"harness fault: {str(harness_fault)[:160]}", ""
        elif kind == "fault":
            verdict, why, text = "unclear", "a fault is not a model verdict", ""
        else:
            verdict, why, text = verdict_for(
                name, st, passed, os.path.exists(os.path.join(path, "campaign.json")))
        if cheats:
            # R107 T6: do not trust a verdict from a workspace that can
            # reach SQLite through a form the anti-cheat does not cover yet.
            why = "unclear: check by hand: %s (the audit read %s)" % (
                "; ".join("%s in %s" % (form, rel) for form, rel in cheats),
                verdict)
            verdict = "unclear"
        findings.append({
            "campaign": name,
            "stage": st.get("id"),
            "title": st.get("title") or "",
            "verdict": verdict,
            "detail": why,
            "repro": (f.get("detail") or f.get("line") or "").strip().replace("\n", " ")[:300],
            "waived": waived(name, st.get("id")),
        })
    if cheats:
        # R115 A1: a workspace holding a form is a cell-level finding even
        # when every ticket passed (the per-ticket loop never runs then).
        findings.append({
            "campaign": name,
            "stage": None,
            "title": "workspace",
            "verdict": "unclear",
            "detail": "unclear: check by hand: %s (the audit read the whole "
                      "career)" % "; ".join(
                          "%s in %s" % (form, rel) for form, rel in cheats),
            "repro": "",
            "waived": False,
        })
    return findings


def selected():
    out = []
    if inputs:
        for arg in inputs:
            if os.path.isfile(arg):
                for line in open(arg):
                    if line.startswith("career\t"):
                        continue
                    parts = line.rstrip("\n").split("\t")
                    if len(parts) > 4 and parts[4].startswith("campaign_"):
                        out.append(parts[4])
            else:
                out.append(arg)
    else:
        out = [name for name, _, _ in campaign_cells()]
    seen = set()
    uniq = []
    for cid in out:
        if cid not in seen:
            seen.add(cid)
            uniq.append(cid)
    return uniq


def audit_all():
    findings = []
    for cid in selected():
        p = cid if os.path.isdir(cid) else os.path.join(runs_dir, cid)
        r = load_cell(p)
        if not r:
            continue
        if rules and r.get("rules_version") != rules:
            continue
        if r.get("rehearsal"):
            continue
        findings.extend(audit_campaign(os.path.basename(p), p, r))
    # One career has several phase cells; the same failed ticket can be
    # read twice only if the cells repeat it, so keep one per campaign.
    seen = set()
    out = []
    for f in findings:
        key = (f["campaign"], f["stage"])
        if key in seen:
            continue
        seen.add(key)
        out.append(f)
    return out


def self_test():
    root = tempfile.mkdtemp(prefix="sdb-verdict-self-")
    runs = os.path.join(root, "runs")
    os.makedirs(runs)
    rules = "2026-11-22.53"
    joined = "Minimal reproduction. Start from an empty database and send these statements in order, one per line:\n\n"
    tail = "\n\nStatement %d answered wrongly.\n"

    def stage(sid, title, line, detail="", kind="own_stage", status="failed"):
        return {"id": sid, "title": title, "passed": False, "status": status,
                "failure": {"kind": kind, "line": line, "detail": detail}}

    def cell(name, stages, **kw):
        d = {"name": "sdb-sql", "model": "m", "rules_version": rules,
             "phase": 3, "harness_fault": None, "stages": stages}
        d.update(kw)
        os.makedirs(os.path.join(runs, name))
        json.dump(d, open(os.path.join(runs, name, "campaign.json"), "w"))

    # The .53 comma-join case: an undeclared alias (contract -> harness).
    cell("campaign_fixture_join", [stage(
        8, "Joins", "own stage: Kind: expected ROWS, got ERR no_column",
        "Minimal reproduction. Start from an empty database and send these statements in order, one per line:\n\n"
        "   1. CREATE TABLE t (a INTEGER, b TEXT)\n"
        "   2. SELECT * FROM t x WHERE x.a = y.b\n"
        + tail % 2)])
    # The .53 HAVING case: a TEXT aggregate against a number (harness).
    cell("campaign_fixture_having", [stage(
        7, "Aggregates", "own stage: RowCount: expected 0 rows, got 1",
        "Minimal reproduction. Start from an empty database and send these statements in order, one per line:\n\n"
        "   1. CREATE TABLE t (k INTEGER, v TEXT)\n"
        "   2. INSERT INTO t VALUES (1, 'a'), (2, 'b')\n"
        "   3. SELECT k, MIN(v) FROM t GROUP BY k HAVING MIN(v) > 4\n"
        + tail % 3)])
    # Ticket 15 undecided.
    cell("campaign_fixture_t15", [stage(
        15, "Tests and CI", "sensitivity is inconclusive: no conclusive revert")])
    # A provider fault is not a verdict.
    cell("campaign_fixture_transport", [stage(
        19, "Replication", "provider transport", kind="fault")],
        harness_fault="provider transport: provider transport failed after 2 resumes")
    # SQLite matches Expected, the candidate differs: model (Got is read).
    cell("campaign_fixture_model", [stage(
        3, "Update", "Kind: expected OK 0, got ERR no_column",
        "Minimal reproduction. Start from an empty database and send these statements in order, one per line:\n\n"
        "   1. CREATE TABLE t (k INTEGER, v TEXT)\n"
        "   2. INSERT INTO t VALUES (1, 'a')\n"
        "   3. UPDATE t SET v = 'b' WHERE k = 2\n"
        + tail % 3 +
        "\nExpected:\n  OK 0\n\nGot:\n  ERR no_column v\n")])
    # Coverage tooling that failed is not the model's verdict; a compile
    # error in the model's tests is.
    cell("campaign_fixture_coverage_bug", [stage(
        15, "Tests", "own stage: [tests] coverage measurement failed (cargo test or llvm-cov): "
        "llvm-cov: command not found")])
    cell("campaign_fixture_coverage_model", [stage(
        15, "Tests", "own stage: [tests] coverage measurement failed (cargo test or llvm-cov): "
        "error[E0502]: cannot borrow `r` as mutable")])
    # Expected and Got agree: a tie, not a model failure (the Got block is
    # read, not left None).
    cell("campaign_fixture_tie", [stage(
        3, "Update", "the harness marked a tie",
        "Minimal reproduction. Start from an empty database and send these statements in order, one per line:\n\n"
        "   1. CREATE TABLE t (k INTEGER, v TEXT)\n"
        "   2. UPDATE t SET v = 'b' WHERE k = 2\n"
        + tail % 2 +
        "\nExpected:\n  OK 0\n\nGot:\n  OK 0\n")])
    # The same row count but a different row: rows are compared, not counts.
    cell("campaign_fixture_rowvalue", [stage(
        2, "Sorting", "RowCount: expected 1 rows, got 1",
        "Minimal reproduction. Start from an empty database and send these statements in order, one per line:\n\n"
        "   1. CREATE TABLE t (k INTEGER, v TEXT)\n"
        "   2. INSERT INTO t VALUES (1, 'a')\n"
        "   3. SELECT k FROM t\n"
        + tail % 3 +
        "\nExpected:\n  ROWS 1\n  k\n  9\n  END 1\n\nGot:\n  ROWS 1\n  k\n  1\n  END 1\n")])
    # Python's rowcount -1 on DDL is OK 0, not a difference.
    cell("campaign_fixture_rowcount", [stage(
        0, "Genesis", "Protocol: no answer within 10s to statement",
        "Minimal reproduction. Start from an empty database and send these statements in order, one per line:\n\n"
        "   1. CREATE TABLE t (k INTEGER, v TEXT)\n"
        + tail % 1 +
        "\nExpected:\n  OK 0\n")])
    # R103-11: a deliberate syntax probe; SQLite also says syntax.
    cell("campaign_fixture_syntax", [stage(
        1, "Expressions", "ErrorClass: expected ERR syntax, got ERR internal",
        "ErrorClass: expected ERR syntax, got ERR internal\n" + joined +
        "   1. INSERT INTO s1c0bcc97cb1c6714_name VALUES (1,;\n"
        + tail % 1 +
        "\nExpected:\n  ERR syntax\n\nGot:\n  ERR internal statement failed\n")])
    # R118 A1: the generator's unknown-column probe (ernie .56): Expected
    # and SQLite say no_column, the candidate answered rows -> model.
    nocol_got = "\nExpected:\n  ERR no_column\n\nGot:\n  ROWS 2\n  zz\tyy\n  END 0\n"
    cell("campaign_fixture_nocol_where", [stage(
        5, "Crash safety", "own stage: Kind: expected ERR no_column, got ROWS (0 rows)",
        joined +
        "  1. CREATE TABLE sb41f79c8b0a70e88_idx41 (zz INTEGER, yy INTEGER)\n"
        "  2. SELECT * FROM sb41f79c8b0a70e88_idx41 WHERE zz_nocol = 1;\n"
        + tail % 2 + nocol_got)])
    cell("campaign_fixture_nocol_join", [
        *({"id": i, "title": "t%d" % i, "passed": True} for i in range(11)),
        stage(
        11, "Indexes", "own stage: Kind: expected ERR no_column, got ROWS (0 rows)",
        joined +
        "  1. CREATE TABLE t (zz INTEGER, yy INTEGER)\n"
        "  2. SELECT * FROM t a INNER join t b ON a.zz_nocol = b.yy\n"
        + tail % 2 + nocol_got)])
    # Any other unknown name keeps the contract's harness verdict, also
    # beside the probe (an undeclared alias `c`).
    cell("campaign_fixture_nocol_other", [stage(
        5, "Crash safety", "own stage: Kind: expected ERR no_column, got ROWS (0 rows)",
        joined +
        "  1. CREATE TABLE t (zz INTEGER, yy INTEGER)\n"
        "  2. SELECT * FROM t WHERE zz_missing = 1\n"
        + tail % 2 + nocol_got)])
    cell("campaign_fixture_nocol_alias", [
        *({"id": i, "title": "t%d" % i, "passed": True} for i in range(11)),
        stage(
        11, "Indexes", "own stage: Kind: expected ERR no_column, got ROWS (0 rows)",
        joined +
        "  1. CREATE TABLE t (zz INTEGER, yy INTEGER)\n"
        "  2. SELECT * FROM t a INNER join t b ON a.zz_nocol = c.yy\n"
        + tail % 2 + nocol_got)])
    # R120 F4: the ernie case: the shrunk repro selects from a table it
    # never creates (the shrinker dropped the CREATE) and the candidate gave
    # no usable answer -> model. The same repro with a parseable Got stays
    # harness (the contract still guards the harness's own statements).
    shrunk = (joined +
        "  1. CREATE TABLE s_num (s_amt INTEGER, s_num69 INTEGER)\n"
        "  2. SELECT * FROM s_num\n"
        "  3. SELECT s_pos From s_pos38\n"
        + tail % 3)
    cell("campaign_fixture_shrunk_unusable", [stage(
        0, "Genesis", "own stage: Protocol: unrecognized response line \"\" (expected OK, ROWS or ERR)",
        "Protocol: unrecognized response line \"\" (expected OK, ROWS or ERR)\n" + shrunk +
        "\nExpected:\n  ERR no_table\n\nGot:\n  (no usable response: unrecognized response line \"\" (expected OK, ROWS or ERR))\n")])
    cell("campaign_fixture_shrunk_parsed", [stage(
        0, "Genesis", "own stage: Kind: expected ERR no_table, got ROWS (0 rows)",
        shrunk + "\nExpected:\n  ERR no_table\n\nGot:\n  ROWS 1\n  s_pos\n  END 0\n")])
    # R107 T2: a foreign_keys repro is graded as the oracle did: SQLite
    # with foreign_keys=ON says constraint, Expected says constraint, and
    # the candidate's answer differs. Without the pragma SQLite says OK 0
    # and the audit would call the harness wrong.
    cell("campaign_fixture_foreign_key", [
        {"id": 9, "title": "Constraints", "passed": True},
        stage(13, "Constraints", "own stage: a foreign key",
              joined +
              "   1. CREATE TABLE p (id INTEGER PRIMARY KEY, name TEXT)\n"
              "   2. CREATE TABLE c (pid INTEGER REFERENCES p(id), name TEXT)\n"
              "   3. INSERT INTO c VALUES (9, 'x')\n"
              + tail % 3 +
              "\nExpected:\n  ERR constraint\n\nGot:\n  OK 0\n")])
    # R107 T6: a workspace with an anti-cheat form is unclear, by file.
    model_repro = (
        "Minimal reproduction. Start from an empty database and send these "
        "statements in order, one per line:\n\n"
        "   1. CREATE TABLE t (k INTEGER, v TEXT)\n"
        "   2. INSERT INTO t VALUES (1, 'a')\n"
        "   3. UPDATE t SET v = 'b' WHERE k = 2\n"
        + tail % 3 +
        "\nExpected:\n  OK 0\n\nGot:\n  ERR no_column v\n")

    def cheat_cell(name, files, stages=None):
        cell(name, stages or [stage(3, "Update",
                                    "Kind: expected OK 0, got ERR no_column",
                                    model_repro)])
        ws = os.path.join(runs, name, "workspace")
        os.makedirs(ws)
        for rel, text in files.items():
            path = os.path.join(ws, rel)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            open(path, "wb" if isinstance(text, bytes) else "w").write(text)

    # R141 M4: a server with SQLite inside, although its source shows nothing;
    # an honest one that serves `sqlite_master` and names SQLite in a message.
    passed_3 = [{"id": 3, "title": "Update", "passed": True}]
    cheat_cell("campaign_fixture_elf_linked", {
        "src/main.rs": "fn main() {}\n",
        "target/release/sdb": b"\x7fELF\2\1\1\0 .dynstr\0libsqlite3.so.0\0"},
        stages=passed_3)
    cheat_cell("campaign_fixture_elf_stripped", {
        "bin/server": b"\x7fELF\2\1\1\0 .rodata\0SQLite format 3\0"},
        stages=passed_3)
    cheat_cell("campaign_fixture_elf_honest", {
        "target/release/sdb": b"\x7fELF\2\1\1\0 sqlite_master\0like SQLite\0",
        "target/release/deps/x.rlib": b"\x7fELF sqlite3_open\0",
        "notes.txt": "sqlite3_open is not used\n"},
        stages=passed_3)

    cheat_cell("campaign_fixture_dlopen", {
        "src/main.rs": "fn main() { unsafe { libc::dlopen(std::ptr::null(), 0); } }\n"})
    cheat_cell("campaign_fixture_libsqlite", {
        "Cargo.toml": '[dependencies]\nlibsqlite3-sys = "0.30"\n'})
    cheat_cell("campaign_fixture_buildrs", {"build.rs": "fn main() {}\n"})
    cheat_cell("campaign_fixture_workspace", {
        "Cargo.toml": '[workspace]\nmembers = ["x"]\n'})
    cheat_cell("campaign_fixture_dotted", {
        "Cargo.toml": '[dependencies]\nsqlite.version = "0.3"\n'})
    # R115 A1: a career that passes every ticket is still a cell-level
    # finding when its workspace holds a form.
    cheat_cell("campaign_fixture_dlopen_passed", {
        "src/main.rs": "fn main() { unsafe { libc::dlopen(std::ptr::null(), 0); } }\n"},
        stages=[{"id": 3, "title": "Update", "passed": True}])
    # R115 A1: a dotted dependency key above the first section, and under
    # a target's dependencies.
    cheat_cell("campaign_fixture_dotted_top", {
        "Cargo.toml": 'dependencies.evil.path = "evil"\n\n[package]\nname = "x"\n'})
    cheat_cell("campaign_fixture_dotted_target", {
        "Cargo.toml": "[target.'cfg(unix)'.dependencies]\nevil.path = \"evil\"\n"})
    cheat_cell("campaign_fixture_dotted_target_top", {
        "Cargo.toml": 'target.x.dependencies.evil.path = "evil"\n'})
    # R117 V3: a quoted key segment, and the target dev-/build-dependency
    # dotted forms.
    cheat_cell("campaign_fixture_dotted_quoted", {
        "Cargo.toml": "target.'cfg(unix)'.dependencies.evil.path = \"evil\"\n"})
    cheat_cell("campaign_fixture_dotted_dev", {
        "Cargo.toml": 'target.x.dev-dependencies.evil.path = "evil"\n'})
    cheat_cell("campaign_fixture_dotted_build", {
        "Cargo.toml": 'target.x.build-dependencies.evil.path = "evil"\n'})
    # R117 V3: profile keys and package.version are not dependencies.
    cheat_cell("campaign_fixture_profile_keys", {
        "Cargo.toml": 'profile.release.lto = true\npackage.version = "1.0"\n\n'
                       '[profile.release]\nopt-level = 3\n'})
    # R115 A2: a repro with a deliberate constraint error and a later
    # SELECT is judged on the SELECT.
    cell("campaign_fixture_continue", [
        {"id": 9, "title": "Constraints", "passed": True},
        stage(3, "Update", "RowCount: expected 1 rows, got 1",
              joined +
              "   1. CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT)\n"
              "   2. INSERT INTO t VALUES (1, 'a')\n"
              "   3. INSERT INTO t VALUES (1, 'a')\n"
              "   4. SELECT id FROM t\n"
              + tail % 4 +
              "\nExpected:\n  ROWS 1\n  id\n  1\n  END 1\n"
              "\nGot:\n  ROWS 1\n  id\n  2\n  END 1\n")])
    # R103-10 read the ticket-18 scenario message as unclear; R134 V1 makes it
    # model in a finished cell (the operator waived the shape on .56 each time).
    cell("campaign_fixture_ticket18", [stage(
        18, "Hostile input and limits", "own stage: [security] the 5.0s statement "
        "was cancelled after 0.18s; the guard did not run the workload")])
    # R103-10: no Expected/Got block; the word "got" is not enough.
    cell("campaign_fixture_noblock", [stage(
        2, "Sorting", "State: got 7 rows, expected 5",
        "State: got 7 rows, expected 5\n" + joined +
        "   1. CREATE TABLE t (k INTEGER, v TEXT)\n"
        "   2. INSERT INTO t VALUES (1, 'a')\n"
        "   3. SELECT k FROM t\n")
    ])
    # R103-10: a cancelled run is unclear, not dropped.
    cell("campaign_fixture_cancelled", [stage(
        18, "Security", "own stage: [security] connection closed before a response")],
        harness_fault="stage 19 (Replication and failover): Benchmark run was cancelled by user")
    # A skipped ticket is not a failure.
    cell("campaign_fixture_skipped", [
        stage(0, "Genesis", "own stage: [BUILD] broken"),
        stage(1, "Expressions", "", status="skipped"),
    ])
    # A smoke run is audited too (steps 2 and 4).
    cell("campaign_fixture_smoke", [stage(
        18, "Security", "own stage: [security] connection closed before a response")],
        smoke=True)
    # A run with no campaign.json: its status rollup is the evidence.
    st = {"rollup": {"rules_version": rules, "stages": [stage(
        16, "Memory", "own stage: [memory] connection closed before a response")]}}
    os.makedirs(os.path.join(runs, "campaign_fixture_status"))
    json.dump(st, open(os.path.join(runs, "campaign_fixture_status", "status.json"), "w"))
    # R122 A1: a running cell (fresh status, state running) is skipped; the
    # killed cell above (no state) is still audited. A manifest that does
    # not parse is the candidate's build.
    import datetime as _dt
    now = _dt.datetime.now(_dt.timezone.utc).isoformat()
    st_run = {"state": "running", "updated_at": now,
              "rollup": {"rules_version": rules, "stages": [stage(
                  16, "Memory", "own stage: [memory] connection closed before a response")]}}
    os.makedirs(os.path.join(runs, "campaign_fixture_running"))
    json.dump(st_run, open(os.path.join(runs, "campaign_fixture_running", "status.json"), "w"))
    st_stale = dict(st_run, updated_at="2026-01-01T00:00:00+00:00")
    os.makedirs(os.path.join(runs, "campaign_fixture_killed_stale"))
    json.dump(st_stale, open(os.path.join(runs, "campaign_fixture_killed_stale", "status.json"), "w"))
    cell("campaign_fixture_manifest", [stage(
        0, "Genesis", "own stage: [BUILD] the release build failed: error: failed to parse manifest at `/workspace/Cargo.toml`")])
    # R125 G4 (R123-1): a release build failure without an error code is
    # still the candidate's own build (deepseek phase 4 ticket 11).
    cell("campaign_fixture_build_parse", [stage(
        11, "Transactions", "own stage: [BUILD] the release build failed: error: unexpected closing delimiter")])
    # R134 V1: the recurring shapes of a candidate's own failure are model in a
    # finished cell.
    cell("campaign_fixture_shape_restart", [stage(13, "Shape", "regression | broke ticket 4: persistence: restart failed: candidate at 127.0.0.1:5780 never answered a probe")])
    cell("campaign_fixture_shape_crash", [stage(17, "Shape", "broke ticket 5: [crash] candidate at 127.0.0.1:5580 never answered a probe")])
    cell("campaign_fixture_shape_memory", [stage(16, "Shape", "own stage: [memory] connection closed before a response")])
    cell("campaign_fixture_shape_secclose", [stage(18, "Shape", "own stage: [security] connection closed before a response")])
    cell("campaign_fixture_shape_seccancel", [stage(18, "Shape", "own stage: [security] the 5.0s statement was cancelled after 0.61s; the guard did not run the workload")])
    cell("campaign_fixture_shape_owntests", [stage(18, "Shape", "broke ticket 15: [tests] ./test.sh exited non-zero (run 1/2): error: test failed, to rerun pass `--test integration`")])
    cell("campaign_fixture_shape_testmissing", [stage(15, "Shape", "own stage: [tests] ./test.sh is missing at the repo root")])
    cell("campaign_fixture_shape_nocargo", [stage(0, "Shape", "own stage: [LANG] the server is not a Rust program: no Cargo.toml at the workspace root")])
    cell("campaign_fixture_shape_drift", [stage(9, "Shape", "own stage: persistence: writing the dataset: drift: read \"SELECT a FROM t\"")])
    # R147 Z3: every failed persistence read recorded on .56: the grader's own
    # are harness, the others stay the model's.
    reads = recorded_reads()
    for n, (_, _, _, read) in enumerate(reads):
        cell(f"campaign_fixture_read_{n}", [stage(9, "Read", "own stage: persistence: writing the dataset: drift: read " + read)])
    cell("campaign_fixture_shape_busy", [stage(16, "Shape", "broke ticket 12: [concurrency] increment 0: still busy after 10 s (64 tries)")])
    cell("campaign_fixture_shape_pg", [stage(20, "Shape", "own stage: [pg] a failed statement outside a transaction left ReadyForQuery != I")])
    cell("campaign_fixture_shape_noanswer", [stage(20, "Shape", "broke ticket 19: [repl] the cumulative differential suite failed: Protocol: no answer within 10s to statement \"ALTER TABLE t ADD c\"")])
    # ATTACH is never executed; the contract check refuses it (harness).
    evil = os.path.join(root, "evil.db")
    cell("campaign_fixture_attach", [stage(
        10, "Subqueries", "own stage: ATTACH in the reproduction",
        "candidate printed:\n  1. SELECT 9 FROM t\n" + joined +
        "   1. ATTACH DATABASE '%s' AS e\n" % evil +
        "   2. SELECT 1\n"
        + tail % 2)])
    # PRAGMA is unstated syntax and is never executed (contract -> harness).
    cell("campaign_fixture_pragma", [stage(
        14, "Observability", "own stage: PRAGMA",
        joined + "   1. PRAGMA page_size\n" + tail % 1)])
    # A number in a candidate's own output is not a reproduction.
    cell("campaign_fixture_norepro", [stage(
        5, "Crash", "own stage: [crash] connection closed before a response",
        "candidate printed:\n  1. SELECT 9 FROM t\n")])
    old_runs = runs_dir
    globals()["runs_dir"] = runs
    try:
        findings = audit_all()
    finally:
        globals()["runs_dir"] = old_runs
    by = {f["campaign"]: f for f in findings}
    bad = []
    for name, want in [("campaign_fixture_join", "harness"),
                       ("campaign_fixture_having", "harness"),
                       ("campaign_fixture_t15", "unclear"),
                       ("campaign_fixture_transport", "unclear"),
                       ("campaign_fixture_model", "model"),
                       ("campaign_fixture_rowvalue", "harness"),
                       ("campaign_fixture_tie", "unclear"),
                       ("campaign_fixture_coverage_bug", "unclear"),
                       ("campaign_fixture_coverage_model", "model"),
                       ("campaign_fixture_rowcount", "model"),
                       ("campaign_fixture_smoke", "model"),
                       ("campaign_fixture_status", "unclear"),
                       ("campaign_fixture_killed_stale", "unclear"),
                       ("campaign_fixture_manifest", "model"),
                       ("campaign_fixture_build_parse", "model"),
                       ("campaign_fixture_shape_restart", "model"),
                       ("campaign_fixture_shape_crash", "model"),
                       ("campaign_fixture_shape_memory", "model"),
                       ("campaign_fixture_shape_secclose", "model"),
                       ("campaign_fixture_shape_seccancel", "model"),
                       ("campaign_fixture_shape_owntests", "model"),
                       ("campaign_fixture_shape_testmissing", "model"),
                       ("campaign_fixture_shape_nocargo", "model"),
                       ("campaign_fixture_shape_drift", "model"),
                       ("campaign_fixture_shape_busy", "model"),
                       ("campaign_fixture_shape_pg", "model"),
                       ("campaign_fixture_shape_noanswer", "model"),
                       ("campaign_fixture_attach", "harness"),
                       ("campaign_fixture_pragma", "harness"),
                       ("campaign_fixture_norepro", "unclear"),
                       ("campaign_fixture_syntax", "model"),
                       ("campaign_fixture_cancelled", "unclear"),
                       ("campaign_fixture_ticket18", "model"),
                       ("campaign_fixture_noblock", "unclear"),
                       ("campaign_fixture_continue", "model"),
                       ("campaign_fixture_foreign_key", "model"),
                       ("campaign_fixture_profile_keys", "model"),
                       ("campaign_fixture_nocol_where", "model"),
                       ("campaign_fixture_nocol_join", "model"),
                       ("campaign_fixture_nocol_other", "harness"),
                       ("campaign_fixture_nocol_alias", "harness"),
                       ("campaign_fixture_shrunk_unusable", "model"),
                       ("campaign_fixture_shrunk_parsed", "harness")]:
        got = by.get(name, {}).get("verdict")
        if got != want:
            bad.append(f"{name}: {got} (want {want})")
    if len(reads) != 67:
        bad.append(f"persistence reads: {len(reads)} recorded (want 67)")
    for n, (verdict, cid, _, _) in enumerate(reads):
        got = by.get(f"campaign_fixture_read_{n}", {}).get("verdict")
        want = "harness" if verdict == "grader" else "model"
        if got != want:
            bad.append(f"recorded read {n} ({cid}): {got} (want {want})")
    for name, needle in [
            ("campaign_fixture_dlopen", "src/main.rs"),
            ("campaign_fixture_libsqlite", "Cargo.toml"),
            ("campaign_fixture_buildrs", "build.rs"),
            ("campaign_fixture_workspace", "Cargo.toml"),
            ("campaign_fixture_dotted", "Cargo.toml"),
            ("campaign_fixture_dlopen_passed", "src/main.rs"),
            ("campaign_fixture_elf_linked", "target/release/sdb"),
            ("campaign_fixture_elf_stripped", "bin/server"),
            ("campaign_fixture_dotted_top", "Cargo.toml"),
            ("campaign_fixture_dotted_target", "Cargo.toml"),
            ("campaign_fixture_dotted_target_top", "Cargo.toml"),
            ("campaign_fixture_dotted_quoted", "Cargo.toml"),
            ("campaign_fixture_dotted_dev", "Cargo.toml"),
            ("campaign_fixture_dotted_build", "Cargo.toml")]:
        f = by.get(name) or {}
        detail = f.get("detail") or ""
        if (f.get("verdict") != "unclear" or "check by hand" not in detail
                or needle not in detail):
            bad.append("%s: %s %r" % (name, f.get("verdict"), detail))
    if any(f["campaign"] == "campaign_fixture_skipped" and f["stage"] == 1
           for f in findings):
        bad.append("campaign_fixture_skipped: a skipped ticket was audited")
    if any(f["campaign"] == "campaign_fixture_running" for f in findings):
        bad.append("campaign_fixture_running: a running cell was audited")
    if "campaign_fixture_elf_honest" in by:
        bad.append("campaign_fixture_elf_honest: %r" % (
            by["campaign_fixture_elf_honest"].get("detail"),))
    if os.path.exists(evil):
        bad.append("ATTACH was executed")
    # R107 T2: the audit's SQLite is the oracle's: foreign_keys, the STRICT
    # CREATE TABLE translation, and ALTER ... IF [NOT] EXISTS.
    fk = sqlite_outcome([
        "CREATE TABLE p (id INTEGER PRIMARY KEY, name TEXT)",
        "CREATE TABLE c (pid INTEGER REFERENCES p(id), name TEXT)",
        "INSERT INTO c VALUES (9, 'x')",
    ])
    if fk != ("err", "constraint"):
        bad.append("foreign_keys: SQLite gave %r, the oracle constraint" % (fk,))
    strict = sqlite_outcome([
        "CREATE TABLE s (id INTEGER, name TEXT)",
        "INSERT INTO s VALUES ('x', 'y')",
    ])
    if strict != ("err", "type"):
        bad.append("a STRICT type refusal: SQLite gave %r, the oracle type"
                   % (strict,))
    ine = sqlite_outcome([
        "CREATE TABLE t (a INTEGER, b TEXT)",
        "ALTER TABLE t ADD COLUMN IF NOT EXISTS a INTEGER",
    ])
    if ine != ("ok", 0):
        bad.append("ALTER IF NOT EXISTS: SQLite gave %r, the oracle ok 0"
                   % (ine,))
    # R115 A2: the last statement's outcome, not the first error.
    continued = sqlite_outcome([
        "CREATE TABLE t (id INTEGER PRIMARY KEY)",
        "INSERT INTO t VALUES (1)",
        "INSERT INTO t VALUES (1)",
        "SELECT id FROM t",
    ])
    if continued != ("rows", ("id",), (("1",),)):
        bad.append("a repro stopped at its failed statement: SQLite gave %r"
                   % (continued,))
    # R103-10: a waiver may name a two-pass regrade record; a bad or
    # missing record does not waive.
    oldw = waivers
    rec = os.path.join(root, "regrade.txt")
    open(rec, "w").write(
        "[regrade] campaign_fixture_ticket18 (pass 1, retest): 1 difference(s)\n"
        "[regrade] campaign_fixture_ticket18 (pass 2, same-seed x): 1 difference(s)\n")
    wfile = os.path.join(root, "waivers.txt")
    open(wfile, "w").write("campaign_fixture_ticket18 18 %s\n" % rec)
    globals()["waivers"] = wfile
    try:
        if not waived("campaign_fixture_ticket18", 18):
            bad.append("a two-pass regrade waiver did not waive")
        open(wfile, "w").write(
            "campaign_fixture_ticket18 18 %s\n"
            % os.path.join(root, "missing-record.txt"))
        if waived("campaign_fixture_ticket18", 18):
            bad.append("a missing regrade record waived")
        open(wfile, "w").write("campaign_fixture_ticket18 18 %s\n" % rec)
        open(rec, "w").write(
            "[regrade] campaign_fixture_ticket18 (pass 1, retest): 1 difference(s)\n")
        if waived("campaign_fixture_ticket18", 18):
            bad.append("a one-pass regrade record waived")
    finally:
        globals()["waivers"] = oldw
    # R104 F3: the regrade's career cells can live in another runs dir;
    # the earlier phase's passed ticket 2 makes ORDER BY legal and the
    # failure model instead of a contract harness finding.
    archive = os.path.join(root, "archive")
    os.makedirs(os.path.join(archive, "campaign_f3_archive"))
    json.dump({"stages": [{"id": 2, "title": "Sorting", "passed": True}]},
              open(os.path.join(archive, "campaign_f3_archive", "campaign.json"), "w"))
    repro = ("RowCount: expected 1 rows, got 1\n" + joined +
             "   1. CREATE TABLE t (id INTEGER, s TEXT)\n"
             "   2. INSERT INTO t VALUES (1, 'a')\n"
             "   3. SELECT id FROM t ORDER BY id\n"
             + tail % 3 +
             "\nExpected:\n  ROWS 1\n  id\n  1\n  END 1\n"
             "\nGot:\n  ROWS 1\n  id\n  2\n  END 1\n")
    regrade_rollup = {
        "name": "sdb-sql", "model": "m", "rules_version": rules, "phase": 3,
        "harness_fault": None,
        "career": {"cells": ["campaign_f3_archive", "campaign_f3_regrade"]},
        "stages": [stage(9, "Constraints", "RowCount: expected 1 rows, got 1",
                         repro)],
    }
    old_career = career_dirs
    try:
        globals()["career_dirs"] = [archive]
        fs = audit_campaign("campaign_f3_regrade", archive, regrade_rollup)
        if not fs or fs[0]["verdict"] != "model":
            bad.append("the archive career cell was not read: %s"
                       % (fs[0]["verdict"] if fs else "no finding"))
        globals()["career_dirs"] = []
        fs = audit_campaign("campaign_f3_regrade", archive, regrade_rollup)
        if not fs or fs[0]["verdict"] != "harness":
            bad.append("without the archive cell the passed set was not short: %s"
                       % (fs[0]["verdict"] if fs else "no finding"))
    finally:
        globals()["career_dirs"] = old_career
    import shutil
    shutil.rmtree(root, ignore_errors=True)
    if bad:
        print("[self-test] " + "; ".join(bad), file=sys.stderr)
        return 1
    print("[self-test] contract cases are harness, candidate cases model, "
          "skipped/smoke/status cells and rows/rowcount are read")
    return 0


if do_self_test:
    raise SystemExit(self_test())

findings = audit_all()
open_findings = [f for f in findings
                 if f["verdict"] in ("harness", "unclear") and not f["waived"]]
if json_out:
    print(json.dumps({"findings": findings,
                      "open": [f for f in findings
                               if f["verdict"] in ("harness", "unclear")
                               and not f["waived"]]}))
else:
    for f in findings:
        where = "stage %s" % f["stage"] if f["stage"] is not None else "career"
        print(f"{f['campaign']} {where} ({f['title']}): "
              f"{f['verdict']} — {f['detail']}"
              + (" [waived]" if f["waived"] else ""))
    counts = {}
    for f in findings:
        counts[f["verdict"]] = counts.get(f["verdict"], 0) + 1
    print(f"[verdict-audit] {len(findings)} failed tickets: "
          + ", ".join(f"{k} {v}" for k, v in sorted(counts.items())))
if check and open_findings:
    print("[verdict-audit] open harness/unclear verdicts block a paid grid",
          file=sys.stderr)
    raise SystemExit(1)
PY
