# Rounds

Each unit of work is a **round**: one file `NN.md`, which goes from spec
to checklist, then review, then merge record. The process (who writes
what, branches, gates, freezing) is in `/AGENTS.md`. Start a new round
from `TEMPLATE.md`.

| Round | Theme | Status |
|---|---|---|
| [22](22.md) | Findings from the Haiku career: crash grading, timeout feedback, `waiting` status | merged `91bcb24` |
| [23](23.md) | "What does a dollar buy": dollars, not turns, limit a session | merged `bd7477f` |
| [24](24.md) | The rules fingerprint covers sdb-sql (freeze prerequisite) | merged `fed6519` |
| [25](25.md) | Display follow-ups (crash label, `waiting`, relabel, API cost, refusal text) | merged `b185773` |
| [26](26.md) | Turns inside an attempt follow the dollar rule (R23-7) | merged `644931d` |
| [27](27.md) | Freeze prerequisites: stable stamp, snapshot ids, list price vs bill, flake bar | merged `377b364` |
| [28](28.md) | Freeze hardening: oracle in the stamp, one path list, flake-bar ergonomics, cap shown | merged `2b1db80` |
| [29](29.md) | The freeze: final rules version, CI, last stamp fixes | merged `bde6527` |
| [30](30.md) | CI matches the bench and runs once; status `rules_version`; needle checks print the log | merged `94b24ba` |
| [31](31.md) | A failed live proof keeps its evidence (proof log, flake-bar output, `.41` wording) | merged `1e69d41` |
| [32](32.md) | CI builds the sandbox image (no graded path; gate after the flake bar) | merged `458cf06` |
| [33](33.md) | The CI sandbox runs as the runner's UID (no graded path; gate waived) | merged `f23b3ac` |
| [34](34.md) | The freeze declaration (docs only; rules frozen at `.41`) | merged `9450354` |
| [35](35.md) | CI skips two tests that need the bench host (`ci.yml` only; ratchet 83 on active code) | merged `2eac5aa` |
| [36](36.md) | The candidate's image is stamped; no empty stage-4 dataset (rules `.42`) | merged `cc074f3` |
| [37](37.md) | Tests don't share host state; CI runs the whole fast set | merged `64d83d4` |
| [38](38.md) | A fresh `bench.db` opens on the first try (no graded path) | merged `ba83d58` |
| [39](39.md) | Run is a page from the Board, Live is an overlay (GUI only) | merged `9ec5c32` |
| [40](40.md) | The CLI runs the official cell and says what it ran (no graded path) | folded into 52 (operator 2026-10-30) |
| [41](41.md) | The CLI, the API and the portal serve only sdb-sql (no graded path) | merged `17d09eb` |
| [42](42.md) | `subdollarbench tui`, a terminal console like htop (graded: `Cargo.lock`) | merged `b28674d` |
| [43](43.md) | Delete the retired tasks; the graded findings (graded: full gate + bar) | merged `4e37c4a` |
| [44](44.md) | Publish the grid: careers on the board, the results views, deploy (no graded path) | merged `a3a4e19` |
| [45](45.md) | The perf score: workloads, score, contract, rules `.43` (v2 of the board) | merged `c84c5ea` |
| [46](46.md) | Price the grid models: luna, mimo-v2.6-flash, qwen3.8-flash (graded: `src/cost`) | merged `e44705f` |
| [48](48.md) | Careers in parallel lanes: `--worker`, a grading lock, a load bar, `scripts/grid.sh` (graded: full gate + bar) | merged `1b28eb0` |
| [49](49.md) | W4 counts only durable commits: data on disk, a flush check, R45-3/R45-6, rules `.44` (graded: full gate + bar) | merged `bdffb77` |
| [47](47.md) | The board v2: perf column and tie-break; R44-6/7/8/13 (graded: full gate) | merged `c47e679` |
| [50](50.md) | The grid driver and the flush counter: R48-4..7, R49-2, R49-3 (graded: full gate) | merged `6c04723` |
| [51](51.md) | Publishing: a marked target, one secret list, the results page (R44-9, R44-10, R44-14, Q8 a; R43-1, R43-2; graded: full gate) | merged `0f2e364` |
| [52](52.md) | The operator's tools: GUI, TUI and CLI (R39-4, R42-6..8, round 40; R47-1, R51-1) | merged `0690c3d` |
| [53](53.md) | Two cells at once: a lock per worker, distinct ids, the sweep keeps campaign containers (2-lane smoke; graded: full gate) | merged `e111d69` |
| [54](54.md) | Tooling: rehearsal cells for $0, seen-failing records, git hooks, citation check (graded: full gate) | merged `7731cda` (operator 2026-10-31 "merge"; R54-1 fixed) |
| [55](55.md) | The TUI shows real numbers: one points scale, live spend, the image field, R52-1; R54-3 (the pre-push hook) | merged `81c1a0b` |
| [56](56.md) | A hung tool call and two lanes: stall guard, the live line names the tool, the audit key delta per lane, `concurrent_cells`, the Board's hung-agent warning, Docker tools refuse beside a cell (R54-2) | merged `9380525` |
| [57](57.md) | Tooling follow-ups: the hook reads its allowlist from the pushed commit (R55-3); a stall is always `wall` (R56-3) | merged `57fbdc3` |
| [58](58.md) | Grading: a busy retry is a time budget with jittered backoff (the bar's stage-12 flake); rules `.45` (full gate) | merged `36c512d` |
| [59](59.md) | Tests: the busy-streak test gets its headroom back (R58-2; graded: full gate, no bump) | merged `f3d4292` |
| [60](60.md) | Tests: the perf self-check measures again once on a loaded host (R59-1; graded: full gate, no bump) | merged `a821adf` |
| [61](61.md) | The bar converges and the gate gets faster: test code leaves the key, one rerun, detached long jobs, a `--ready` gate (graded: full gate, no bump; D1 a, D2 a, D3 yes, D4 `--ready` gate; 9 items) | merged `3da9265` |
| [62](62.md) | Tooling after round 61: a sharper `--ready`, the bar stops on a harness failure, the pre-push hook (R61-6, R61-7, R61-10, R61-11; no graded path) | merged `efb5732` |
| [63](63.md) | The perf port race (R61-12) and the faster bar (R61-8) (graded: `--ready`, no bump) | merged `b8f141e` |
| [64](64.md) | The results page and the Board read clearly: wrong header numbers, the rehearsal on the Board, duration/turns/tokens (R63-2; F6 variance views; no graded path) | merged `5300e8e` |

**Status values:**

- `draft`: being written, and may still change.
- `open`: frozen; the implementer works on it.
- `on hold`: the operator stopped it with no date; nobody works on it.
- `ready <commit>`: implemented and gated.
- `review`: under review.
- `blocked`: review blockers are open.
- `merged <commit>`: done.

Rounds 1-21 predate this process. Their reviews are in
`archive/REVIEW-rounds-01-21.md`, and their specs and "landed" notes are
in `archive/TODO_CAMPAIGNS-to-2026-10-22.md`.
| [65](65.md) | A provider credit failure stops the grid (R63-3); a balance preflight; `publish.sh` uses the one key; fresh input tokens on every route; the published pages read clearly (F6-F8 added after open) (graded: `--ready`, then a bar) | merged `3fae830` |
| [66](66.md) | Ready for the next grid: four new models priced; one board per rules version, every fingerprint shown (graded: `--ready`, then one bar for 65+66) | merged `1a1aa3b` |
| [67](67.md) | The bill matches the snapshot (one pinned provider per model; billed recorded beside list); the GUI shows every run (R66-5, R66-4, R64-3, R66-3) (graded: `--ready`, then a bar) | merged `dc3cacb` |
| [68](68.md) | The bar is required only when grading changes: grader vs plumbing paths, a grader key, a rehearsal record per commit, a pre-grid model check through the sandbox's omp (DECISIONS #26, #28) | merged `9a63909` |
| [69](69.md) | A facelift for the public pages: one palette, a plain header, the board leads with the answer, the results page reads as a report (display only) | merged `6e6c8ee` |
| [70](70.md) | The facelift's follow-ups: the rehearsal footnote, the phone board, cards that match the board, restored tests, polish (R69-2 to R69-7; display only) | merged `5356bd7`, follow-up `2fef700` |
| [71](71.md) | The board stays small and distinct as the grid grows: one agreement strip, a 30-career size budget enforced at publish, 10+ colours with a second channel (R70-2 to R70-4; display only) | merged `aa36801` |
| [72](72.md) | The expanded careers use the board's width: a full-width row, a compact one-line career label, phone cards, equal markers (R71-3; display only) | merged `6459c68` |
| [73](73.md) | Price rows for glm-5.3-flash and ling-3.1-flash (opens after round 68) | superseded by 75 |
| [74](74.md) | Run health: per-phase health numbers, a live check that stops a bad phase, a canary lane, an audit that gates publishing, the `ref-sql` dropouts fixed, health on the GUI | merged `2fa7f5b` |
| [75](75.md) | A new rules version: the reference port fixed in the prompt, omp pinned for real, what the candidate sees graded, pins for 10 models, every model reruns | merged `0404736` |
| [76](76.md) | The earlier `.45` results stay visible beside the new board until each model reruns; publish from 1 complete `.46` model (display only) | merged `0f3ab47` |
| [77](77.md) | A retried rate limit is not a billing fault (a 429 omp gets past no longer stops the grid); rate limits counted; the grid-end audit sees the export | merged `614f4e8` |
| [78](78.md) | The board shows each career's language and test coverage; parked display findings (display only) | draft |
| [79](79.md) | The opencode candidate harness is fit for a graded comparison: no host mounts, health and faults, the model check, hidden comparison cells | merged |
| [80](80.md) | A narration voice cloned from the operator's own recording: the reading text, the recording check, resumable narration, a pronunciation list (outside the graded code) | merged |
| [81](81.md) | The `.47` sandbox: Rust only (operator, 2026-11-13), no package registries, the harness builds and rejects a non-Rust server, rules `.47` | merged |
| [82](82.md) | opencode is the graded harness: the default, one model per session, effort checked, the carried R79 items | merged |
| [83](83.md) | The `.47` model checks are trustworthy: the wrong-pin probe, the beside-a-job refusal, off-peak, why hy4 and luna bill 1.6x | merged |
| [84](84.md) | The scored cost counts every opencode call (the end-of-run summary call) | merged |
| [85](85.md) | The board shows the real bill: opencode phases record OpenRouter's per-call cost; a model-level backfill; the page explains the gap | merged |
| [86](86.md) | Rules `.48`: a ticket's turns and time scale with its budget | merged |
| [87](87.md) | The billing proxy streams | merged |
| [88](88.md) | Rules `.49`: coverage on a fresh build; the bill counts every attempt | merged |
| [89](89.md) | Rules `.50`: grader fixes from the code audit, each with tests | merged |
| [90](90.md) | Money and the grid: every dollar counted, every rerun possible | merged |
| [91](91.md) | A faster bar that also catches wrong grades | merged |
| [92](92.md) | Rules `.51`: the audit leftover grader fixes | merged |
| [93](93.md) | Harness and grid guards from the audit | merged |
| [94](94.md) | Models are data: add a model without a round | merged |
| [95](95.md) | Rules `.52`: one store loss cannot poison a career | merged |
| [96](96.md) | A messy rehearsal: catch real-candidate bugs before paid runs | merged |
| [97](97.md) | The replay fixtures' history and the grid self-test | merged |
| [98](98.md) | Free models get their own board | withdrawn |
| [99](99.md) | Rules `.54`: the suite asks only what the contract says | merged |
| [100](100.md) | Rules `.54`: a fault is not a score | merged |
| [101](101.md) | The Board shows every finished career | merged |
| [102](102.md) | The host and the grid: hooks, holds, restarts, canary | merged |
| [103](103.md) | Find grader bugs before paid runs | merged |
| [104](104.md) | The free-ladder tools, after their first use | merged |
| [105](105.md) | Grading fixes before the paid pilot (rules .55) | merged |
| [106](106.md) | The .55 grading follow-ups (rules .56) | merged |
| [107](107.md) | The test tools, second pass | merged |
| [108](108.md) | Host safety | merged |
| [109](109.md) | The web UI | merged |
| [110](110.md) | Reporting and statistics (before `.56` is published) | merged |
| [111](111.md) | Budgets and requests (rules `.57`, first of four) | on hold |
| [112](112.md) | omp gets its own home per run (R102-18) | dropped (omp retired, round 124) |
| [113](113.md) | The regrade replays each ticket on its own code (R104-3) | draft |
| [114](114.md) | Split the large modules | draft |
| [115](115.md) | The audit tools, third pass | merged |
| [116](116.md) | The web UI, second pass | merged |
| [117](117.md) | The web UI and audit tools, third pass | merged |
| [118](118.md) | The audit and grid tools; the omp CI flake | merged |
| [119](119.md) | Medium and xhigh efforts | merged |
| [120](120.md) | The free tools and the audit's shrunk repros | merged |
| [121](121.md) | A prompt longer than a command line | merged |
| [122](122.md) | The board, the audit and a pin | merged |
| [123](123.md) | A watchdog, with a local triage draft | merged |
| [124](124.md) | Retire omp; the harness is opencode only | merged |
| [125](125.md) | The grid's lanes and the operator's decisions | merged |
| [126](126.md) | The watchdog, second pass | merged |
| [127](127.md) | Anti-cheat (rules `.57`, second of four) | on hold |
| [128](128.md) | Ticket rigour and room at the top (rules `.57`, third of four) | on hold |
| [129](129.md) | The proxy and grader hardening (rules `.57`, last of four) | on hold |
| [130](130.md) | The board's size budget fits three careers a model (R110-1) | merged |
| [131](131.md) | The operator's standing rules for faults and haiku's bill | merged |
| [132](132.md) | Two board fixes before `.56` is published | merged |
| [133](133.md) | Ranks count ranked rows only | dropped (wrong diagnosis) |
| [134](134.md) | Fewer stops: the audit, the zero guard and the lanes | merged |
| [135](135.md) | A rerun's live monitor reads its own folder | merged |
| [136](136.md) | The rank badge counts any number of careers | merged |
| [137](137.md) | A board in rank order, and two cleaner pages | merged |
| [138](138.md) | The portal shows ranked, validated results only | merged |
| [139](139.md) | The public site: right counts, clear marks, its own tags | merged |
| [140](140.md) | Audit and publishing tools: no pass on nothing, no false alarms; a laptop archive | draft |
| [141](141.md) | `.56` maintenance: what needs no rerun | merged |
| [142](142.md) | A second campaign can run beside sdb-sql | merged |
| [143](143.md) | sdb-os, tickets 0-4 | merged |
| [144](144.md) | sdb-os, tickets 5-7 | merged |
| [145](145.md) | sdb-os, tickets 8-10 | merged |
| [146](146.md) | sdb-os, faster grading and tickets 11-13 | merged |
| [147](147.md) | The persistence reads only ask what the task text promises (a grader fault in 19 of 67 careers) | merged |
| [148](148.md) | sdb-os spends what a phase leaves on its lost tickets | merged |
| [149](149.md) | Six scores corrected, each with a visible note | merged |
| [150](150.md) | The public pages say what was tested, what was found, and one meaning per number | merged |
| [151](151.md) | Two or three comments on each model, and a shorter results page | merged |
| [152](152.md) | The paid launcher can read sdb-os's checks | merged |
| [153](153.md) | A right kernel always passes ticket 13 | merged |
| [154](154.md) | sdb-os: a lost register is always caught, a slow start never fails | merged |
| [155](155.md) | sdb-os, tickets 14 and 15: the disk | merged |
| [156](156.md) | sdb-os, tickets 16 and 17: power cuts, and servers that come back | merged |
| [157](157.md) | sdb-os, tickets 18 and 19: hostile programs, and four processors | merged |
| [158](158.md) | sdb-os, ticket 20: a 3D game | merged |
| [159](159.md) | sdb-os's proofs run in lanes, and all of them belong to `ready` | merged |
| [160](160.md) | A ticket's money counts its helper agents, and a phase stays out of peak hours | merged |
| [161](161.md) | Finished sdb-os careers can go on into a fifth phase | merged |
| [162](162.md) | sdb-os, tickets 21 and 22: threads, and copies that share memory | merged |
| [163](163.md) | sdb-os, tickets 23 and 24: signals, and more memory than the machine has | merged |
| [164](164.md) | sdb-os, tickets 25 and 26: an unchanged SQLite, and the power goes while it works | merged |
| [165](165.md) | sdb-os: how fast a kernel is, shown beside its points | merged |
| [166](166.md) | sdb-os: every slow boot gets a second try | merged |
| [167](167.md) | sdb-os, for the next version: lost tickets get a real second chance | draft |
