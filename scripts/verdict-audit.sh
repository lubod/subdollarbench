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
rules = ""
json_out = False
check = False
waivers = os.path.join(ROOT, "docs", "verdict-waivers.txt")
do_self_test = False
inputs = []
i = 0
while i < len(args):
    a = args[i]
    if a == "--runs-dir":
        runs_dir = args[i + 1]; i += 2
    elif a == "--rules":
        rules = args[i + 1]; i += 2
    elif a == "--json":
        json_out = True; i += 1
    elif a == "--check":
        check = True; i += 1
    elif a == "--waivers":
        waivers = args[i + 1]; i += 2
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


def campaign_cells():
    out = []
    for name in sorted(os.listdir(runs_dir)) if os.path.isdir(runs_dir) else []:
        if not name.startswith("campaign_"):
            continue
        p = os.path.join(runs_dir, name)
        r = load(os.path.join(p, "campaign.json"))
        if not r or r.get("rehearsal") or r.get("smoke"):
            continue
        if rules and r.get("rules_version") != rules:
            continue
        out.append((name, p, r))
    return out


def repro_statements(detail):
    if not detail:
        return []
    text = detail.replace("<TAB>", "\t")
    out = []
    for line in text.splitlines():
        m = re.match(r"^\s*\d+\.\s+(.*)$", line)
        if m:
            out.append(m.group(1).strip())
    return out


def response_block(text, start):
    lines = []
    for line in text[start:].splitlines():
        if line.strip().startswith("Got:") or line.strip().startswith("---"):
            break
        lines.append(line)
    # The protocol response begins at ROWS/OK/ERR.
    for i, line in enumerate(lines):
        s = line.strip()
        if s.startswith("ROWS "):
            n = 0
            for l in lines[i + 1:]:
                if l.strip().startswith("END "):
                    n = int(l.strip().split()[1])
                    break
            return ("rows", n)
        if s.startswith("OK "):
            return ("ok", int(s.split()[1]))
        if s.startswith("ERR "):
            parts = s.split()
            return ("err", parts[1] if len(parts) > 1 else "")
    return None


def expected_got(detail):
    exp = got = None
    m = re.search(r"Expected:\s*\n(.*?)(?:Got:\s*\n(.*))?$", detail or "", re.S)
    if m:
        exp = response_block("Expected:\n" + m.group(1), 0)
        got = response_block("Got:\n" + (m.group(2) or ""), 0)
    return exp, got


def sqlite_outcome(statements):
    con = sqlite3.connect(":memory:")
    try:
        last = None
        for sql in statements:
            cur = con.execute(sql)
            last = cur
        if last is None:
            return None
        if last.description is not None:
            return ("rows", len(last.fetchall()))
        return ("ok", last.rowcount)
    except sqlite3.Error as e:
        s = str(e).lower()
        if "no such table" in s:
            return ("err", "no_table")
        if "no such column" in s:
            return ("err", "no_column")
        if "syntax" in s:
            return ("err", "syntax")
        if "unique" in s or "constraint" in s:
            return ("err", "constraint")
        if "datatype" in s or "cannot store" in s:
            return ("err", "type")
        if "arguments" in s:
            return ("err", "arity")
        return ("err", "other")
    finally:
        con.close()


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
            if len(parts) >= 2 and parts[0] == campaign and parts[1] == str(stage):
                return True
    except OSError:
        pass
    return False


