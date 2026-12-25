# Campaigns roadmap

This file is the roadmap only. The work itself happens in round files
(`docs/rounds/`), following the process in `/AGENTS.md`. The full history
up to 2026-10-22 is in
`docs/rounds/archive/TODO_CAMPAIGNS-to-2026-10-22.md`. Older IDs cited
in code comments (C2, the grid log, M8 and so on) are defined there.

## Where we are (2026-10-22)

- **One active campaign: sdb-sql.** A 21-ticket ladder (0-20, 76
  points). The model builds a SQL server, which is graded by comparison
  with SQLite. Spec: `docs/PROPOSAL-sdb-sql.md`.
- **Career mode:** 4 phases, each its own cell under $0.99. Each phase
  continues the previous one's workspace, data and ladder state; a
  ticket that failed earlier can get a catch-up retry at 0.4x.

  | Phase | Tickets | Max points |
  |---|---|---|
  | 1. Core + durability | 0-6 | 10 |
  | 2. Relational | 7-10 | 12 |
  | 3. Engine | 11-15 | 22 |
  | 4. Hard | 16-20 | 32 |

- **First full career** (rules `.36`, Haiku 5.5, effort high): **39.8/76
  for $2.66**. No harness fault; carry-over, rollback and catch-up all
  worked. It exposed rounds 22-23.

## Next rounds

