# Test strategy before paid runs (proposed 2026-11-29, not yet a rule)

Operator, 2026-11-29: "this is happening very often that I start the grid
and we find more problems; we have to test with free models better".

## What it has cost

Recorded phases (the larger of bill and list): `.45` $58.11, `.46` $5.03,
`.47` $9.75, `.48` $10.08, `.50` $6.48, `.51` $2.84, `.53` $19.23 so far.
Not all was wasted (some was published), but each new version superseded
the one before it.

## Why the bugs reached paid runs

| Found on 2026-11-29 | Cheapest test that catches it |
|---|---|
| comma joins, `HAVING` types, join wording, error probes | a **contract check** of 100k generated statements; no model, seconds |
| ticket 18's one-column tables and fast answers | the same check over every scenario's statements |
| dropped connection, docker errors, perf hang | **fault injection** on the stub and the sandbox |
| ticket 15 undecided, false holds, missing Board career | **regrade and replay** of finished careers |
| git hooks, hold semantics, canary gate | code review |

The free canary couldn't catch them: one phase (tickets 0-6), it checks
PASS and the key only, and nobody read its failures. The proofs grade a
reference built to pass. A free model alone is not enough either: a weak
one rarely reaches tickets 7-20, and a failure nobody audits looks like a
model failure.

## The ladder: each step must pass before the next

| Step | What | Cost | Time |
|---|---|---|---|
| 1 | **Contract check**: every generated statement and scenario statement is legal under the ticket text (types, names declared, column counts, stated syntax); run in the gate | $0 | minutes |
| 2 | **Regrade**: the saved workspaces of finished careers (muse's 76.0, 70.0, 64.0; mimo's 68.6; haiku, deepseek, glm) graded on the new code; **every changed verdict is explained**. The muse 76.0 server is a second, independent "correct" candidate beside the reference | $0 | hours |
| 3 | **Fault injection**: socket closed mid-session, proxy gone, docker exec failing, disk fill failing, power cut in each phase, then restart; each ends as a fault or a resume, never a score | $0 | hours |
| 4 | **Free pilot, all four phases**: phases 2-4 start from a saved strong workspace (a *seeded* start), so free models exercise tickets 7-20; two models | $0 | 2-4 days (quota) |
| 5 | **Verdict audit**: every failed round of steps 2 and 4 is classified model / harness / unclear, with the repro checked against SQLite and the contract; any harness or unclear verdict returns to step 1 | $0 | same day |
| 6 | **One paid pilot career** on the cheapest strong model (muse, $1.0-1.3 in `.53`, 3-5 h), audited the same way | about $1.50 | 1 day |
| 7 | **The line-up**: per model, career 1 alone and audited, then 2-3 in parallel | paid | - |

**Exit rule for the free steps:** two rounds in a row of steps 2-5 with no
new harness finding. **Stop rule:** a paid grid stops on the first
harness finding that can change a score, and every later model waits.

## Limits of this plan

- Free quota: 1,000 requests a day for all free models, 20 a minute; a
  free phase took 653 turns in the `.53` canary (a turn is at least one request), so about one phase
  a day. Free endpoints vary and can disappear (`ling-3.2-flash:free` was
  absent on 2026-11-29).
- Seeded phases are for testing only; never on the Board.
- A clean ladder lowers the risk; it can't prove there are no bugs.
- Rules fixed before step 6: no new rule until the line-up ends, unless
  the stop rule fires.