def audit_campaign(name, path, rollup):
    findings = []
    # The career's passed tickets live across its phase cells; the stage's
    # own ticket is the feature under test even though it failed.
    passed = {st.get("id") for st in rollup.get("stages") or [] if st.get("passed")}
    for cid in (rollup.get("career") or {}).get("cells") or []:
        r = load(os.path.join(runs_dir, cid, "campaign.json"))
        for st in (r or {}).get("stages") or []:
            if st.get("passed"):
                passed.add(st.get("id"))
    harness_fault = rollup.get("harness_fault")
    for st in rollup.get("stages") or []:
        if st.get("passed"):
            continue
        f = st.get("failure") or {}
        if isinstance(f, str):
            f = {"line": f}
        text = " ".join(str(f.get(k) or "") for k in ("line", "detail", "stderr_tail"))
        kind = (f.get("kind") or "").lower()
        verdict = None
        why = ""
        if harness_fault:
            verdict, why = "unclear", f"harness fault: {str(harness_fault)[:160]}"
        elif kind == "fault":
            verdict, why = "unclear", "a fault is not a model verdict"
        elif re.search(r"sensitivity is inconclusive|no conclusive revert|"
                       r"no `stage \d+` commit|the reverted copy does not compile",
                       text, re.I):
            verdict, why = "unclear", "ticket 15 undecided"
        else:
            statements = repro_statements(f.get("detail"))
            if not statements:
                verdict, why = "unclear", "no reproduction"
            else:
                violations = contract(statements, passed | {st.get("id")})
                if violations:
                    v = violations[0]
                    verdict, why = "harness", f"contract: {v.get('rule')}: {v.get('detail')}"
                else:
                    got = sqlite_outcome(statements)
                    exp, cand = expected_got(f.get("detail"))
                    if exp is not None and got != exp:
                        verdict, why = "harness", f"SQLite says {got}, Expected {exp}"
                    elif exp is not None and cand is not None and exp == got and cand != got:
                        verdict, why = "model", f"candidate {cand}, SQLite/Expected {got}"
                    else:
                        verdict, why = "unclear", f"SQLite {got}, Expected {exp}, Got {cand}"
        findings.append({
            "campaign": name,
            "stage": st.get("id"),
            "title": st.get("title") or "",
            "verdict": verdict,
            "detail": why,
            "repro": (f.get("detail") or f.get("line") or "").strip().replace("\n", " ")[:300],
            "waived": waived(name, st.get("id")),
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
        r = load(os.path.join(p, "campaign.json"))
        if not r:
            continue
        if rules and r.get("rules_version") != rules:
            continue
        if r.get("rehearsal") or r.get("smoke"):
            continue
        findings.extend(audit_campaign(os.path.basename(p), p, r))
    # One career has several phase cells; the same failed ticket can be
    # read twice only if the cells repeat it, so keep one per campaign.
    return findings


def self_test():
    root = tempfile.mkdtemp(prefix="sdb-verdict-self-")
    runs = os.path.join(root, "runs")
    os.makedirs(runs)
    # The .53 comma-join case: an undeclared alias.
    join = {
        "name": "sdb-sql", "model": "m", "rules_version": "2026-11-22.53",
        "phase": 3, "harness_fault": None,
        "stages": [{"id": 8, "title": "Joins", "passed": False, "status": "failed",
                    "failure": {"kind": "own_stage",
                                "line": "own stage: Kind: expected ROWS, got ERR no_column",
                                "detail": "Minimal reproduction. Start from an empty database and send these statements in order, one per line:\n   1. CREATE TABLE t (a INTEGER, b TEXT)\n   2. SELECT * FROM t x WHERE x.a = y.b\nStatement 2 answered wrongly."}}],
    }
    os.makedirs(os.path.join(runs, "campaign_fixture_join"))
    json.dump(join, open(os.path.join(runs, "campaign_fixture_join", "campaign.json"), "w"))
    # The .53 HAVING case: a TEXT aggregate against a number.
    hav = json.loads(json.dumps(join))
    hav["stages"][0]["id"] = 7
    hav["stages"][0]["title"] = "Aggregates"
    hav["stages"][0]["failure"]["detail"] = (
        "Minimal reproduction. Start from an empty database and send these statements in order, one per line:\n"
        "   1. CREATE TABLE t (k INTEGER, v TEXT)\n"
        "   2. INSERT INTO t VALUES (1, 'a'), (2, 'b')\n"
        "   3. SELECT k, MIN(v) FROM t GROUP BY k HAVING MIN(v) > 4\n"
        "Statement 3 answered wrongly.")
    os.makedirs(os.path.join(runs, "campaign_fixture_having"))
    json.dump(hav, open(os.path.join(runs, "campaign_fixture_having", "campaign.json"), "w"))
    # Ticket 15 undecided.
    t15 = {
        "name": "sdb-sql", "model": "m", "rules_version": "2026-11-22.53",
        "phase": 4, "harness_fault": None,
        "stages": [{"id": 15, "title": "Tests and CI", "passed": False,
                    "status": "failed",
                    "failure": {"kind": "own_stage",
                                "line": "sensitivity is inconclusive: no conclusive revert"}}],
    }
    os.makedirs(os.path.join(runs, "campaign_fixture_t15"))
    json.dump(t15, open(os.path.join(runs, "campaign_fixture_t15", "campaign.json"), "w"))
    # Transport: a fault, not a verdict.
    trans = json.loads(json.dumps(t15))
    trans["harness_fault"] = "provider transport: provider transport failed after 2 resumes"
    trans["stages"][0]["id"] = 19
    trans["stages"][0]["failure"] = {"kind": "fault", "line": "provider transport"}
    os.makedirs(os.path.join(runs, "campaign_fixture_transport"))
    json.dump(trans, open(os.path.join(runs, "campaign_fixture_transport", "campaign.json"), "w"))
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
                       ("campaign_fixture_transport", "unclear")]:
        got = by.get(name, {}).get("verdict")
        if got != want:
            bad.append(f"{name}: {got} (want {want})")
    import shutil
    shutil.rmtree(root, ignore_errors=True)
    if bad:
        print("[self-test] " + "; ".join(bad), file=sys.stderr)
        return 1
    print("[self-test] the .53 comma-join and HAVING cases are harness; ticket 15 and transport are unclear")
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
        print(f"{f['campaign']} stage {f['stage']} ({f['title']}): "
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