| Round | Theme | Status |
|---|---|---|
| [22](docs/rounds/22.md) | Crash grading (F2), timeout feedback (F1), `waiting` status (F3) | merged |
| [23](docs/rounds/23.md) | "What does a dollar buy": dollars, not turns, limit a session | merged |
| [24](docs/rounds/24.md) | The rules fingerprint covers sdb-sql; price snapshot | merged |
| [25](docs/rounds/25.md) | Display follow-ups (rounds 22-24) | merged |
| [26](docs/rounds/26.md) | Turns inside an attempt follow the dollar rule (R23-7) | merged |
| [27](docs/rounds/27.md) | Freeze prerequisites: stable stamp (R24-4), snapshot ids (R24-6), list price vs bill (R26-2), missing live proofs, flake bar | merged |
| [28](docs/rounds/28.md) | Freeze hardening: oracle in the stamp (R27-8), one path list (R27-9), flake-bar ergonomics (R27-4), build digest test (R27-5), cap shown (R27-7) | merged |
| [29](docs/rounds/29.md) | The freeze: stamp/label fixes (R28-2..4), CI (D1), final rules version (history names R27-6) | merged |
| [30](docs/rounds/30.md) | CI matches the bench (1.92.0 pin) and runs once; `/api/status` rules version; needle checks print the log; toolchain is graded | merged |
| [31](docs/rounds/31.md) | A failed live proof keeps its evidence (after the stage-18 `infra_error` in the first bar) | merged |
| — | The 20-pass flake bar on 30's merged content: **PASS** on `7f7e15b`, 500/500 (`31.md`, "After the merge"); the first bar on `5ebad6e` failed once (`27.md`) | done |
| [32](docs/rounds/32.md) | CI builds the sandbox image; Node 24 actions | merged |
| [33](docs/rounds/33.md) | The CI sandbox runs as the runner's UID | merged |
| [35](docs/rounds/35.md) | CI skips two tests that need the bench host; ratchet 83 on active code | merged |
| [34](docs/rounds/34.md) | The freeze declaration (AGENTS.md, `docs/DECISIONS.md` #20-21) | merged |
| [36](docs/rounds/36.md) | The candidate's image is stamped; host UID; stage-4 re-seed (rules `.42`) | merged |
| [37](docs/rounds/37.md) | Tests don't share host state; pool readiness; pdf self-skip; CI runs the whole fast set | merged |

## After the freeze: validation

- **Done: the image-stamp round** (round 36, rules `.42`): the image ID
  is stamped and chains need the same image; the image build uses the
  host's UID and GID; an empty stage-4 dataset moves to the next seed.
- **Done: round 37, test infrastructure:** no shared host ports or
  temp paths between tests (with a port-table check), workers 0-7 left
  to live cells, pool readiness, pdf self-skip, CI without round 35's
  skips, and the rollup's image from the first ticket.
- **The fastest route to publishing** (operator, 2026-10-27, "a a pick").
  It replaces "plan a a"'s D1: the cleanup now waits until after
  publishing. Every published cell then shares one fingerprint, the
  current one. Cells after the deletion start a new fingerprint on the
  same rules version.
  - **D2:** a clean calibration career counts as deepseek's first grid
    career. Clean means no harness fault, and stop reasons mostly
    `dollars`.
  - **Pre-approved** (operator, 2026-10-27, "pre-approve all"). The
    reviewer runs these without asking again, each only when its
    conditions hold:
    1. **Merge round 44:** the review has no blockers, the gate is
       PASS, and no cell is running.
    2. **Deploy:** release build and service restart after that merge.
    3. **The calibration career:** the bar says `RESULT: PASS` for the
       current graded content, the tree is clean, and no other cell or
       engine run is active.
    4. **The grid:** the 11 remaining careers, one at a time, rotating
       deepseek → haiku → luna → glm; since 2026-10-28, muse-spark and
       gemini-flash-lite in place of luna and glm (operator: "swap for
       priced models").

    **Stop and wait for the operator** at any of these:
    - a harness fault;
    - a phase over $0.99;
    - a phase that fails for a harness reason (`infra_error`);
    - a new model whose first phase faults;
    - the grid's spend passing $40;
    - a phase in calibration that stops on wall time or turns, not the
      budget cap or the end of its ladder. Finishing a phase's tickets
      under the cap is fine: haiku's archived phase 2 ended at $0.705
      with its ladder done.

    Publishing (`publish.sh --yes`) is **not** pre-approved.
  - **Order:**
    1. **The bar on master's graded content** (`flake-9c90cfcf4b7b.txt`):
       resumed 2026-10-27 at 126/500; **`RESULT: PASS`, 500/500, at
       22:01Z** (`37.md`, "After the merge").
    2. **Calibration:** one deepseek-v4.1-flash-1017 career, then the
       grid, one cell at a time. D3 = (a), changed 2026-10-28 (below):
       deepseek-v4.1-flash-1017, claude-haiku-5.5,
       muse-spark-1.3-contributor and gemini-2.5-flash-lite, 3 careers each
       (about 50 h, $30-35).
    3. **Round 44, merged `a3a4e19` before calibration:** careers on the
       public board, the results page, the variance check, and
       `scripts/publish.sh` to the operator's VPS (D4 = a). No graded or
       fingerprinted file.
       **Calibration done, clean** (2026-10-27T22:15Z to
       2026-10-28T03:33Z): deepseek-v4.1-flash-1017, **70/76 for
       $1.860** (phases 10/10 $0.355, 12/12 $0.489, 22/22 $0.383, 26/32
       $0.633). Stops: `ready` and `dollars`, one `crash` (s14: the model's
       own `kill $(cat /proc/<pid>/stat)` hit its agent; the ticket
       passed). No harness fault, `infra_error`, wall or turns stop. It is
       deepseek's first grid career (D2). The grid follows.
       **Grid career 1, Haiku 5.5:** 66.4/76 for $2.322 (8.8 $0.291,
       12.0 $0.685, 19.6 $0.671, 26.0 $0.676); lite on 5 and 11, s16
       failed. Clean.
       **D3 changed** (operator, 2026-10-28, "swap for priced models"):
       luna (`openai/gpt-6-luna`) and glm (`z-ai/glm-5.3-flash`) are
       not in the graded price snapshot (`src/cost/model_prices.json`),
       and `sql-cell.sh` refused luna's first phase before any API call
       ($0 spent). Adding them would change the fingerprint, and the
       careers already run would need rerunning. Replaced by priced
       models: **`meta/muse-spark-1.3-contributor`** ($0.10/$0.20) and
       **`google/gemini-2.5-flash-lite`** ($0.10/$0.40). The remaining
       10 careers rotate muse-spark → gemini-flash-lite → deepseek →
       haiku. Luna and glm can join with v2 (round 45 bumps the rules
       anyway).
       **Restart** (operator, 2026-10-28, after muse-spark hit 8 h in
       phase 1): "replace" with gpt-6-luna, mimo-v2.6-flash and
       qwen3.8-flash ("use qwen 3.8 flash", in place of 3.6); "prices + 42, then bar"; "5 models". Round 46 adds
       the three prices (graded: the fingerprint changes) and merges
       with round 42; one full gate and one 20-pass bar on the merged
       master; then the grid starts from zero: deepseek, haiku, luna,
       mimo, qwen, 3 careers each (15 careers, ~$35, ~3 days). The `.42`
       careers on the old fingerprint (deepseek 70.0, Haiku 66.4,
       muse-spark phase 1, stopped by the reviewer on "stop it") stay
       unpublished. Tiered prices: open
       question Q8.
       **Stopped again, 2026-10-29** (operator: "ok stop it and fix it"):
       the restarted grid's first cell (deepseek career 1, phase 1) wrote
       Python again, as every model has; stopped at ticket 5 (6/10, about
       $0.17). The `.42` grid is not published. Round 45 (the perf score,
       rules `.43`) goes first; the grid starts again on `.43`.
    4. **Variance check, then publish.**
    5. **v2, the perf score** (operator, 2026-10-28: "double down on
       performance and latency"; publish `.42` first): round 45 (draft),
       rules `.43`, a new bar and a new grid. Round 47 shows it on the
       board.
       Round 48 (draft, operator 2026-10-29 "ok plan it") runs the v2
       grid's careers in parallel lanes: about 28 h for 15 careers with
       3 lanes, instead of about 82 h.
    6. **Opened during the grid** (operator, 2026-10-28: "work on next
       rounds ... without waiting"; the fast gate may run next to a
       cell, AGENTS.md): 39 (GUI) and 41 (CLI and API, plus R38-1)
       merge in career gaps; 42 (`tui`), 43 (deletion) and 45 (perf
       score) are built on their branches and merge after publishing,
       in that order, with one bar for all three.
  - **Round 40: back to draft until after the grid** (round 44 D3). It
    doesn't block calibration: `sql-cell.sh` passes the official values, and the
    reviewer checks the clean tree and the bar by hand before each cell.
  - **Round 38:** merged `ba83d58`.
- **After publishing:** `campaign next <id>` (the round 40 analysis).
  Round 42's `tui` covers the cells list and the ticket table.
- **Calibration and test cells** (after round 23): the test model is
  `openrouter/deepseek/deepseek-v4.1-flash-1017` (operator, 2026-10-22;
  $0.15 / $0.60 per M tokens). Use Haiku only when a second price point is
  needed. Stop reasons should be mostly `dollars`.
- **Grid:** 3-4 cheap models x 3 careers each, on the frozen rules.
- **The bar:** the spread between models must be larger than the spread
  between one model's own careers, and the ranking must hold across
  reruns. If it doesn't, fix variance before publishing.
- **Publish:** points vs dollars (a Pareto view), survival curve
  P(ticket >= i), $/ticket, and regression-free rates.

## The next grid (draft; operator, 2026-11-06)

- **Models (9):**
  - rerun: `deepseek/deepseek-v4.1-flash-1017`, `xiaomi/mimo-v2.6-flash`,
    `anthropic/claude-haiku-5.5`, `openai/gpt-6-luna`, `qwen/qwen3.8-flash`;
  - new: `tencent/hy4`, `minimax/minimax-m3.1-flash`,
    `openai/gpt-6-luna-pro`, `xiaomi/mimo-v2.6-pro`.

  The four new models need entries in `src/cost/model_prices.json`
  (graded, so it goes into a round with a bar).
- **Set aside:** `google/gemini-3.8-flash`, `z-ai/glm-5.3-flashx`.
  Optional wildcards: `inception/mercury-3`, `nvidia/nemotron-3.5-super-vl`,
  `inclusionai/ling-3.1-flash`.
- **No smoke phase for Hy4** (operator). The $0 rehearsal stays.
- **Estimate:** 27 careers, about $68 at list price and about $75 billed;
  about 2.7 days with 3 lanes, about 2 with 4.
- **Decided (operator, 2026-11-06, "go with recommendations"):**
  - **no rerun** of the five v2 models: only the four new models, 12
    careers (about $35 billed, about 1.2 days);
  - one board per **rules version**, with every fingerprint shown
    (round 66 F2);
  - **no Q9 (b)** in this grid;
  - **3 lanes**;
  - a top-up to at least $40 before the grid.

  The plan: round 65 (blockers) → round 66 (prices, the fingerprint
  rule) → one bar → the rehearsal → the grid.
- **One model at a time, cheapest first** (operator, 2026-11-07):
  1. minimax-m3.1-flash;
  2. gpt-6-luna-pro;
  3. mimo-v2.6-pro;
  4. hy4.

  The operator looks at each model's results before the next.
  - Minimax runs off-peak only: its catalog price is 2× during
    01:00-15:00 UTC, which the snapshot's base rate doesn't count.
  - The bar on `589e9fd33cd2` (rounds 65 and 66) passed, 545/545, on
    2026-11-07 at 15:31 UTC.
  - The minimax step (operator: "start minimax") is armed as
    `sdb-grid-arm` (`runs/grid-arm-minimax.sh`): a $0 rehearsal, then
    `runs/grid-v21-minimax.careers` (3 careers), 3 lanes, `--cap 10`,
    and its own ledger `runs/.grid-v21-minimax-ledger.tsv`. The script
    refuses to start inside the 2× hours.
  - **Stopped 2026-11-08** (operator): minimax was billed 1.75× its
    snapshot price, because OpenRouter routes across providers (R66-5).
    Its runs are hidden. Round 67 pins one provider per model; minimax
    reruns after round 67's bar, then luna-pro, mimo-pro and hy4.
  - **Minimax rerun done 2026-11-08** (pinned `gmicloud/fp8`, bar waived,
    DECISIONS #26): median career 11.4 / 76 (1.2, 11.4, 17), last of 6.
    $7.61 at list, $5.64 billed (0.74×). Every phase 1 scored 0 (no
    `go.mod`; ticket 0's $0.09 spent).
  - **Luna-pro started 2026-11-08 17:18 CET** (operator: "start luna"):
    `runs/grid-arm-luna-pro.sh`, a $0 rehearsal, then
    `runs/grid-v21-luna-pro.careers` (3 careers), 3 lanes, `--cap 12`,
    ledger `runs/.grid-v21-luna-pro-ledger.tsv`. The `@openai` pin was
    checked live (served by OpenAI, not `openai/fast` at 2×).
  - **Luna-pro done 2026-11-09 02:48 CET:** median career 58.4 / 76
    (55.8, 58.4, 62.2), #3 of 7. $7.37 at list, $6.82 billed (0.93×).
    Deployed with rounds 69-71; bundle `portal/sdb-results-2026-11-09.zip`.
  - **Mimo-pro started 2026-11-09 07:02 CET** (operator: "start mimo"):
    `runs/grid-arm-mimo-pro.sh`, same shape, ledger
    `runs/.grid-v21-mimo-pro-ledger.tsv`. The `@xiaomi/fp8` pin was
    checked live (served by Xiaomi, bill = snapshot exactly). The balance
    at start was $13.34; at up to $0.99 a phase the grid may pause on the
    balance preflight near the end until a top-up.
  - **Mimo-pro stopped 2026-11-09 08:45 CET** (operator: "stop mimo"):
    two of three phase 1 runs spent ticket 0's $0.09 writing probe
    scripts against the reference server (`probe_ref*.py`) and never a
    server, at 2-5 min per turn (up to 321 s); the third passed ticket 0
    and failed ticket 1. A full grid would have taken 1-1.5 days. Its 5
    paid runs carry `.portal_hidden`; the ledgers and logs stay. Not
    ranked. Round 72 deployed at the stop (bundle
    `portal/sdb-results-2026-11-09.zip`, rebuilt at 08:47 CET).
  - **Hy4 blocked 2026-11-09** (operator: "start hy4"; not started): the
    sandbox's omp (18.8.0, `subdollar-sandbox:latest`) resolves
    `openrouter/tencent/hy4` to **`tencent/hy4-preview`**, a different
    model at 2× the price ($0.834 / $2.501). With the `@tencent/fp4` pin
    the call 404s (the preview has no such endpoint); unpinned, it would
    run the wrong model. The host's omp 18.11.1 resolves it correctly
    once its catalog refreshes (served `tencent/hy4-20261104` by
    Tencent, bill = snapshot), and a `models.yml` entry doesn't change
    18.8.0's choice. The other 8 grid models resolve exactly (checked
    live through omp, 2026-11-09). Options: skip hy4; or a harness round
    that upgrades the sandbox's omp (a new image fingerprint, and the
    question of whether that changes what the candidate sees).
  - **Decided 2026-11-09 (operator: "1"): hy4 is skipped.** This grid
    ends at 7 ranked models (21 careers). The next grid upgrades the
    sandbox's omp under a new rules version and reruns every model
    (`docs/DECISIONS.md` #28).
- **Next models (operator, 2026-11-09):** `z-ai/glm-5.3-flash`, and
  maybe `inclusionai/ling-3.1-flash`, on the current harness (same rules
  as the 7 ranked). Order: round 68 (the bar only for grader changes, the
  pre-grid model check), then round 73 (their pinned rows), then one
  model at a time with a $0 rehearsal.
- **Minimax withdrawn 2026-11-09** (`docs/DECISIONS.md` #29): GMICloud
  broke its tool calls. Board: 6 models; new bundle
  `portal/sdb-results-2026-11-09.zip` (replace the public one). Reruns
  on `minimax` after rounds 68 and 73.
- **Rules bump decided 2026-11-09** (operator, R74-1 → "1"): round 74
  found the prompt gave every model the wrong `ref-sql` port; round 75
  bumps the rules version, pins a current omp, grades what the candidate
  sees, and pins 10 models; then **every model reruns** on the new board
  (about $60-75). **No paid cell on master until round 75 merges.**
- **The `.46` grid** (operator, 2026-11-09): one model at a time, the
  operator looks at each before the next; untested first, cheapest
  first: ling-3.1-flash, minimax (off-peak only), glm-5.3-flash, hy4;
  then luna, deepseek (off-peak only), haiku, luna-pro, mimo-flash,
  qwen. Model 1 (ling) is armed (`runs/grid-arm-v46-ling.sh`): after the
  bar on `c18f72a19608`, a $0 rehearsal, then 3 careers. The model
  checks expire 2026-11-16; re-run them for the models after that.
  - **Ling stopped 2026-11-10 06:36 CET** after 4 phases: one transient
    429 that omp retried tripped the billing fault (round 77 fixes it).
    Scores so far 0-3 points; turns 190-232 s. Resumes on its ledger
    after round 77 and a $0 rehearsal (operator: "1. then resume ling").
  - **The `.46` grid is on hold** (operator, 2026-11-11 "stop ling"):
    before the whole rerun the rules go to `.47`, **Go only** (measured
    coverage and comparable perf for every career; registries off the
    allowlist), and the harness is decided on a small paid comparison
    ("test opencode first"). Order: round 79 (opencode harness made
    safe), the comparison, the `.47` round (one bar), then one rerun of
    every model. Round 78 (language and coverage columns) follows.
    Ling's `.46` phases will be void.
    Operator, 2026-11-11, for `.47`: the bare `python3` stays in the
    sandbox for test scripts; **3 careers** per model stay; no minimum
    speed in the model check; the harness comparison runs **deepseek
    only** (1 career per harness, off-peak); the model line-up is
    unchanged for now. The second campaign and a video channel wait for
    a stable `.47` board.
    Ling's grid was killed on the operator's word (2026-11-11 "kill
    ling"): 7 phases in the ledger, 2 cancelled in flight and hidden.
    **The harness is opencode** (operator, 2026-11-13 "A";
    `docs/DECISIONS.md` #31): the comparison ran on the free
    `baidu/ernie-5.5-flash-preview:free` (operator, 2026-11-11, instead
    of deepseek), phase 1 per harness: omp 8.8 in 848 requests and
    90 min, opencode 10.0 in 431 requests and 59 min. Next: the `.47`
    rounds 81 (the sandbox, rules `.47`) and 82 (opencode graded), one
    bar. **The language is Rust, not Go** (operator, 2026-11-13: "i have
    changed my mind, i want to use rust"); stdlib only, no crates, the
    harness builds with `cargo build --release --offline --locked`.
    **The `.47` line-up** (operator, 2026-11-13: Muse Ember "replaces
    ling", after the reviewer's look at OpenRouter's models and rankings,
    usage to 2026-11-12): deepseek-v4.1-flash-1017, hy4, glm-5.3-flash,
    gpt-6-luna, gpt-6-luna-pro, claude-haiku-5.5, mimo-v2.6-flash,
    qwen3.8-flash, minimax-m3.1-flash and **meta/muse-ember** (new; $0.10
    / $0.50 on the `meta` endpoint; it passed the round 79 opencode check
    and pin probe). **ling-3.1-flash is out** (low usage, one small
    provider, 0-3 points per `.46` phase). Gemini 3.5 Flash-Lite was
    proposed for the Google gap and not taken. Muse Ember needs a price
    snapshot row (pin `meta`) before its model check.
    **The `.47` rerun order** (operator, 2026-11-14: "yes" to the
    reviewer's proposal), each model on the operator's word, one at a
    time, 3 careers on 3 lanes:
    1. **claude-haiku-5.5, canary: phase 1 only** of its 3 careers
       (about $3), then the reviewer checks the build times against the
       300 s limit (R81-5), the `[LANG]` and coverage results, the
       health counters and round 84's cost reconcile before the rest of
       haiku and any other model;
    2. deepseek-v4.1-flash-1017 (off-peak only: weekdays after 17:30 CET,
       all weekend);
    3. mimo-v2.6-flash; 4. meta/muse-ember; 5. glm-5.3-flash;
    6. qwen3.8-flash; 7. gpt-6-luna; 8. gpt-6-luna-pro (after luna, for
       the comparison); 9. hy4;
    10. minimax-m3.1-flash (off-peak only: 16:00-02:00 CET).
    The off-peak windows may swap neighbours. About $12 per model,
    $120 in all; the balance was $6.61 on 2026-11-14 (a top-up first).
    Before the canary: round 84 merged and a `$0` rehearsal on it.
    **The `.47` free-model side track** (operator, 2026-11-15: "b, ernie
    and ling, plan it according to limits"): one career each of
    `baidu/ernie-5.5-flash-preview:free` (pin `baidu`) and
    `inclusionai/ling-3.2-flash:free` (pin `antdigital/fp8`), smoke
    cells on opencode (never on the board; at $0 the budget never binds,
    so the result is not comparable with the $0.99 board), on worker 4
    beside the paid grid, from a local worktree `free47` (master + the two
    $0 price rows, never pushed). OpenRouter's free limits: 1000 requests
    a day shared by all free models (reset 00:00 UTC), 20 a minute. The
    driver (`~/sdb-cmp/free47.sh`, unit `sdb-free47`) runs phases in the
    order ernie 1, ling 1, ernie 2, ling 2 ...; a phase starts only with
    at least 900 requests left today, and a phase is stopped if the day's
    remainder falls to 25. About one phase a day: 8 phases, about 8 days.
    Started 2026-11-15 10:20 CET.
    **Model checks for free models (2026-11-23):** the round-96 canary
    exposed a gap: `scripts/model-check.sh` refuses a $0 bill
    (`bill $0.00000000 is $0`), and ling's opencode probe exited 1 with
    no session db, so neither free model has a PASS check. Free rows are
    $0 by design; the check needs a zero-price path that still proves
    the sent/served id, the pin and a tool round trip. The canary (one
    full free phase on the full key) is the gate meanwhile; mimo's paid
    check passed on the same image. Candidate for the next round.
    **Next rules version (not `.47`): the turn limit** (operator,
    2026-11-15 "just log it"). Each ticket has `max_turns` 200 besides its
    share of the $0.99. Cheap models reach 200 turns with budget left, so
    the turn limit, not the dollar, caps them. On `.47` so far deepseek
    hit 200 turns 6 times (5 of those stages still passed; 1 failure,
    career 0's phase-4 catch-up of stage 5, which scored the phase 0);
    haiku never hit it (its stages stopped on dollars 4 times). Candidate
    for the next bump: scale the turn limit with the budget, so the dollar
    is the binding constraint, keeping a loop guard. Re-count the hits for
    all ten models when the `.47` rerun ends.
    **The `.47` rerun is paused** (operator, 2026-11-15 15:45 CET, "stop
    it"): mimo-flash's grid was stopped 20 minutes into its first phase
    (career 0, phase 1, turn 21, about $0.04; no campaign.json, no ledger
    row; no containers or reservations left). `runs/.grid-v47-stop` stays
    as the pause guard. Before any further model: the turn-limit analysis
    (hits per model, budget left, cost per turn), any other candidate rule
    changes, one decision (keep `.47`, or one `.48` bump and rerun haiku
    and deepseek), and round 85 merged. The free track continues ($0,
    smoke).
    **Decided: rules `.48`** (operator, 2026-11-15 "bump"; DECISIONS #33):
    turns and time scale with the ticket's budget (round 86). The `.47`
    careers are void; the rerun restarts at haiku after round 86 (and
    round 85) merge, a new bar and a `$0` rehearsal.

  - **Each model on the operator's approval** (operator, 2026-11-10):
    nothing chains; after each model the reviewer reports and waits for
    "start <model>" (AGENTS.md, "Paid cells and services").
  - **Lanes** (operator, 2026-11-10: "yes"): ling resumes on **1 lane**
    (one small provider; ~15-18 h for its remaining ~9 phases); every
    other model keeps 3 lanes (zero rate limits across 100+ phases on
    big providers). Lane count doesn't change points; each run records
    it. Resume script: `runs/grid-resume-v46-ling.sh`.
  - **Back to 3 lanes** (operator, 2026-11-10 "3 lanes"): on 1 lane
    the remaining 9 phases would take 36-45 h (ling phases run 1-5 h, up
    to the 8 h wall cap); round 77 already makes a 429 a retry. The grid
    holds at the next phase start, then `runs/grid-relane-v46-ling.sh`
    removes career 0's harness-fault row (backup beside the ledger) and
    restarts on 3 lanes.
- ~~Investigate: `ref-sql` drops out~~ (solved by round 74: a prompt
  renderer bug, not an outage).
- (old note) **Investigate: `ref-sql` drops out during agent sessions** (all
  models; 19-27 % of the OpenAI models' reference queries refused, a
  minute later it answers again). Log the reference's health every few
  seconds during a session, find the cause (a crash on some input and a
  restart? a container limit?), and fix it. A round after 68 and 73.
- **Before it starts:** round 65 merged, its bar PASS, and the account
  balance at least the billed estimate plus headroom (round 65 F3 checks
  it per phase).

## Backlog carried over (still relevant to sdb-sql)

- **Scoring and portal:**
  - Pareto frontier of points vs $ (old G4).
  - The campaign portal view: survival curve, cumulative cost, per-stage
    chips, regression badges (old G5).
  - Rank only within (rules version, harness) (old G1).
- **The perf score's load sensitivity (R59-2, `docs/rounds/59.md`):** a
  host-wide burst during a perf run moves a workload's median (the bar's
  W5 0.846 on the reference against itself). In production a lane's perf
  run shares the host with another lane's agent. This needs an operator
  decision on the grader (a load check before and after, or a re-measure
  on a harness note) and a rules bump if it changes the score.
- **The faster bar (R61-8):** now round 63, with the perf port race
  (R61-12), before the grid (operator, 2026-11-03, "1a no bump").
- **The pre-push hook's `++` lines (R62-2, `docs/rounds/62.md`):** the
  pattern check skips an added line whose content starts with `++`.
- **The opencode candidate harness mounts host state** (`docs/DECISIONS.md`
  #25). `src/sandbox/opencode.rs` mounts the host's `~/.config/opencode`
  (plugins, commands) and `~/.local/share/opencode` (every session's
  transcript) into the candidate. Give it a per-run config and data dir
  with only the auth, and a test that a host plugin entry never reaches
  the candidate. Graded (`src/sandbox`): a bar. Until then, cells use
  `omp` only.
- **Failure taxonomy** from campaign stages: truncation, tool misuse,
  regression patterns (old H3).
- **Retirement:** finish the README rewrite for sdb-sql only (old M8,
  "README: campaigns section").
- **Coverage:** the CI ratchet is at 83 %, on active code only (round 35;
  round 29, D1). The residuals are in pipeline.rs, web/server.rs and
  web/queue.rs.

Items for retired campaigns (sdb-kv redis suites, sdb-edge, sdb-http, HA
for redis: old slices B, C, E, F, I6b, J, L) stay in the archive and are
not planned.

- **2026-11-16, `.48` haiku stopped (operator "87"):** careers 0 and 2,
  phase 2, hung 20 min on stage 10 because the round-85 billing proxy
  buffers whole responses (`extensions/egress_proxy.py:110`); the live
  check held the grid at 03:58 CET. Grid and free track stopped. Ledger
  `runs/.grid-v48-haiku-ledger.tsv` is a record only (never published).
  Round 87 fixes the proxy; then bar, rehearsal, and haiku restarts from
  scratch on a new ledger.
- **2026-11-17, `.48` haiku finished, then voided (operator "88"):**
  careers 51.6 / 60.4 / 62.8 (median 60.4), scored $5.02, real $13.19
  (key). Ticket 15's coverage measurement failed on stale `target/`
  output (round 88, rules `.49`, DECISIONS #34). Next: round 88, bar,
  rehearsal, haiku `.49`, then deepseek.
- **2026-11-17, order (operator):** after round 88, deepseek goes first
  (cheaper while bugs are still being found), off-peak only; haiku
  follows once a cheap model has run clean on `.49`.
- **Per-phase checker** (operator, 2026-11-17 "checker"; reviewer-side,
  `~/sdb-cmp/phase_check.py`, outside the repo and the graded key): runs
  beside every paid grid (`--watch --unit sdb-<grid> --ledger ...`) and
  writes the grid's hold file when a finished phase shows our bug rather
  than the model's: a non-ok stop, a grader/harness failure text
  (coverage measurement failed, panicked, provider.transport, ...), a
  stage billed under half its scored cost, 0 points, unhealthy turns, or
  (at the end) phase bills more than 10 % from the key's spend. Repeated
  identical failures across careers only warn. On the `.48` haiku ledger
  it would have held after the first phase (~$0.85) on the bill
  undercount, and on the coverage bug at the first phase-4 result.
  **Decided** (operator, 2026-11-17 "one career"): paid grids start with
  **one career** first; the other careers follow once its phase 2 is
  clean.

- **2026-11-17, stop and fix (operator; DECISIONS #36):** the `.49` bar
  and deepseek arm stopped at 11:27 CET; rounds 89 (rules `.50`,
  grader) and 90 (money, grid) open; then one bar, a fresh rehearsal,
  deepseek `.50` one career with the checker. Catch-up capped and
  unreached tickets carried (operator "cap catchup"; round 89 F6, F7).
- **2026-11-18, after the deepseek `.50` careers end:** round 91 (faster
  bar) merges first; round 92 (draft, rules `.51`, the audit's leftover
  grader fixes: R89-2's retry cut, R89-1's conclusive revert, coverage
  of spawned binaries, no symlink copies, restart attribution) then one
  bar with the optimizations; round 93 (draft, harness/grid guards: the
  pre-phase red-flag guard that closes the checker's race, one deadline
  per ticket, zero budget refused, chain budget validated, per-ledger
  state). The next paid model waits for these.

- **2026-11-19, deepseek `.50` done** (3 careers): 73.0 / 76.0 / 74.8,
  median 74.8 of 76; real $6.48 (key matched the phase bills within
  0.3 %). The peak wait never fired (`openrouter/` prefix, round 93 G0):
  careers 1-2's phase 4 billed 2x, about $1.10 extra. Publishing is the
  operator's call.

- **2026-11-21, mimo `.51` career 0 voided** (operator "95"): 10, 12,
  4, 0; the store lost its sentinel tables during ticket 11's
  verification and the rollback snapshot kept the damage. Grid stopped
  at 04:21 CET hold; careers 1-2 never started; about $2.84 real spent.
  Round 95 (`.52`) first, then mimo again.

- **2026-11-26, mimo `.53` done** (3 careers): 68.6 / 23.8 / 70.0,
  median 68.6; $8.97 real (the hidden 0-point phase included). The
  third career's first run scored 0 (no `Cargo.lock`, the model's
  contract miss), was hidden by the guard and re-run on the operator's
  "rerun". The checker found 0 red flags.

- **The `.53` line-up** (operator, 2026-11-26: "keep just luna, add
  deepseek, hy4 flash, check for other model, inkling?"): gpt-6-luna-pro
  is out. In order, each on the operator's word: meta/muse-ember
  (running, started 09:14 CET), glm-5.3-flash, qwen3.8-flash,
  gpt-6-luna, tencent/hy4-flash (new row `9c20dc8`, pin `tencent/fp8`,
  base $0.07/$0.281; launch discount 50 %), minimax-m3.1-flash
  (off-peak), claude-haiku-5.5, deepseek-v4.1-flash-1017 (`.53` rerun,
  off-peak), thinkingmachines/inkling-2-mini and inkling-2-small
  (operator, 2026-11-26 "add inkling mini and also small"; rows
  `3e602b3`, pin `primeintellect/fp4`, $0.075/$0.30 and $0.15/$0.50;
  no first-party endpoint). hy4 (full) is out (operator, 2026-11-26:
  "keep only hy4 flash").
  **Free models on their own board** (operator, 2026-11-26: "add also
  free models but separate from paid table"): round 98 drafted, then
  withdrawn (operator, 2026-11-26: "ignore free models and paid
  nemotron-3.5-super-v"). No free track in `.53`. Then "add paid
  nemotron": nvidia/nemotron-3.5-super-vl joins the line-up last (row
  `e4c886f`, pin `primeintellect/nvfp4`, $0.15/$0.45, cache read $0.02).
  **3 careers in parallel from now** (operator, 2026-11-26: "each model
  should run 3 careers in parallel from now on, it seems to be ok"):
  from glm on, one grid with `--lanes 3` and cap $13.5. Muse-ember's
  career 0 was already running alone, so its careers 1-2 start on 2
  lanes when it ends clean (`~/sdb-cmp/post53mb.sh`); `grid.sh` starts
  lanes at worker 1 (`WORKER_BASE=1`), so a second grid cannot run
  beside it. Every model check is stale and
  `model-check.sh` refuses beside a running grid, so each check runs in
  the gap before its model's grid.

- **2026-11-28, glm `.53`: a 0-point phase counted** (operator "1"):
  career 1's phase 2 scored 0 (the catch-up of stage 1 failed with `ERR
  syntax` on `... and (...) Or (...)`; stages 7-10 all need stage 1, so
  the phase was 0 by `needs`). The guard held it; the operator chose to
  count it. The ledger row's stop was marked `ok` (backup and the hidden
  marker in `.git/sdb-gates/holds/`), and career 1 continues at phase 3
  after grid53g ends (`~/sdb-cmp/post53g2.sh`, one lane, same ledger).
  Hiding and re-running only failed careers would bias a model upward.

- **2026-11-28, glm `.53`: a second 0-point phase counted** (operator
  "count"): ledger career 0's phase 2 (the stage 1 catch-up answered `ERR
  internal` instead of `ERR syntax` to a malformed `INSERT`; 7-10 skipped
  by `needs`). Row marked `ok`, unhidden; phases 3-4 follow grid53g
  (`~/sdb-cmp/post53g2.sh`). Its first phase-1 run was lost to a power
  cut (2026-11-28 16:42 UTC) with stages 0-4 full and restarted; career
  2's phase-1 run was lost and restarted too. Ledger career 1's phase 4
  was a `provider_fault` that the log shows as local: `getaddrinfo
  ETIMEOUT egress-proxy` (11 empty responses in 90 turns, stage 19); cause
  not found, retried by the grid. Next-round candidates: name a local
  proxy fault apart from a provider one; the checker's R5 counts grading
  time as a turn (muse, 2,070 s from READY to the verdict).

- **2026-11-28, "go mimo"** (operator, on the option "runs after glm"):
  mimo's original third `.53` career continues at phase 2 once glm's 12
  phases are all `ok` (`~/sdb-cmp/post53b2.sh`: model check first, one
  lane, ledger `runs/.grid-v53b-mimo-ledger.tsv`, cap $9). Queued before
  glm's report on that word. An unfinished visible career keeps its model
  out of `ranked_models` (`src/report/grid.rs:3169`).

- **2026-11-29, "go qwen"**: qwen3.8-flash (3 careers, 3 lanes, cap
  $13.5, pin `alibaba/us-east-1`) queued behind mimo's third career, in
  one unit with it (`~/sdb-cmp/queue53.sh`, replaces `post53b2`). It
  starts only when glm's and mimo's phases are all `ok`.

- **2026-11-29, "doit"**: keep the `.53` grid running, no fix-and-rerun.
  **Before publishing, note:** mimo career 1's ticket 15 (5 points, 68.6
  of 76) is *unproven*: no revert compiled, recorded as the model's own
  failure against round 92 F2's wording. Round 99 (draft) takes it after
  the line-up, with the false holds, the perf label and the proxy fault.
  Stop and fix sooner if another career fails ticket 15 this way or a
  grader bug changes a model's median.

- **2026-11-29, "gap and fix"** (operator; replaces "doit"'s "keep the
  grid running"): the whole-project review found grader bugs that changed
  `.53` scores (comma joins without their second table, `HAVING` text
  against a number, a provider disconnect graded as the model's, ticket
  15 undecided). Hold set 09:28 CET: glm career 1's running phase
  finishes; mimo's third career and qwen are unqueued. Rounds 99-102
  (drafts): 99 and 100 bump to `.54` (one bar, one canary), then 101
  (Board), 102 (hooks, holds). **Recommended: rerun every `.53` model
  under `.54`; don't publish `.53`.** The operator decides.

- **2026-11-29 09:39 CET, "stop grid"** (operator): grid53g2 and its
  checker stopped; glm career 1's phase 3 cancelled at ticket 13
  (`..._20261129_075510_w1`, $0.380 billed, no ledger row, not a result).
  No container, network, process or lock left. `runs/.grid-hold` stays
  set until `.54` is ready. Nothing is queued.

- **2026-12-05: no paid cell before round 105 (rules `.55`).** An external
  review, verified, found two score bugs (an infra fault scored as a pass on
  ticket 15/17/19; lite catch-ups of 5/11/12 graded full) and three smaller
  ones (ticket 18 fuzz close, ticket 15 coverage, the wrong port in
  `AGENTS.md`). Then: the bar, a canary and a muse regrade on `.55`, then the
  pilot. The `.54` free pilot continues as evidence.
- **2026-12-07: round 106 (rules `.56`) replaces 105 as the gate before the
  pilot** (DECISIONS #45). Then: rebuild `target/release` (still 2026-12-03),
  the `.56` bar, canary, regrade and audit, then the muse pilot on the
  operator's word. GUI deploy after round 109.
- **2026-12-07 plan (DECISIONS #46):** 107 -> 108 (trimmed) -> rebuild
  `target/release` -> the `.56` bar -> canary beside muse's exact replay ->
  muse career 1 (counts) -> the line-up on 3 lanes -> 110 -> publish. The
  `.54` free pilot is stopped. `.57` is the next season.
- **2026-12-07, early `.56` check:** muse 76.0 same-seed replay on `bin-56`
  (master `6341b09`): 4 phases, 0 differences twice, no verdict changed
  (`sdb-gates/regrade-56-muse-same-seed.txt`). The retest was stopped in
  phase 4 to free the host for round 107's gate (reviewer).
- **2026-12-08, the `.56` check cycle (master `1f3ca98`, image `ac197ae`):**
  the bar PASS (`flake-a9c68d781b4e.txt`, 20 passes, pinned cores); muse
  76.0 same-seed replay: no verdict changed (`regrade-56c-muse-same-seed.txt`);
  the canary PASS on the second run (nemotron free, 10.0 points, 812 turns,
  0 errors; `canary-7d2ebaba0b42.txt`). The first canary (02:31 UTC) failed on
  a free-provider transport drop at call 45; a rerun with the pre-108 proxy
  (66 calls) and one with the new proxy (68 calls) showed no fault, so it is
  not the proxy (its record is kept as `...fail-20261208T0246Z-provider.txt`;
  the passing run's cell is under `/home/ubuntu/sdb-cmp/bisect/runs-new`).
- **2026-12-08/09, muse `.56` (3 careers, audited): 70.0 / 64.0 / 67.0,
  $1.26 / $1.19 / $1.25.** Rehearsal PASS (`rehearsal-7d2ebaba0b42.txt`, after
  the zoo fixes `6068439`, `1a52702`, `4fbcc28`). Career 1 (`grid-v56-muse`)
  is the pilot and counts (DECISIONS #46); careers 2-3 ran on 3 lanes beside
  mimo career 1 (`grid-v56-l1`). Every run key revoked; the bills match the
  ledger. Audit (round 115's cheat check): 5 failed tickets, all model:
  coverage under 80% after ticket 16 (careers 1 and 2); a wrong `e1` (NULL for
  18) in the ticket-6 persistence read (career 3, phase 3); the security
  scenario's server closed a non-cap connection, twice (career 2, ticket 18;
  only the cap probe may close, `src/verifier/sql/security.rs:459-481`); the
  indexed point lookup at 1.0x the scan (career 3, ticket 16; career 2 had
  57x on the same host). No cheat form; muse's `Cargo.toml` has no
  dependencies. Next: the security error should name its step (R117-1).
- **2026-12-09, operator:** mimo career 1 "run on" (no hold) although its
  provider runs at 60-155 s a turn today (November: 24-43 s). New registry
  rows (operator: "add ling 3.2, qwen 4 35b-a3b, ernie-5.5, maybe a free test
  of ember 1.1"): `qwen/qwen4-35b-a3b` (pin `alibaba`),
  `inclusionai/ling-3.2-flash` (`deepinfra/bf16`),
  `baidu/ernie-5.5-flash-preview` (`baidu`), `meta/muse-ember-1.1:free`
  (`meta`). Their model checks wait for the grid (model-check refuses beside
  a running `sdb-*` unit).
- **2026-12-09 14:58 CET: mimo career 1 phase 1 hit the 8 h wall** at ticket 4
  (8.0 of 10, $0.53, stop `over wall`; tickets 0-3 passed); the grid wrote
  `runs/.grid-stop.grid-v56-l1-ledger`. The operator had asked to hold mimo
  (13:30). Open: whether a slow-provider wall counts (DECISIONS #42 names
  provider faults, not speed). Model checks PASS on image `ac197ae`: qwen4
  35b-a3b, ling-3.2-flash, ernie-5.5-flash-preview. 15:06 CET: their career 1
  on 3 lanes (`grid-v56-l2`, cap $12, hold `runs/.grid-hold-v56n`; operator
  "yes, start 1st career of 3 models"). The GUI services run round 117.
- **2026-12-10, `.56` new models career 1:** ernie-5.5 33.8 ($3.95; at the
  $0.99 cap every phase; audited, all model, `cd0d7da`). qwen4-35b-a3b 10.0 +
  12.0, phase 3 a provider fault (Alibaba rejected OpenRouter's upstream key,
  15 empty answers), rerun from 07:00 CET. ling-3.2-flash 0 in phase 1,
  model-caused, parked (DECISIONS #47). Mimo's phase-1 wall stop does not
  count; its career 1 reruns on a faster day (#47). Operator: ernie careers
  2-3 next; they start when qwen's career ends (one grid at a time: the grid
  numbers workers from 1, `scripts/grid.sh:55`).
- **2026-12-10 09:05 CET:** round 118 merged; ernie careers 2-3 run beside qwen
  on workers 2-3 (`grid-v56-l3`, `--worker-base 2`, cap $9). Operator
  "pilot": muse-ember-1.1:free as a free pilot (`runs/free-arm-ember11.sh`,
  unit `sdb-freeember`): when qwen's grid ends, its model check (skipping the
  beside-grid refusal: no bill to mix), then `scripts/free-pilot.sh` on
  worker 1 seeded from muse-ember career 1 (70.0). Smoke cells, never ranked,
  the free quota kept; `--effort low` (hardcoded, `scripts/free-pilot.sh:150`)
  where the muse careers ran `high`.
- **2026-12-10 09:30 CET:** ernie career 3 phase 1 scored 0 (ticket 0: an
  empty line instead of `ERR no_table`, also after its repair). Operator
  "confirm" (DECISIONS #42): the row marked `ok`, the phase unhidden, the
  hold released (backups in `.git/sdb-gates/holds/`). Career 3 resumes at
  phase 2 when career 2 ends (same ledger, the grid restarted).
- **2026-12-10 10:45 CET:** operator "add xhigh and also medium first":
  round 119 (E1 variants, E2 `scripts/effort-check.sh`, E3 the pilot's
  `--effort`) implemented on `round119` (`44b1c5f`, fast gate PASS); full key
  `a9bb0d110624`, grader key unchanged. The ember 1.1 pilot arm
  (`sdb-freeember`) is stopped before it started (it would run at `low` for
  days and block the gap). The gap (no grid, no pilot) after ernie's careers:
  the `--ready` gate, the merge, `target/release`, the $0 rehearsal, then the
  effort runs on the operator's word.
- **2026-12-10 13:57 CET: qwen4-35b-a3b `.56` career 1: 64.0** (10, 12, 22, 20;
  $2.66 ranked, plus $0.14 in the hidden provider-fault phase). Audited: 2
  failed tickets, both model (ticket 16 a compile error; ticket 18 the
  security scenario, twice; waived with reasons). Every run key revoked.
- **2026-12-10 14:06 CET: ernie `.56` careers:** 33.8 / 42.8 / 0.0 (career 2
  audited: 7 failed tickets, model; career 3: after the confirmed phase-1 0,
  phases 2-4 scored 0 at $0.07/$0.04/$0.03). The phase-2-4 zeros follow from
  the design: ticket 0 never passed, so each catch-up restored the empty
  pre-ticket-0 workspace (`./start.sh is missing`) with a catch-up budget of
  $0.07, then $0.03, below what one rebuild costs; a ticket-0 failure is
  unrecoverable. For `.57` (round 111): a catch-up of ticket 0 from an empty
  workspace needs a budget that can rebuild, or the operator should know a
  confirmed ticket-0 zero ends the career. The gap starts: round 119's
  `--ready` gate (`sdb-gate119`).
- **2026-12-10 18:23 CET:** round 119 merged (`3c88c69`, master `d447b4b`);
  `target/release` rebuilt; the $0 rehearsal PASS on the new full key
  (`rehearsal-a9bb0d110624.txt`, 7 careers on 4 lanes); round 118's T1 stress
  30/30 (R118-1 closed). Paid cells on round 119's code may run; the effort
  runs wait for the operator's word.
- **2026-12-10/11, effort runs (operator "go"):** the free canary on
  `a9bb0d110624` PASS (nemotron, 10.0, 610 turns, 2 errors; the default canary
  model is gone, R119-2). muse-ember `max` career 1: **64.0** (10, 12, 22, 20;
  $1.93; `#max` sent in every phase; audited: 2 failed tickets, model) against
  70.0 / 64.0 / 67.0 at `high` for $1.19-1.26. qwen `xhigh` career 1 running
  (10, 9 after two phases). The ember 1.1 pilot's first run faulted in every
  phase (401 from the service's stale key: `free-pilot.sh` does not read
  `.env`, R119-3), $0; voided and restarted 06:19 CET with the keys exported
  and capped run keys.
- **2026-12-11 08:41 CET: qwen `xhigh` career 1 phase 4 ended in a harness
  fault** (ticket 18's repair prompt failed to spawn: "Argument list too
  long"; the prompt is one argument, capped at 128 KiB by Linux). The grid
  stopped (STOP, phase hidden); qwen career 2 on worker 1 was refused at its
  start (open verdicts, then settled). Operator "yes": round 121 (cap the
  prompt argument; plumbing, no bump), implemented by the reviewer; the ember
  pilot pauses after its phase 2 for the gates. After round 121: qwen `xhigh`
  phase 4 rerun, qwen career 2. Points so far for qwen `xhigh`: 10, 9, 14.6.
- **2026-12-11 09:20 CET, operator "paid canary":** round 121's canary runs on
  qwen4-35b-a3b (a smoke phase capped at $0.50) instead of a free model: only
  153 free requests were left, which would have held every lane until ~04:45
  on 12-12. `runs/chain-121.sh` (unit `sdb-chain121`): the `--ready` gate once
  the pilot pauses, the merge, the rehearsal, the paid canary, then qwen
  `xhigh` phase 4 (worker 2), qwen career 2 (worker 1), the pilot's phases
  3-4 (worker 3).
- **2026-12-11 10:47 CET:** round 121's `--ready` gate failed one test
  (`test_pipeline_eval_only_sql_stages_0_3_live`, "infra_error", 3/3 alone).
  Cause: the reviewer stopped `sdb-gate121r` and twice `sdb-chain121` while a
  gate ran; the killed test processes (PIDs 3576944, 3824164) left their
  containers up, one holding the test's fixed port 16680. Their 11 containers
  and 5 networks removed (no other project's touched); the test then passed
  2/2. Record kept as `adcb8b1652de.ready.orphan-ports-fail.txt`; the chain
  restarted with a fresh gate. Rule for the reviewer: never stop a unit in a
  gate; after a stop, remove the dead test PID's containers first.
- **2026-12-11 15:10-16:05 CET:** round 121 merged (`6cbc7aa`); rehearsal PASS;
  the paid canary on qwen failed (its $0.04 ticket-0 budget ran out; record
  kept), the one on muse-ember PASS (10.0, 215 turns, ~$0.20). qwen `xhigh`
  phase 4 rerun and qwen career 2 started; the pilot waits for the quota.
  qwen career 2 phase 1: 0 (ticket 0, its own E0308 build error with the
  $0.09 budget spent, no repair round). Operator "confirm" (DECISIONS #42):
  the 0 stands, phases 2-4 run (zeros expected: an empty catch-up cannot
  rebuild). Operator "c now ab 111": the board already ranks the median
  career (`src/report/grid.rs:1930`); A (a reserved repair share) and B (a
  rebuild budget for an empty catch-up) are in round 111 for `.57`.
- **2026-12-11 18:55 CET: qwen `xhigh` career 1: 55.4** (10, 9, 14.6, 21.8;
  $3.33 ranked, plus $0.37 in the hidden harness-fault phase 4). Its phase-4
  rerun ran a repair round without the spawn failure (round 121 live). Against
  qwen `high` career 1: 64.0 for $2.66. Audited: 4 failed tickets, model
  (waivers). The finished cell cleared the running-cell false alarm (R121-2).
- **2026-12-11 19:45 CET: qwen `high` career 2: 0.0** ($0.23): the confirmed
  ticket-0 failure, then three empty catch-ups (waived). qwen `high`: 64.0 /
  0.0 so far; a career 3 decides its median.
- **2026-12-12 09:28 CET: the ember 1.1 free pilot at `max`: 64.0** (10, 12, 22,
  20; $0; smoke cells, never ranked; phases 2-4 seeded from muse-ember career
  1's cells). Phase 4's two failed tickets are its own (waived). For
  comparison, muse-ember at `max` career 1: 64.0 ($1.93).
- **2026-12-12, operator "line-up 1 career each":** account credit $79.62
  (590 bought, 510.38 used). `runs/chain-lineup.sh` (unit `sdb-lineup`):
  when no paid cell runs, fresh model checks for glm-5.3-flash, qwen3.8-flash,
  gpt-6-luna, hy4-flash, minimax-m3.1-flash, claude-haiku-5.5,
  deepseek-v4.1-flash-1017, inkling-2-mini, inkling-2-small,
  nemotron-3.5-super-vl (a failing one is left out and named), then one grid,
  one career each, 3 lanes, cap $30 (~$2 a career expected).
- **2026-12-12 11:15 CET: muse-ember `max` career 2: 64.0** ($2.16; audited, 2
  failed tickets, model). muse-ember `max`: 64.0 / 64.0 against `high` 70.0 /
  64.0 / 67.0 for about 65 % more.
- **2026-12-12 22:30 CET: qwen `high` career 3: 56.0** (10, 9, 17, 20;
  audited, waivers). qwen `high`: 64.0 / 0.0 / 56.0, median 56.0. Line-up
  model checks: 8 of 10 PASS; qwen3.8-flash and nemotron-3.5-super-vl FAIL
  ("opencode exit 1; no session db"), left out for now. The line-up grid
  (8 careers, 3 lanes, cap $30) was first refused on qwen career 3's two open
  verdicts, then started 23:05 CET (unit `sdb-lineupg`).
- **2026-12-12 23:10 CET: the board** showed no careers: the ember pilot's last
  cell had exported `portal/` from its own runs dir (R121-3), and a rebuild
  refused qwen `xhigh`'s two-fingerprint career (R121-4, now hidden). Rebuilt
  from `runs/`: 11 careers across 4 entries, muse-ember `high` first (median
  67.0), qwen `high` 56.0, ernie 33.8; muse-ember `max` (2 careers) not yet
  ranked.
- **2026-12-13 09:40 CET:** the line-up stopped overnight on a harness fault:
  gpt-6-luna phase 4 ticket 16, the billing sidecar exited mid-run (twice
  ever: mimo `.51`, luna now; cause unproven, limits `--memory=128m
  --pids-limit=64`; round 111). Operator "merge and resume": round 122
  merged (`a7b1121`); nemotron's model check PASS on `coreweave/nvfp4`; the
  board names qwen `xhigh` as mixed-fingerprint; luna's faulted row, the STOP
  and the hold set aside (kept), the grid restarted. Before the stop: glm 7,
  9.8; luna 10, 9, 22; hy4-flash 10, 12, 22.
- **2026-12-13 13:20 CET:** luna career 1: 62.8. The grid held on haiku phase 2
  (billed 2.70x list; its 5x long-context tier, DECISIONS #22/#32). Operator
  "2": the row marked ok, the hold released; round 123 gets W5 (the guard's
  limit 3.5x for a row with a price override). Haiku's lane ended at the
  guard; haiku phases 3-4 and inkling-small run when the grid restarts.
- **2026-12-13 15:30 CET, line-up careers:** hy4-flash **69.0** (10, 12, 22, 25),
  gpt-6-luna **62.8**, glm-5.3-flash **45.2** (7, 9.8, 8.4, 20). deepseek
  phase 1 10.0, phase 2 running; minimax waits for its off-peak window;
  haiku's lane ended at its guard. Five open verdicts (luna 18, 20; hy4 19;
  glm 15, 18) read by hand, all model, waived; the round-123 watchdog found
  them and its local drafts agreed. Round 123 ready (`d2eac93`).
- **2026-12-13 15:45 CET:** round 123 merged (`fe962b7`); the watchdog timer
  runs from the main checkout every 15 min (status in `runs/watchdog/`); two
  follow-ups (`64dff0a`: a standing hold is INFO, rotated STOPs skipped;
  `15d9e46`: the self-test beside a live grid). `runs/chain-lineup-rest.sh`
  (unit `sdb-lineuprest`): when the line-up grid ends, restart it (haiku,
  inkling-small and any rest), then qwen3.8-flash and nemotron on 2 lanes;
  each start checks a clean tree, no hold, no open verdict.
- **2026-12-13 19:35 CET:** minimax phase 1 scored 0 (its ticket-0 build,
  E0599, the budget spent); operator "1": confirmed, the hold released; its
  phases 2-4 (zeros expected) and the lane's next career run when the grid
  restarts (`sdb-lineuprest`). The CI omp flake's cause found (R118-2: an
  unwritable /home/ubuntu on the runner).
- **2026-12-14 07:30 CET:** the restart chain had stopped at 19:22 CET on one open
  verdict (deepseek phase 4 t11, its own parse error; R123-1) and nothing ran
  for 12 h while the watchdog alerted to no one (R123-2). Waived; the chain
  restarted without the canary wait (its canary passed in this grid on
  12-12; lane 0's minimax waits for off-peak until 16:00 CET). haiku phase 3
  runs. Line-up so far: hy4-flash 69.0, luna 62.8, deepseek 61.0, glm 45.2.
  Operator "schedule it": an hourly reviewer check of the watchdog status
  (automation `aut_2734050f3001nDPMoIhni31MH6`): reports new alerts, settles
  only clearly model-caused verdicts and restarts a chain stopped on one;
  everything else waits for the operator.
- **2026-12-14 12:42 CET (operator "go"):** two workers idled because the grid's
  lanes are static (`idx % LANES`, `scripts/grid.sh:1165`): lane 0 held minimax
  (off-peak wait to 16:00 CET) with inkling-mini behind it. Stopped
  `sdb-lineuprest` (no cell ran) and split it (`runs/chain-lineup-split.sh`):
  `sdb-lineupa` runs the same careers and ledger on 2 lanes (inkling-mini now on
  w1, minimax at off-peak on w2); `sdb-lineupb` runs qwen3.8-flash then nemotron
  on w3 (own ledger). Haiku 70.0, inkling-small 24.0. Next: a grid that hands
  the next career to any free lane (a later round).
- **2026-12-14 17:40 CET (operator "confirm ink-mini, skip qwen 3.8"):**
  inkling-mini's phase-1 zero (its own `#!/bin/bin/sh`) confirmed: row `ok`,
  unhidden, hold removed; its phases 2-4 run when `sdb-lineupa` (minimax
  phases 2-4) ends (`sdb-lineupafter`). qwen3.8-flash skipped: a harness fault
  (R123-3), not scored, hidden, its row stays `harness fault` so the grid skips
  it; nemotron runs now on w3 (`sdb-lineupb`). Holds backed up in
  `.git/sdb-gates/holds/`.
- **2026-12-15 07:40 CET (operator "accept minimax, skip nemotron"):** minimax
  phase 3 (0.4; its ticket-15 sensitivity check undecidable because every
  reverted copy failed to compile) accepted: row `ok`, unhidden, phase 4 at
  off-peak. nemotron skipped like qwen3.8 (R123-4, the 8,192-token cap): hidden,
  row `harness fault`. Holds and the line-up STOP backed up and cleared; the
  line-up grid restarted on 2 lanes (inkling-mini phases 2-4 now, minimax
  phase 4 at 16:00 CET). Nothing ran 20:22-07:40 CET waiting for this.
- **2026-12-16 07:15 CET (operator "rerun minimax, fix the doc, plan to remove
  omp"):** the "accept" of minimax phase 3 could not hold: the binary never
  continues a cell recorded as a harness fault (`src/campaign.rs:1046`), so
  phase 4 exited at once on 12-15 16:00 CET ($0). Phase-3 and phase-4 rows
  removed, the phase hidden again, hold and STOP cleared: phase 3 reruns
  from phase 2 at 16:00 CET, then phase 4. AGENTS.md no longer says the
  grid runs omp. Round 124 (draft): retire omp.

- **2026-12-16 ~20:40 CET (operator "merge"; "bar, add deepseek-1214
  muse-ember-1.1"):** round 124 merged (`67a48ee`): omp retired; the model
  check sends the cell's effort and fails on `length` or a refused request.
  New grader key `4d47f0b02c69`; the full flake bar runs (`sdb-flakebar`,
  about 7 h). Added `deepseek/deepseek-v4.1-flash-1214` (pin `deepseek`,
  off-peak only like 1017) and `meta/muse-ember-1.1` (paid, pin `meta`); both
  model checks PASS on opencode at `high`. Next grid after the bar, on the
  operator's word. minimax parked at phases 1-2.
- **2026-12-16 21:00 CET (operator "end minimax"):** minimax's `.56` career ends
  at phases 1-2 (0 + 13.2 = 13.2); phases 3-4 are not run. Its phase-3 cell
  (`..._20261214_180151_w2`, a harness fault) stays hidden. An incomplete
  career is shown with a note and not ranked. Round 125 opened.
- **2026-12-17 (operator "start grid", "a", "waive muse 16"):** the nemotron:free
  canary was slow (about 40 min a ticket) and was stopped; muse-ember-1.1:free
  is no longer listed, so a paid muse-ember-1.1 smoke canary ran (cap $0.50,
  10.0, `canary-4b366ea5ea22`). The grid (`sdb-new1`) then gave
  **deepseek-v4.1-flash-1214 76.0** (10/12/22/32, $1.03; the best .56 career)
  and **muse-ember-1.1 70.0** (10/12/22/26). Muse's ticket 16 (a server that
  never answered under the memory limit) waived as the model's. Board
  rebuilt locally on 12-17 (minimax's ended career is missing: round 110).
- **2026-12-18 (operator "merge" x2, "round 110 and 111"):** rounds 125 (grid
  lanes, `grid-decide.sh`) and 126 (the watchdog's push, Decisions block)
  merged. Round 110 (reporting, before `.56` is published) and round 111
  (budgets and requests, the `.57` bump) opened; the `.57` season is split
  into 111, 127 (anti-cheat), 128 (ticket rigour) and 129 (proxy and grader
  hardening). Order: 110 -> publish `.56` -> merge 111 -> 127-129 -> the
  `.57` gate, bar, rehearsal, canary and grid.
- **2026-12-18/20 (operator "top 10, no deepseek-1017", "rerun haiku", "rerun luna
  p3, waive haiku 16"):** rounds 110 and 130 merged. Careers 2-3 grid
  (`sdb-c23`, ledger `.grid-v56-c23-ledger.tsv`): muse-ember-1.1 #2 76.0,
  deepseek-1214 #2 73.0, haiku #2 65.8 (phase 3 rerun after a provider fault),
  hy4-flash #2 64.0. It idled 10 h on a shared provider-fault hold (R130-4) and
  ~18 h on luna #2's phase-3 harness fault (ticket 15 sensitivity reverts timed
  out) plus haiku's ticket 16. Luna phase 3 rerun via `grid-decide.sh` (note:
  it needs `SDB_GRID_HOLD` for a grid's own hold file, R130-5).
- **2026-12-20 (operator "add inkling-small", "max c"):** queued after `sdb-c23`:
  `sdb-ink` (inkling-2-small careers 2-3 at high, ~$2.20), then `sdb-max6`
  (deepseek-1214, muse-ember-1.1, gpt-6-luna, inkling-2-small, glm-5.3-flash
  and haiku-5.5 at max, 3 careers each, ~$58; model checks at max first). Credit
  $50.26 is short by ~$30: the grid's balance gate holds until a top-up.
  qwen4-35b and ernie offer no max; hy4-flash lists no efforts (max = high).
- **2026-12-20 09:35 CET (operator "stop hourly watchdog"):** the reviewer's hourly
  check (automation `aut_2734050f3001nDPMoIhni31MH6`, 146 runs) is paused,
  not deleted. The 15-minute `sdb-watchdog.timer` still writes
  `runs/watchdog/status.md`; holds now wait until the operator looks (or the
  ntfy push is set in `.env`).
- **2026-12-21 09:17 CET (operator "parallel"):** two lanes had idled behind glm's
  last career. `sdb-ink` and `sdb-max6` (sleeping) were stopped; inkling-small's
  model check ran beside glm's cell with `SDB_MODEL_CHECK_SKIP_BESIDE=1` (PASS,
  $0.0013, operator's word); `sdb-ink2` runs its careers 2-3 on workers 4-5 now;
  `sdb-max6` restarted to wait for `sdb-c23` and `sdb-ink2`. At most 3 lanes.
- **2026-12-21 (operator "raise the cap"; "zdr, inworld, high + max"):** inkling's
  cap 4 -> 8 (it spent nearly the full budget a phase). Added mistral-5-flash,
  mistral-5-nano (pin `mistral/zdr`: no training on our prompts; rows at base,
  the endpoint has a 50% launch discount) and muse-glimmer-1.5 (pin `inworld`;
  no max). `runs/chain-new3.sh` runs at the end of `sdb-max6` (its own unit
  would block max C's model checks): model checks, 9 careers at high, then
  6 at max for the two mistrals.
- **2026-12-22 (operator "stay on .56 a bit longer and add more models"):** `.56`
  stays open for more models; round 111 (the `.57` bump) may be built but not
  merged. Keep the graded key stable (scripts-only rounds are fine); a graded
  change would need a new rehearsal and canary, a grader change a flake bar.
  Under `.56` the request sends no `max_tokens` (R123-4), so new models need an
  endpoint whose output limit is well above 32k.
- **2026-12-22 (operator "rerun glm p4, restart grid, standing rules"):** max C
  had dropped to one lane (a billing-sidecar fault's STOP, which
  `grid-decide.sh confirm` for another career then deleted: R130-7). Restarted;
  its chain stopped at once because deepseek's model check refuses at peak
  hours (09:21-09:43 CET idle; the chain now keeps a check that passed at max
  in the last 5 days). Round 131 merged (`101b1ed`, DECISIONS #49): a faulted
  phase reruns once without a hold, haiku's bill is confirmed up to 4x; both
  `.56` chains set the variables (max C from this restart on).
- **2026-12-22 (operator "do it", after the project review):** max C stopped
  (four partial phase-1 cells hidden; ~$45 saved). New models screened: one
  career each at high; careers 2-3 only at >= 55, max only at >= 70.
  Operator: careers 2-3 at max for deepseek-1214 and muse-ember-1.1 (after the
  screen). Round 132 merged (`eb79587`): a paid muse-ember career no longer
  vanishes into the free pilot (muse-ember at high ranked again); page cap 512
  KB. Round 133 dropped (the "#2=" ranks are the most-likely-rank method, not
  a bug). `target/release` still needs a rebuild at the next gap before the
  board is published.
- **2026-12-23 (operator "yes", after the reviewer's `.57` review on the `.56`
  record: 204 graded cells, 49 careers):** the top is full (6 careers at 76,
  13 at 70+); repair rounds pass 57 % (72/126) but 109 failed tickets (423
  points) never got one because the first attempt spent the budget; the
  biggest loss is the not-run cascade (708 points, mostly weak models; 4
  careers zeroed by ticket 0); no cheating seen. Rounds rewritten: 111 B1 is a
  30 % repair reserve on top of the ticket budget, inside the phase cap (a 70 %
  stop would cut 111 passes that spent the whole budget); 127 checks the
  built binary and the runtime image instead of refusing `build.rs`,
  workspaces and dotted keys (those stay audit flags); 128 drops T1 (ticket 11
  `sleep`), makes T2 conditional, keeps T3-T5 as room at the top, adds T6 (a
  $0 replay of the `.56` careers on the `.57` graders) and T7 (equal points:
  cost before perf). Round 129 unchanged. Proposed `.57` line-up (operator's
  word pending): high only; models below about 40 on `.56` only if B1/B2 is
  what is being tested.
- **2026-12-23 (operator "merge" x2, "1 3 yes"):** rounds 135 (a rerun's live
  monitor reads its own folder) and 136 (the rank badge counts any number of
  careers; 3^14 combinations had dropped the board to chained "#1=" ties)
  merged. mistral-5-flash careers 2-3: 54, 57 (median 57). Screen of
  gpt-6-luna-pro 54.0 (one point under 55; stops) and hy4 0 (its own
  ticket-0 build error, then catch-ups from empty; the zero stood by
  DECISIONS #50). `docs/audit-waivers.txt` written (the publish check's run
  audit had never been waived). `target/release` rebuilt with round 136;
  publish dry run PASS (40 findings, all waived; 309 KB and 327 KB pages).
  Waiting: the operator's publish target and URL. Finding for `.57` review:
  luna-pro phase 4 metered $0.97 (under the $0.99 cap) but was billed $1.13
  (1.16x, under the 1.25x guard), so a phase can cost the provider more than
  $0.99.
- **2026-12-23 (operator: "not able to publish from this server"):** `.56`
  exported with `scripts/publish.sh --yes` into a local folder
  (`/home/ubuntu/sdb-publish/site-56`, checks PASS) and packed as
  `/home/ubuntu/sdb-publish/sdb-sql-56-20261223.tar.gz` for the operator to
  copy to the laptop and upload. Finding (publish tooling, next round):
  `rsync -a "$export/"` copies the export's `mktemp -d` mode 700 onto the
  target folder, so a pushed site would be unreadable by a web server; the
  export should be chmod 755/644 first, and an archive mode (`--archive`)
  would fit the laptop route.
- **2026-12-24 (operator: "merge", then "yes", "do it", "merge"):** round 138
  merged (`484b123`): the portal shows ranked, validated results only.
  gpt-6-luna-pro (54) is dropped; no more careers. Five models registered
  (hy4.1-flash, particle-1, intellect-4, beam-1.0, solar-mini-4-5) and the
  chain `sdb-new5` started at 07:46 CET: a rehearsal and a canary on the new
  key, one career each at high, haiku careers 2-3 at max, then the standing
  screening rule (>= 55, >= 70). Its three deepseek rehearsal careers wait for
  the off-peak window (11:00 CET), so paid cells start about 3 h later than
  first estimated. The `.56` site is live at `https://subdollarbench.org`;
  round 139 (counts, marks, the site's own tags) merged. After the chain:
  rebuild `target/release`, refresh the site with haiku at max
  (`SDB_PUBLISH_URL=https://subdollarbench.org/`), and pack a new archive.
  `.57` has no start date yet (operator).
- **2026-12-24 (operator "yes"):** `.57` on hold with no date (DECISIONS #52);
  rounds 111 and 127-129 wait. Round 141 drafted: `.56` maintenance that needs
  no rerun. First think on a second career:
  `docs/PROPOSAL-second-career.md` (nothing decided).
- **2026-12-25, finding for a later `.57`:** ticket 18's prompt says what a
  missing or wrong `AUTH` answers, not what a correct one does; the grader wants
  an `OK` line. Three `.56` gradings failed on "no answer to AUTH" (qwen4-35b-a3b
  once, gpt-6-luna twice), about 34 answered it. One sentence in the prompt.
