# Deferred decisions

One entry each; 5 lines max. Status + next trigger, not essays.

## 1. Throughput curve deliberately unchanged (2026-10-03.5, updated 2026-10-14)
`src/report/rules.rs` regime notes: verifier pins shipped, curve untouched —
zero anchored ratios in the fresh wave (5/5 drifted), so any retune is unverifiable.
2026-10-14: reproducibility evidence arrived by the batch — the same pinned ref
measured 87.7k vs 142.2k within seconds (two concurrent batches), tracking the
n=5000 window's 2.31x spread/CV 27.5%; n=100k windows measure 1.26x/CV 5.8%
(10 windows, same client/path). Fix landed: windows lengthened + bench files
hashed (RULES 2026-10-14). Curve still unchanged — now it has a stable
instrument to validate against.
Revisit when a wave yields anchored redis/http ratios under the 2026-10-14 stamp.
Ref: `6891313`, `src/report/rules.rs`, `src/bench/mod.rs`.

## 2. DNS task removed, rows archived (2026-10-05)
Lenient verifier (hard-coded-table satisfiable) + unmeasurable mock denominator
+ unprovable `.invalid` forwarding. Code+prompt+verifier deleted; 5 rows in
`provenance-witness/dns-archive-20261005.tar.gz`; strings still parse.
Revisit only with a strict verifier + real CoreDNS denominator. Ref: `ce08325`.

## 3. Reasoning effort is a request, not a guarantee (2026-10-01)
n=1/cell probe: deepseek ignored the flag (13 turns both settings); qwen +54%
completion while totals fell. Not a controlled variable — waves run ONE level.
Revisit with n>=9/cell completion-token coefficients. Ref: `1a06967`, README §effort.

## 4. Egress proxy is not an enforcement boundary
Allowlist sidecar = `*_PROXY` env vars; raw sockets bypass it by design
(measured 2026-09-30). `--internal` net + abort-on-sidecar-fail is the real
containment; per-run capped keys bound the blast radius. Ref: `9868226`, `src/sandbox/omp.rs:490-525`.

## 5. Compute floor inside effective cost (2026-10-03)
`C_eff = C_API + T*$0.00003 + N*$0.00000005` (cached 0.25x): wall-clock proxy so
idle-spin isn't free; dominates cheap-model cost by design. Cached fraction cut
0.25 after double-billing finding (109k cached of 127k on one run).
Revisit if latency variance swamps model signal. Ref: `src/cost/calculator.rs:18-35`.

## 6. Review judge defaults to muse-spark, advisory-only (2026-10-03.7)
`review_model` defaults to `openrouter/meta/muse-spark-1.3-contributor`
(`src/config.rs:127,150`); synthesis is grounded in deterministic stats +
manifest failures, never a verdict. `canonical_best` is the shared tie-break
(pass rate, then throughput else efficiency). Revisit on judge-model rotation.

## 7. Audit repair: cures, consolidation, DQ exclusion (2026-10-09)
Second-agent audit verified 5/7 findings; fixed all: compliance test-scope
+ import-line skip, launch-error split, 100%-pass status parity, `repair`
command (7 DQ + 41 agent_killed cures, 12 loose groups merged, 818 runs
pruned), ranked boards exclude cheats. Declined: CSRF lockdown on auth
bootstrap (breaks headless CLI), zero-cost rescoring (policy, not defect).
Stamp `2026-10-09.1`; prior stamps need `backfill --yes` to unify.

## 8. Zero live-delta is not zero spend (2026-10-09.2)
Cost came from `live_spend_delta.unwrap_or(formula)`. `/auth/key` reports
*weekly* usage with variable lag, so a counter that had not caught up read
exactly `0.00` — and 144 archived muse-spark runs (2026-10-06, a paid model
at $0.10/$0.20 per M) recorded that false zero. It flattered their
efficiency scores and parked a paid model on the free board. Rule now:
a delta that *moves* is the measurement (credits, promos, provider-specific
billing live there); a zero delta never overrides a positive formula cost —
the token-priced formula wins and the disagreement is recorded
(`resolve_api_cost`, sources `live` / `formula` / `formula_zero_delta`).
Retroactive fix is **annotation, not rescoring**: `cost-annotate` writes
`cost_formula_usd` from recorded tokens at *catalog-confirmed* prices onto
those rows (manifests, results, both bench.db tables), so `tierOf` reads
them paid. Archived `cost_usd`, effective cost, and scores are untouched —
re-deriving published numbers is a grading decision, needs its own review.
An unconfirmable price (catalog miss) leaves the row alone rather than
pricing it from the offline fallback, which would relabel genuinely free
rows as paid. Ref: `src/cost/calculator.rs`, `src/report/cost_annotate.rs`.

## 9. Machine effort on both harnesses + recovery over reclassification (2026-10-09.3)
Effort is harness-relative by construction (`max` = most the path
supports; ranks never mix harnesses). OMP drives it through the
`--thinking` machine flag; its runner-side max→high pre-clamp was removed
after live probes proved the CLI downgrades unsupported levels itself
(`thinkingLevel: "high"` recorded, exit 0, no HTTP 400) — the downgrade is
now surfaced as `[THINKING]` next to the requested level instead of
silently pre-applied. OpenCode maps effort to model `#variant`
(`-m provider/model#variant`, per-trial `OPENCODE_CONFIG_CONTENT`
definitions), which the openrouter package forwards as native
`reasoning.effort`; prose stays as fallback, and a variant-resolution
failure retries once prose-only (instant, zero-spend, bounded by flag).
Turn-1 reasoning cutoffs (exit 0 + 0 tools + empty workspace) resume the
same session with a tool-first nudge, cap 2 per trial — recovery converts
dead trials into scored ones, while retroactive reclassification of the 26
archived cutoff rows was rejected (verdict-honesty rule: the model
disobeyed explicit tool/concision directives, so the 0% stands; history
gets annotated, never rescored). Turn-telemetry fix (steps_taken
propagation, 171/171 opencode rows read 0) rides along with no grading
impact. Ref: `src/sandbox/opencode.rs`, `src/sandbox/omp.rs`,
`TODO_EFFORT.md`.

## 10. Proxy fixtures go deterministic (2026-10-11.2)
Stages 1–2 learn upstream markers from identical in-process stubs when
host publishes decay (fallback, docker path untouched when healthy);
dead containers fail loud naming the fixture instead of misattributing.
Stage 4 kills via pause/unpause (immune to stop/start re-publish and
concurrent-rm races) with rejoin proven via proxy rather than direct
dial — strictly stronger (slow rejoin now fails) and documented as such.
Bumped (not silent) because stage-4 verdicts can differ: consistency with
the file's every-change-bumps history outweighs the "same wire behavior"
argument, and the strictness delta deserves visibility. Ref:
`src/verifier/proxy.rs`, `TODO_EFFORT.md §M`.

## 11. Campaign portfolio: compose capability stages, don't run 7 campaigns (2026-10-14)
Seven single-shot tasks do not become seven campaigns: verifier rigor
(seeded, byte-level, anti-cheat hardened) is the expensive asset and
campaigns compose it — sdb-kv absorbs redis/pubsub/wal (tickets 1-3) plus
later disk/compaction + admin binary protocol; sdb-edge <- proxy;
sdb-http <- http; **sdb-queue** is the one new app (leases/ack/nack/DLQ
= temporal state machines); pdf deprioritized to archive. Single-shot
boards retire to genesis/history within their stamps; nothing is deleted
(archive/annotate; DNS is the only removal precedent, for an unsound
verifier).
Next trigger: after the sdb-kv model grid validates the method; port
order sdb-kv stage-2 -> sdb-edge -> sdb-queue -> sdb-http.
Ref: `TODO_CAMPAIGNS.md` portfolio, `docs/PROPOSAL-iterative-campaigns.md`.

## 12. Campaign repair reserve: initial cap = min(max_turns - max_turns/4, 50) (2026-10-14)
Live canary evidence: a 25-turn ticket consumed the whole shared pool
(25/25) on the initial attempt, the repair round never fired
("Global turn budget reached across attempts"), and a last-minute rewrite
shipped a compile error that repair would have caught. `max_turns` IS the
pool; the old initial cap = min(max_turns, 50) left a 25-turn ticket with
zero repair room. Option (b): campaign stages reserve a quarter of the
pool (min 1 turn) for repair; single-shot behavior unchanged; pools >=50
are unaffected (the 50-cap binds first). Revisit if models thrash against
the reduced initial budget (watch cutoffs / regressions on the re-run).
Ref: `src/pipeline.rs` initial_turn_cap, `TODO_CAMPAIGNS.md` D6.
Validated live (2026-10-14, run 2): all four canary tickets passed;
ticket 3's initial attempt hit its cap mid-WAL with a three-line compile
error, and the 7-turn repair round fixed exactly those lines to 6/6 —
the failure mode that motivated the reserve.

**Amendment (2026-10-14, same day): floor 8 -> 12.** Three further cells
showed the 8-turn floor cannot cover the dominant failure class — an
interrupted refactor left uncompilable code at the initial cap:

- ling run 4 (Go): repair fixed `package main` + duplicate `store.del`,
  then hit the limit immediately; 2-4 more turns would have reached a
  build. (The residual AOF replay bug then failed the ticket honestly.)
- ling run 5 (Go): repair spent 7 turns surveying a 900-line file and its
  single edit landed at turn 8.
- inkling probe: never reached a single edit inside 8.

Meanwhile repairs that ARE small (a deterministic pub/sub bug, ling run 4
s2) succeed inside 8 and will keep succeeding. So reserve =
`max(max_turns/4, 12)`, capped at `max_turns/2`; small pools pay up to 4
turns of initial budget (25->13, 30->18, 40->28), which is net-positive
for the observed class: models that leave uncompilable code do not finish
at 17-30 initial turns either, while repair starts from a precise failure
report on a near-complete file. Graceful degradation for tiny pools is
unchanged (10->5, 4->2, 1->1). Revisit if small tickets start failing
initially where they used to pass.

## 13. Operator decisions (2026-10-14): HA, s3 pool, protocol gating, linear curve, CI gate (2026-10-14)

Six open questions answered by the operator (full detail:
`docs/OPEN-QUESTIONS.md`); all landed the same day under RULES
`2026-10-14.11` unless noted:

- **HA finale (ticket 10)**: automatic failover — survivors promote the
  replica with the highest replication offset (tie: lowest port) within
  **T = 10s**; the network-partition stretch check is deferred. The build
  follows the proposal's Stage 10 launch/replication/sync-ack/rejoin
  contract.
- **s3 durability pool 30 -> 36 turns** (initial ~24 + 12 repair):
  four consecutive ling cells died at the 30-turn wall in the same
  "repair ran out mid-refactor" class. Cells measured earlier used 30
  (loose comparability; grid log notes it per cell).
- **Protocol gating (scoring-v2 option A)**: `validate_comparison_wave`
  refuses mixed-protocol waves (legacy stamps group as `unknown`);
  `merge_subruns` stamps mixed parents `mixed`; portal rollups group and
  badge by (rules regime, protocol). SPRT (C) and top-up (B) deferred.
- **Throughput pricing is linear**: `score = base_eff x speed_ratio`
  (retires `r(1+2r)`, where 2x speed could cost 10x and tie). Revisit if
  a wave shows r > 1.5 is a reliable quality signal.
- **Bench CI coverage gate 50 -> 80** (`--fail-under-lines 80`),
  dogfooding the campaign's own §6 standard. Actions stays disabled, so
  the gate is inert until CI is re-enabled; the bench measured ~70% lines
  and needs coverage work on docker-gated paths first (TODO_CAMPAIGNS
  hygiene).

## 14. Stage-2 wave: disk residency, compaction, SDB1 v2 admin protocol (2026-10-15.1)

The sdb-kv ladder grows three tickets (11-13; pipeline stages 14-16;
RULES `2026-10-15.1`; acceptance ids up to 16). Design choices and why:

- **Disk residency is enforced by the container memory cap, not by
  inspecting the implementation.** Stage 14 restarts the candidate with
  `SDB_DATA_DIR=/data` on a host bind mount under a 192MB limit, writes
  ~480MB of 240KiB values, reads back byte-exact, deletes, then SIGKILLs
  and restarts. A value-per-key RAM map OOMs; an offset-index +
  append-log passes. We grade the observable property (serve data far
  larger than the process limit, survive a crash), not a design.
- **The compaction gate measures the host bind mount, not self-reported
  numbers** (<= 3x live bytes within 30s after ~860MB of churn; 48MiB
  live => <= 144MiB). 3x tolerates rewrite/AOF amplification while still
  proving real reclamation. Values are hex-of-PRNG: poorly compressible,
  so zipping values cannot fake the footprint; the bound is generous
  enough that legitimate per-value compression plus compaction still
  passes.
- **Admin protocol v2 = the existing SDB1 asset, extended in place**
  (proposal: "admin binary protocol v1 -> v2"). Framing is unchanged
  (magic/seq/opcode/status/len/CRC32); v2 adds STATS (0x06, a
  `field:value` payload mirroring the INFO counters) and requires one
  store behind both protocols (SDB1 PUT <-> RESP GET in both directions).
  Cross-protocol coherence is cheap to check and expensive to fake; the
  verifier reuses the binproto framing crate asset (98% covered).
- **Port 6395 is published only when a ticket's acceptance includes
  stage 16** (worker offset), same discipline as the dashboard port: an
  unused published port is a collision failure mode.
- **Ticket evolution, not a new campaign**: the stage-2 wave appends
  tickets to the living sdb-kv workspace so the ladder story stays one
  siteline; older cells are stamped earlier rules and remain
  non-comparable without `backfill --yes` (loose-comparability policy).
- Offline validation: mock SDB1+RESP servers (pass, split-store fail,
  STATS-field fail), sparse-log compaction pass + no-shrink fail,
  live-docker bind round-trip. Live execution of 14-16 awaits a model
  that reaches ticket 11.
- Live proof (same day): `test_pipeline_eval_only_stage2_disk_and_admin_live`
  drives a reference mock candidate (offset index + append log + idle
  compaction + SDB1 v2) through the real pipeline for stages 14-16; all
  three pass, including the SIGKILL re-reads and the footprint gate. Real
  campaigns on worker 0 publish 6395 1:1 as documented; eval-only workers
  hand the offset admin port to the candidate via argv.

## 15. sdb-edge: the proxy campaign (2026-10-15.2)

Second portfolio app (DECISIONS #11 order) and the first non-redis
campaign. Task `proxy`, seven tickets (0-6) on one living workspace,
RULES `2026-10-15.2`. Design choices:

- **Task adapter, not a fork**: `Acceptance` gained `proxy_stages`
  alongside `redis_stages`; validation ranges are per task (redis 1..=16,
  proxy 1..=9); the CLI and rollout resolve the list for the campaign's
  task. Adding an app is now a task adapter, not a new code path.
- **Single-shot boards are frozen**: stages 6-9 run only when a campaign
  acceptance includes them (`campaign_only`), so the existing 5-stage
  proxy task and its history are untouched; new grading lives in new
  stamps only.
- **The render score extends the asset we already had**: routing,
  round-robin, framing/keep-alive, failover and throughput came from the
  single-shot verifier (88% covered); the four new stages reuse its
  marker fixtures, `docker pause` failover pattern and mock harness.
- **Stage 6 vs stage 4**: stage 4 (pause + zero failures) accepts slow
  clients that eventually succeed through a client deadline; stage 6
  makes the *per-request* budget explicit (2500ms worst case) so a proxy
  without upstream timeouts/retry fails even though every request
  "eventually" returns 200.
- **Stage 7 grades a health surface, not just behavior**: `/status` with
  `upstreamN: up|down` lines, flipped by active probing **while the proxy
  is idle** (passive inference cannot fake it), and recovery <=5s.
- **Stage 8 is default-off** (`SDB_PROXY_CACHE_TTL=0`/unset = no
  caching): earlier tickets run without cache semantics, and the stage
  restarts the candidate with the TTL env, so caching can never mask
  round-robin or failover (a path-keyed cache would otherwise serve one
  upstream forever). `X-Cache`/`Age` make cache behavior observable, and
  byte-identical HIT bodies block header-only cheating.
- **Stage 9 mirrors the sdb-kv hardening ticket**: cheap rejection
  (431/413), slow-loris reclamation under a 128MB cap, liveness after.
- **Throughput (stage 5) stays single-shot** until proxy baselines are
  recorded (a perf ticket with the 1.3x gate is a later ticket, J6), and
  **TLS termination is deferred** to J6 (a verifier TLS client is needed;
  stdlib-only Rust candidates would otherwise be disadvantaged).
- Live proof (2026-10-15): the reference proxy passed the full ladder
  through the real pipeline (acceptance [1,2,3,4,6,7,8,9]; all 8 stages
  PASS). The run exposed one harness defect and fixed it: candidate
  restarts did not re-attach to the run network, so a restarted candidate
  could not resolve `upstreamN` aliases (symptom: getaddrinfo stalling
  against the host resolver). Restart blocks now call
  `connect_candidate_to_network()` (proxy stages 8/9 and the two redis
  disk stages).

## 16. sdb-queue: the job-broker campaign (2026-10-15.3)

The portfolio's one genuinely new application (DECISIONS #11). New task
type `queue` (port 6385), nine tickets (0-8), 9-stage suite, RULES
`2026-10-15.3`. Design choices:

- **Lease ownership by connection**: a lease belongs to the connection
  that took it; ACK/NACK from elsewhere is `-ERR not-owner`. This makes
  duplicate-ack and stolen-lease bugs observable without a separate
  receipt-handle concept, and it is what the concurrency stage leans on.
- **In-flight recovery is explicit**: on restart, leased-but-unacked jobs
  return to the queue with attempts preserved (the next lease reports
  attempts+1), acked jobs never return. This is the queue analogue of the
  redis AOF contract and the sharpest part of the durability ticket.
- **Dead letters are a queue, reads are inspections**: after 3 failed
  attempts a job moves to `<queue>.dead`; leasing from `.dead` does not
  increment attempts (the reported count is the failed-delivery count).
  Redrive (`REDRIVE <queue> <id>`) is the operator's resurrection path and
  resets attempts.
- **STATS is per queue and reads are side-effect free**: the counters must
  add up under a known workload (`enqueued/acked/nacked/inflight/
  available/dead`), which catches bookkeeping drift that behavioral stages
  would miss.
- **The hardening ticket mirrors the neighbours**: 32KiB payloads rejected
  against an 8KiB cap, malformed lines error without crashing, a stalled
  partial line is reclaimed within ~12s, all under a 128MB cap.
- **Campaign-first**: unlike redis/proxy/http there was no single-shot
  task to preserve, so the 9-stage suite is both the single-shot board and
  the campaign acceptance; `queue_stages` is the acceptance list and the
  validator range is 1..=9.
- **Mock-first rigor**: the tests' mock broker implements the full lease
  state machine, and eight injected defects each prove the stage that is
  supposed to catch them does, with a naming error message. The live
  proof (a reference broker through the real pipeline, including the two
  restart halves) is the next step (TODO_CAMPAIGNS Slice K6).
- Live proof (2026-10-15): the reference broker passed the full queue
  ladder through the real pipeline (acceptance [1..9]; all 9 stages PASS,
  ~20s), including the two restart halves. The proof immediately found a
  verifier defect: the durability *prepare* leased jobs assuming FIFO
  would hand it the job it had just enqueued, but a correct FIFO broker
  returns the earlier waiting job — the prepare now settles each state
  (ack -> dead -> in-flight -> waiting) before the next enqueue, and a
  mock test exercises both halves.
- First model cell (2026-10-15): ling-3.1-flash solved the complete queue
  ladder — reached 8, 9/9 tickets, zero regressions, zero repairs,
  $0.2412 (tickets/$ 37.3), including the destructive durability ticket on
  the first attempt. The benchmark's first complete survival curve; the
  queue ladder is materially easier for this model than redis/proxy
  (where it walls at t4), which is the per-app spread the portfolio
  exists to measure.

## 17. sdb-http: the file-server campaign (2026-10-15.4)

The final portfolio app (DECISIONS #11 order), ported the same way as
sdb-edge: task `http`, eight tickets (0-7), stages 1-10, RULES
`2026-10-15.4`. Design choices:

- **The single-shot board is frozen**: the existing 5-stage http suite is
  the base board; stages 6-10 (ranges, validators, compression, upload
  limits, hardening) run **only** when a campaign ticket accepts them, so
  no existing http history moves.
- **Depth is the HTTP semantics a production file server must have**:
  `Range`/`Content-Range` incl. suffix/open/416, `ETag` +
  `Last-Modified` with strict conditional semantics (stale validators
  never 304, rewritten content changes the ETag), gzip negotiation with
  real decoding (flate2) and a size check, chunked uploads and
  `Expect: 100-continue` without deadlock.
- **Limits run under a real cap**: the suite declares a 128MiB body and
  the pipeline restarts the candidate under a 128MB container cap for
  stages 9-10, so "reject at the head" is enforced by physics, not by a
  timeout. The contract advertises a 16MiB cap.
- **Hardening mirrors the neighbouring ladders**: traversal in raw,
  URL-encoded and double-encoded spellings (must never leak), 32KiB heads
  refused, malformed request lines 400, slow-loris reclaimed <=12s, all
  with normal traffic flowing.
- **Mock rigor**: the tests' mock file server implements ranges,
  validators with real date comparisons, gzip, chunked/continue uploads
  and the guards; ten injected defects each prove the intended stage
  catches them. The live proof (reference file server through the real
  pipeline) is the next step (Slice L5).
- Live proof (2026-10-15): the reference file server passed the full
  sdb-http ladder through the real pipeline (acceptance [1..10]; all 10
  stages PASS in ~56s), including the 128MB-capped restart for the
  upload-limit and hardening stages. Two findings: the reference initially
  missed the single-shot contract's `Content-Type: text/plain` (the
  verifier caught the fixture, not a harness bug), and the hardening
  stage's garbage-line check was widened to accept any 4xx or a clean
  close (RULES `2026-10-15.5`) so a correct 405/501 is not failed.
- First model cell (2026-10-15): ling-3.1-flash reached 6 on sdb-http
  (seven tickets first try, $0.1560, tickets/$ 44.9); the hardening ticket
  failed by one stage — the initial 405-for-garbage failure was a stale
  binary (RULES 2026-10-15.5 accepts any 4xx), and the model's repair then
  broke the 8KiB head cap (200 for a 32KiB header block). Launch hygiene
  note: rebuild the release binary after any grading change before
  launching cells (two cells have now lost verdicts to a stale binary).

## 18. Operator decisions on bench noise: proxy prompt clarity + readiness grace (2026-10-15.6)

Both changes are grading/spec semantics, hence a RULES bump (`2026-10-15.6`):

- **Egress-proxy prompt clarification** (proxy task prompt + sdb-edge
  genesis prompt): the candidate container sets
  `http_proxy`/`https_proxy`, so `curl` and similar tools may route
  through an egress proxy and fail on internal hostnames (`upstreamN`).
  The prompts now say to pass `--noproxy '*'` when probing and that the
  server must dial upstreams with raw sockets and ignore those env vars.
  Rationale: one model burned ~5 turns on this, which measures tool
  environment archaeology, not proxy-building skill.
- **Readiness grace** (proxy + http tasks): the pipeline's port gate is a
  TCP accept, so a candidate that binds early but serves late (slow
  startup self-test) could eat the verifier's single first request and be
  failed for an availability quirk unrelated to its implementation. After
  the port accepts, the pipeline now probes `GET /` for up to 20s and
  logs either "answered a readiness probe" or a warning before grading.
  Bounded: a genuinely dead or wedged server is still graded as-is (the
  verifier fails it), the harness just gives slow starters a fair window.
  A test pins the probe's three cases (serving / closed /
  accepts-but-silent-must-timeout).
- Remaining bench work (not in this change): the TLS ticket and the proxy
  throughput ticket (baseline gate) are their own waves; CI re-enable
  needs the GitHub-side Actions toggle (the workflow + 80% gate are in the
  repo); a coverage-margin wave is available on the biggest residuals.

## 19. sdb-sql accepted; reference isolation becomes repo-wide (2026-10-15)

The operator drafted `docs/PROPOSAL-sdb-sql.md` (one SQL-database
campaign, 21 tickets in 7 tiers, differential oracle against bundled
SQLite, lite variants, data-migration upgrade checks) and directed
"fix issues, document, build". This supersedes DECISIONS #11's four-app
portfolio and the single-shot boards once sdb-sql lands; the old specs,
grids and boards stay as archived history (retirement is phased, Q6).

Pre-build review resolutions are folded into the proposal (section
"Review resolutions (2026-10-15, pre-build)"): coverage gating only where
the harness computes it, pinned STATS semantics, a deterministic 5s-cancel
query, an explicit oracle discard table + per-stage comparable-check
floors + generator profile-coverage assertions, a pinned error-class
mapping, `reached` defined as highest stage passed, wall/disk guards, a
pinned `psql` client container, the rollup/portal shape, rollback-aware
prompts, and full rollback scope.

**Shipped with this entry (repo-wide fix)**: reference containers are now
detached from the run network for every verification window
(`detach_references`/`reattach_references`, wired around all
`run_verification` calls, including repair rounds) so no candidate can
proxy to `ref-*` and fake stages; the agent and the bench keep them. A
live docker test pins resolve → unreachable → resolve.

## 20. The sdb-sql rules freeze at `2026-10-19.41` (2026-10-26)

**Frozen:**

- `RULES_VERSION` `2026-10-19.41`, deployed and shown in `/api/status`
  (rounds 29-30).
- The run stamp `fingerprint()` (`src/report/rules.rs`) over the inputs
  in `src/report/graded-files.txt`.
- The graded paths in `scripts/graded-paths.txt`, which key the gate's
  scope and the flake record.

**Bump to `2026-10-19.42`** (round 36, 2026-10-26, the first bump after
the freeze, under the rules below):

- Each run records the sandbox image ID, and a career phase chains only
  onto a phase with the same image (`docs/rounds/36.md`, D1 a).
- `update_sandbox_image` passes the host's UID and GID to the image
  build.
- An empty stage-4 sentinel dataset retries the next seed (up to 16). A
  seed that built before keeps its exact dataset.
- Careers restart at phase 1. No career on `.41` was published.
- The 20-pass flake bar on this content runs after round 37.

**Evidence:**

- **The first flake bar**, on `5ebad6e`: 249 of 250 runs passed. The one
  failure was a stage-18 `infra_error` with no log. It didn't come back
  in 20 repro runs. Round 31 makes a failure keep its full log.
- **The second bar**, on `7f7e15b` (rounds 30 and 31): every one of the
  25 proofs passed 20/20, 500 runs in 16.6 h. Record
  `flake-50f1d60f0002.txt`. The rounds after it change no graded path.
- **CI:** GitHub run `40294023406` on `4d037c7` was green, after
  rounds 29-35 (`docs/rounds/29.md`, "Fifth run"):
  - 1044 passed and 0 failed.
  - Line coverage of the active code was 83.23 %, against the ratchet
    of 83.
  - The ratchet was 84 over all code. Round 35 excluded the 8 retired
    verifiers (`src/verifier/{redis,http,proxy,pdf,wal,queue,binproto,pubsub}.rs`)
    and measured again.
  - CI skips two tests that need the bench host: the `pdf-ref` image,
    and the upstream pool's readiness.

**Operator decisions** (2026-10-26, `docs/rounds/34.md`):

- **Bumps.** A rules bump needs its own round and the operator's
  go-ahead. Its `src/report/rules.rs` entry gives the score impact, and
  careers restart at phase 1. Published results name their version.
- **Graded-path changes without a bump.** These need the full gate and
  a new 20-pass flake bar before the next published cell.
- **CI first.** The freeze waited for a green GitHub run.

**Known gaps at the freeze** (each with the round that takes it):

- **The sandbox image isn't stamped.**
  - `Dockerfile.sandbox` installs Rust `stable` and unpinned apt
    packages, so a rebuild can change the candidate's environment under
    the same stamp (`docs/rounds/32.md`, "Out of scope").
  - Taken by the first round after the freeze: stamp the image ID at run
    time. **Done in round 36 (`.42`).**
- **Real cells assume the host user is UID 1000**, the image's
  `ubuntu`. CI gets around it with a build argument (round 33); the bench
  doesn't. Taken in the image-stamp round. **Done in round 36.**
- **The stage-18 `infra_error`:** 1 failure in 40 stage-18 runs (770
  proof runs in all), cause unknown. If it happens again, the run keeps
  its log (round 31).
- **Two tests share host port 15380.**
  - The mock Redis flow test (worker 90) starts its Redis reference on
    `worker_port(6380, 90)` (`src/pipeline.rs:4890`).
  - The SQL stage-6 proof (worker 99) gives its candidate
    `worker_port(5480, 99)`.
  - Both run in parallel in the gates and in CI, so either can fail with
    "port is already allocated". It happened once, in round 34's first
    fast gate. The flake bar runs the SQL proofs one at a time, so it
    can't hit this.
  - Taken in round 37 (moved from the image-stamp round), with a test
    that no two tests share a host port. **Done in round 37.**
- **The stage-4 dataset faults for about 1 seed in 5,000.**
  - `sentinel::build` (`src/verifier/sql/sentinel.rs:114`) returns an
    error when a seed's 40-step script leaves no writes or no ordered
    reads.
  - The persistence scenario reports that as a verifier fault
    (`src/verifier/sql/scenarios.rs:86`), and the run ends as
    `infra_error` (`src/verifier/sql/driver.rs:338`). It is never a
    candidate failure.
  - A scratch scan found 4 bad seeds in 20,000. It hit round 34's fast
    gate once, in the stage-10 proof.
  - Taken in the image-stamp round, with the rules bump that round needs:
    move to the next seed until the dataset isn't empty. That changes
    only the seeds that fault today. **Done in round 36 (`.42`).**
- **Small findings**, for a later round:
  - R30-2: the literal line break in `assert_logged`.
  - R31-2: the `.expect` on `BenchmarkPipeline::execute` prints no log.
  - The six clippy lints under Rust 1.99 (`docs/rounds/29.md`, run 1).
    The 1.92.0 pin holds them off.
  - `scripts/flake-bar.sh`'s header still names the record
    `<commit>.flake.txt`. It is `flake-<key>.txt`.
- **CI skips two tests** (round 35):
  - `live_test_reference_pdf_starts_dual_attached` needs a locally
    built image.
  - `test_pipeline_eval_only_proxy_full_ladder_live` fails because the
    nginx upstream pool is counted as ready before it serves.
  - Taken in round 37 (moved from the image-stamp round): a readiness
    probe for the pool, and a pdf test that skips itself when the image
    is missing. That round removes the skips and raises the ratchet.
    **Done in round 37:** CI runs both. The ratchet stays 83 (measured
    83.56 %, rounded down).
- **The retired campaigns' code** (verifiers, `tasks/`, `campaigns/`) is
  still compiled, only so that old rows stay readable (#19). Deleting it
  touches graded paths, so it's its own round after the freeze.

## 21. Dollars bind; wall time is a guard (2026-10-22)

The benchmark answers "what does a dollar buy" (round 23):

- **The cap.** `CELL_BUDGET_USD` is $0.99 per phase
  (`src/scoring.rs:141`), keeping the "Under-$1" identity.
- **The budget counts the API bill only**, at list price. The compute
  floor is reported, not budgeted.
- **Turn limits are runaway guards.** Money, not turns, ends a session.
- **Wall time is a guard.** `CELL_WALL_MIN` is 480, about 8 h per phase
  (`src/scoring.rs:174`).
- **Bumps.** Rules bumps were free while sdb-sql was in development,
  until #20.

## 22. Base rates, said on the page; all dev before the long tests (2026-10-30)

- **Q8 (a).** The snapshot keeps pricing every call at the model's base
  rate, with no rules bump. The results page says so and names each grid
  model's overrides (Haiku 5.5: 5x the prompt rate above 100k prompt
  tokens; gpt-6-luna: 2x above 272k; deepseek-v4.1-flash-1017: 2x in
  weekday peak hours). The text goes in round 51.
- **All development first.** The 20-pass bar, the load bar, the perf
  baseline and the calibration career run only after every planned
  round has merged (operator: "again i want to have all dev done before
  long tests"). A graded change after a bar would need a new one. The
  plan, all before the long tests: 43 (now), 50 (alongside 43), 47
  (after 43), 51, and 52 (round 40 folds into it). Findings R41-3,
  R41-4 and R42-4 close: AGENTS.md already asks for one item per commit
  and for Spec questions first.
- **The order after development** (operator, 2026-10-30, "smoke yes"):
  1. every planned round merged;
  2. the deploy;
  3. the perf baseline (round 49, "After the merge");
  4. one smoke phase-1 cell in 2 lanes with the test model, under
     $0.50 each, not publishable;
  5. fixes for anything 3 or 4 finds;
  6. a push, so CI runs (round 43 F4);
  7. the 20-pass bar and the load bar;
  8. the calibration career;
  9. the grid.

## 23. Rounds 53 and 54 before the long tests; push after merges (2026-10-31)

- **Round 53** (two cells at once) is a #22 step-5 fix: the 2-lane smoke
  refused lane 1 on the one `runs/.campaign.lock` (`53.md`, Why). Lane 1
  was skipped (operator: "skip it"); the 2-lane smoke runs again after
  53 merges and deploys.
- **Round 54** (rehearsal cells, seen-failing records, git hooks, the
  citation check) opens once round 53 has merged, and merges **before**
  the bar (operator, 2026-10-31: "1 yes, 2 before"). The planned rounds
  in #22's sense are now 53 and 54.
- **Push:** `master` and the round tags went to `origin` on 2026-10-31
  (197 commits; the secret scan's 15 hits were fixtures, none of the
  `.env` values). From now on the reviewer pushes after each merge,
  after the scan (operator: "push").
- **AGENTS.md trimmed to rules** (operator: "trim"); the history it
  carried is kept below.

## 24. The bar converges: test code out of the key, one rerun, detached jobs, the `--ready` gate (2026-11-02)

- **Why:** the last bar that passed was `flake-9c90cfcf4b7b.txt`
  (2026-10-27). Four bars started after it and none finished:
  - test-only rounds moved the key and restarted 17-h bars (round 59);
  - one failure in 560 runs failed a bar (rounds 58 and 59);
  - the 2026-11-02 bar died with the opencode service (`59.md`, "After
    the merge").

  The full gate repeated one bar pass before every merge (about 50 min).
  Source: the reviewer's process review, 2026-11-02.
- **D1 = a** (operator, "a a yes"): a failed proof reruns once; a cured
  failure is allowed once per proof and twice per bar.
- **D2 = a:** long jobs run as systemd user units through
  `scripts/detach.sh`. Linger was enabled for `ubuntu` on 2026-11-02
  (operator's command).
- **D3 = yes:** no bar on round 60's key; one bar after round 61.
- **D4** (operator, "add it to current draft"): a `ready` commit that
  changes a graded path runs `gate.sh --ready`, not the full gate. The
  full gate stays for rules bumps and on the reviewer's request.
- **Test files** (`tests.rs`, apart from `src/pipeline/tests.rs`, the
  proofs) are outside the flake key, the gate scope and the rules
  fingerprint. They can't change a grade: they aren't in the release
  binary, and a test checks that every one is declared under
  `#[cfg(test)]`. The fingerprint moved once, to `…+8344e803…`; nothing
  published carried the old value.

## 25. The implementer gets an advisor; the grid runs omp only (2026-11-04)

- **The advisor** (operator, 2026-11-04: "how we can use advisor for
  implementer").
  - The implementer runs `opencode-go/deepseek-v4.1-flash#max`. The
    `@pfoundation/ocadvisor` plugin gives it an `advisor` tool backed by
    `claude-agent/opus#high`, at the checkpoints in AGENTS.md ("The
    advisor").
  - It is capped at 200k transcript characters and 600 s: implementer
    sessions reach about 740k tokens.
  - Its value is in catching blockers before a long gate. Round 61's
    five early blockers each cost a gate or a review cycle.
  - **Independence:** the advisor and the reviewer are the same model
    family. The record in the implementer notes is how the reviewer sees
    where the advice shaped the code.
- **Where it is configured:** the repo's `opencode.json` and
  `.opencode/`, not `~/.config/opencode`. The opencode candidate harness
  mounts the host's `~/.config/opencode` and `~/.local/share/opencode`
  into the sandbox (`src/sandbox/opencode.rs`, `host_opencode_dirs`). A
  global plugin would reach the candidate, and the mounted database holds
  every opencode session, including the implementer's and the
  reviewer's.
- **The grid runs `omp` only** (operator: "lets use only omp for grid").
  `sql-cell.sh` defaults to `omp`. The opencode candidate harness is not
  used for graded cells until a round gives it a per-run config and data
  dir with auth only. That round changes `src/sandbox`, so it needs a bar.

## 26. The bar guards the grader, not every graded file (2026-11-08)

- **Now (operator, "now 2"):** the bar on `22b02ab0b9b9` (round 67) is
  waived. No grader code changed since `flake-589e9fd33cd2.txt` passed.
  The waiver is a labelled record, not a bar run (`67.md`, "After the
  merge").
- **Future (operator, "future 3"):** a 20-pass bar is required only when
  **grading** changes. That covers `src/verifier`, `campaigns`, `tasks`,
  `src/prompts`, `extensions`, and the grading path of
  `src/pipeline.rs`. Pricing, harness plumbing, recording and display
  changes need the `--ready` gate and a $0 rehearsal on the exact
  commit. **Encoded in round 68** (merged 2026-11-09): the bar record is
  keyed by the grader key (`flake-bar.sh --grader-key`); today's grader
  content (`2aa33e35372b`) carries a labelled migration waiver pointing
  to the last real bar (`flake-589e9fd33cd2.txt`).
- **Why:** the bar's live proofs grade the reference server; they never
  call a provider, read a price or render a page. A change outside the
  grader re-runs 7 h of proofs whose behaviour it can't affect (rounds 65
  and 67).

## 27. The advisor is back, on Gemini 4 Argon via OpenCode Go (2026-11-08)

- **Operator:** turn the advisor back on (it was off since R66-2 "c"),
  on OpenCode Go, which has no Sonnet 5.5.
- **The test:** a blind review of round 69. Each candidate got the spec
  as opened, the code diff and the real exported board, with no hint of
  the reviewer's findings. Both models found the repeated rehearsal
  footnote (R69-2) and several real faults the reviewer's own review had
  missed (`69.md`, "After the merge").
  - **Gemini 4 Argon (high):** 11 findings in 343 s. It also found the
    root cause of the phone name wrap (R69-3), the weakened `r65_f8`
    test, the career table without headers, and "What it measured" not
    in two columns. It over-rates severity: 7 of its 11 findings are
    called blockers.
  - **Kimi K3.1 Pro (high):** 12 findings in 597 s, terser and precise:
    the sticky header that can't stick, the nav anchors under the sticky
    bar, the split rank/share assertions. It missed R69-3.
- **Chosen:** Gemini, for coverage and speed. Its severity labels are
  advice; the round file decides.
- **The connection** (round 70, R70-1): the plugin's first calls failed
  in about 50 ms with `No opencode-go connection configured`. OpenCode
  has separate `opencode` and `opencode-go` integrations; the Go plan's
  calls had been using the Console credential through a fallback, so
  no `opencode-go` connection existed for the plugin's check
  (`@pfoundation/ocadvisor` 26.9.4, `dist/ocAdvisor.js:1130`). The fix
  (operator: "find the way how to use opencode go"): the Console key
  imported once more as an `OpenCode Go` credential, through `opencode
  auth export | ... | opencode auth import` on stdin (never printed). Go
  calls (deepseek, gemini) and an advisor call succeed with it.

## 28. The grid ends at 7 models; hy4 waits for an omp upgrade (2026-11-09)

- **Mimo-pro was stopped** (operator, "stop mimo"): 2-5 min a turn and
  two of three phase 1 runs spent ticket 0's budget probing the
  reference server; a full grid would take 1-1.5 days. Its runs are
  hidden, not ranked.
- **Hy4 can't run on this harness:** the sandbox's omp 18.8.0 resolves
  `tencent/hy4` to `tencent/hy4-preview` (another model, 2× the price).
  The host's omp 18.11.1 resolves it correctly.
- **Decision (operator: "1"):** skip hy4. Upgrading the sandbox's omp
  changes the agent the candidate runs, so hy4 alone would not be
  comparable with the 7 ranked models. The next grid upgrades omp under
  a new rules version and reruns every model.
- **Check for every new model:** before a grid, send one call through
  the sandbox's omp (not the host's) and confirm OpenRouter served the
  exact model id and pinned provider.

## 29. Minimax's result withdrawn: a provider fault (2026-11-09)

- **Found** (operator: "check minimax result, it seems very weak"):
  minimax's rerun, pinned to `gmicloud/fp8` in round 67, lost 8-76 % of
  its turns to malformed tool calls from GMICloud ("Upstream tool call
  has missing required arguments"), about 1,100 dropped commands. Its
  first, unpinned attempt had 0 %; every other model 0-0.1 %. Its
  11.4 / 76 measured the provider, not the model.
- **The reviewer's miss:** round 67's pin check proved price and routing
  ("reply ok"), never a tool call, which is what the agent depends on.
- **Decided (operator, "yes to all"):**
  1. minimax's 12 rerun phases are hidden; the board shows 6 models and
     a new bundle replaces the public one;
  2. minimax reruns on its maker's endpoint `minimax`; glm-5.3-flash is
     pinned to `z-ai/fp8`, not GMICloud (round 73);
  3. round 68: the pre-grid model check makes a tool-call round trip
     (F3), and a phase with provider tool-call errors over 2 % of turns
     is a provider fault, hidden and holding the grid (F5).
- **Review of every other published run** (operator: "review all other
  runs"): no other model had provider tool-call errors, rate limits or
  server errors (the "429"/"5xx" hits were line numbers in tool output).
  One harness issue affects all models: the reference server
  (`ref-sql`) refuses connections for short spells during agent
  sessions: 19-27 % of the OpenAI models' reference queries, 1-4 % of
  the others'. Grading uses its own reference, so scores aren't
  directly affected, but the agents lose their ground truth for a while.
  To be investigated (see `TODO_CAMPAIGNS.md`).

## 30. Rules `2026-11-09.46`: every model reruns (2026-11-09)

- **Why** (round 74, R74-1 → operator "1"): every `.45` phase was told
  the reference server's port as its lane's port; the OpenAI models lost
  the reference on 19-27 % of their queries, the others on 1-4 %. The
  fix changes what the candidate sees, so the rules version moved
  (round 75, merged `0404736`), together with omp pinned at 18.18.3 (it
  resolves hy4; DECISIONS #28), the prompt renderer and the sandbox
  graded, and the stage-18 connection-cap race fixed.
- **The boards:** `.45` stays published with a known-issue line; `.46`
  starts empty and is published only with at least 3 complete models.
  Every model reruns on `.46`: the 6 ranked, minimax on its maker's
  endpoint, glm-5.3-flash, ling-3.1-flash, hy4.
- **Peak prices** (R75-1 → "1"): the cap is computed from each model's
  snapshot row, which can't express a time-of-day price; minimax and
  deepseek run only off-peak.

## 31. The `.47` harness is opencode (2026-11-13)

- **Why** (operator, 2026-11-13: "A", after the reviewer's report):
  the harness comparison (round 79 made opencode safe to compare) ran
  phase 1 once per harness on `baidu/ernie-5.5-flash-preview:free`
  (operator, 2026-11-11: a free model instead of deepseek), each with
  the same 900-request cap on a fresh daily free-model quota, as smoke
  cells that are never published:

  | Phase 1 | omp | opencode |
  |---|---|---|
  | Points | 8.8 / 10 | 10.0 / 10 |
  | Stages first try | 6 of 7 (stage 5 hit 200 turns, lite retry 0.8 of 2) | 7 of 7 |
  | Free-model requests | 848 | 431 |
  | Wall | 90 min | 59 min |
  | Tool errors, rate-limited, empty | 0, 1, 2 | 0, 0, 2 |

  Runs (in the comparison worktree, not in `runs/`):
  `campaign_sdb-sql_openrouter_baidu_ernie-5.5-flash-preview_free_20261112_053122_w1`
  (omp) and `..._20261113_000204_w1` (opencode). They ran from a local
  branch, `cmp-ernie`, that differs from master `14755b0` only by the
  model's $0 price row (pin `baidu`); it is never pushed.
- **The limits, stated with the choice:** one phase 1 per harness, one
  free model, about 19 hours apart; both wrote Python, and `.47` is Go
  only; the two harnesses count turns differently (opencode counts
  steps), so requests and wall time are the fair measures. The reviewer
  offered a confirming phase 2 pair at $0; the operator chose to decide
  now.
- **What follows:** the `.47` round makes opencode the graded harness
  (with round 79's carried items: titles from the career model, the
  effort variants checked, R79-10..17), together with the one-language
  sandbox (Go when this was written; **Rust** since the operator's
  2026-11-13 change, round 81). The bar, the model checks and a $0 rehearsal run on it before
  any `.47` cell.

## 32. Base-rate scoring stays for `.47`; the board shows the real bill (2026-11-15)

- **Why** (operator, 2026-11-15: "keep as it is and state real spending
  + explanation"): on `.47` haiku's 12 phases scored $4.58 at base rates
  (#22) while the key was billed $11.16 for them (2.4x; the key's spend
  at haiku's first campaign, $91.0495, against deepseek's first,
  $102.2086, with no other paid run between). Anthropic bills haiku 5x
  the prompt rate above 100k prompt tokens per request, and opencode
  resends the whole conversation each call. Deepseek, off-peak, bills
  about 1x.
- **Kept:** #22, scoring and the $0.99 cap at each model's base rates,
  for every `.47` career. No rules bump; haiku is not rerun.
- **Added:** the board and the results page show each model's real
  OpenRouter bill next to its scored cost, with one plain explanation
  (the base-rate rule and the model's surcharges). Round 85.

## 33. Rules `.48`: a ticket's turns and time scale with its budget (2026-11-15)

- **Why** (operator, 2026-11-15: "bump", after the reviewer's analysis of
  the 24 `.47` phases): a ticket's 200 turns and 120 minutes don't grow
  with its share of the $0.99. For ordinary tickets the dollar and the
  turns bind together, but a catch-up ticket can hold most of the phase's
  money: deepseek's career 0, phase 4 catch-up stopped at 200 turns with
  $0.82 of $0.97 unspent, and the phase scored 0. Deepseek hit 200 turns
  6 times (5 stages passed anyway); haiku never did.
- **Change:** 300 turns (operator, "300": 1,500 per dollar, so the dollar
  binds even for deepseek) and 120 minutes per $0.20 of the ticket's budget,
  never below the stage's own limits, inside the phase's 480-minute wall
  (round 86). The dollar is the binding limit; turns and time stay loop
  guards.
- **Impact:** every `.47` result (haiku, deepseek, mimo-flash's stopped
  first phase) is void and unpublished; the `.48` board starts empty;
  the rerun restarts at haiku. #32 (base-rate scoring, the real bill
  shown) carries over to `.48`.

## 34. Rules `.49`: coverage on a fresh build; the bill counts every attempt (2026-11-17)

- **Why** (operator, 2026-11-17: "88", after the reviewer's analysis of
  the `.48` haiku grid): ticket 15's coverage measurement failed ("no
  source lines under src/") while every test passed. The cause (found by
  the implementer, round 88 spec question 1): `llvm-cov export` read only
  the first test binary, so the reading depended on cargo's binary order.
  The measurement also built in the candidate's own `target/`, which a
  stale or planted build could steer. It cost up to ~25
  phase-4 points across the three careers. Separately, a stage recorded
  only its last round's bill ($7.02 recorded against $13.19 from the key).
- **Change** (round 88): coverage merges every test binary and builds in
  a fresh target directory outside the workspace; every session's calls reach the bill.
- **Impact:** the `.48` haiku careers (median 60.4; real bill $13.19) are
  void and unpublished; the rerun restarts at haiku. #32 and #33 carry
  over.

## 35. The advisor moves to Qwen4 Max via OpenCode Go (2026-11-17)

- **Operator** (2026-11-17): "check opencode models and try to pick a
  better model for the opencode advisor".
- **The test** (reviewer, `/tmp/advtest`): six OpenCode Go models at
  `high`, each given two real bugs from recent rounds as a cold review,
  with no hint of the answer:
  - **P1, the coverage measurement** as it stood at `round-88-open`
    (`src/pipeline.rs:491-564`): the real fault is that `llvm-cov
    export` reads only the first test binary passed positionally (round
    88's root cause, which the reviewer itself had first misread).
  - **P2, the billing proxy** as merged in round 85
    (`extensions/egress_proxy.py`): the real fault is that it buffers the
    whole response, so opencode's 5-minute header wait expires on long
    generations, and each abandoned call is billed again on retry
    (round 87).
- **Results:**

  | Model | P1 positional binaries | P2 buffering | P2 retry double-bill | Time P1 / P2 | Price in/out |
  |---|---|---|---|---|---|
  | Qwen4 Max | #1 | #1 | yes | 256 s / 170 s | $1.5/4.5 |
  | Gemini 4 Argon | #1 | #1 | yes | 587 s / 150 s (one 429 retry) | $2/10 |
  | GLM-5.3 | #1 (ran a demo) | #1 | yes | 491 s / 254 s | $1.4/4.4 |
  | Grok 4.7 | #1 | #1 | yes | 728 s / 896 s | $2/6 |
  | Kimi K3.1 Pro | partial (`data[0]`) | #1 | yes | 148 s / 164 s | $2/10 |
  | DeepSeek V4 Pro | missed; a false #1 | #1 | no | 392 s / 207 s | $0.66/1.98 |
- **Chosen:** Qwen4 Max, high: the same findings as Gemini on both
  probes, about twice as fast on the hard one, shorter answers, and less
  than half the output price on the shared Go plan. Gemini's capacity
  429 during the test is a reliability point too. Qwen4 Max was released
  on 2026-11-16, so the reviewer watches its first rounds' consultations.
- **Smoke:** an `advisor` call from an opencode session in the repo
  answered "OK — Qwen4 Max (`opencode-go/qwen4-max`)".
- **Not graded:** `opencode.json` and `.opencode/` are outside the graded
  key (`377c4225eda3` before and after).

## 36. Stop and fix: the code audit's grader and money bugs, rules `.50` (2026-11-17)

- **Why** (operator, 2026-11-17: "analyze code and try to find good, bad
  and ugly, I want to avoid more costly problems during runs", then
  "stop and fix also add more tests"): a read-only audit of the grader,
  the harness, the budget logic and the grid scripts found grader bugs
  with run evidence: the stage-5 torn tail cut 256 bytes whatever the
  victim commit wrote, failing correct compact logs (35 rounds, 23
  campaigns, all three `.48` haiku careers); stage 5/6/11 scenarios used
  ticket-2 syntax outside their needs (18 rounds, 7 campaigns); model
  prose could trip the billing fault; ticket 15's revert ran a stale
  binary. On the money side: killed phases at $0 in the ledger, the real
  bill never reaching the grid, fault reruns of phases 2-4 refused, the
  call in flight at a session's end never counted, a stale rehearsal
  ledger able to write a PASS.
- **Change:** the armed `.49` bar and deepseek career stopped (nothing
  paid ran on `.49`); round 89 (rules `.50`, grader, with regression
  tests and two class-wide live proofs; plus, operator "cap catchup":
  a catch-up takes only its tier's share of the phase, and tickets a
  phase never reached carry to later phases) and round 90 (money and grid,
  plumbing), then one bar.
- **Impact:** `.50` careers start at phase 1; the stage-5 results of
  every earlier run are suspect (none is published under `.48`/`.49`).

## 37. A faster bar that also catches wrong grades (2026-11-18)

- **Operator** (2026-11-18): "is there any possibility to make this bar
  optimized and faster and effective?", then "91".
- **Change** (round 91): the stage-20 lite proof stops re-grading the
  whole ladder; a proof runs 20 times only when the change since the
  last passing bar maps to it (`scripts/proof-map.txt`), 5 times
  otherwise, and every proof 20 times after a change to a path every
  proof depends on; correctness-only proofs run up to 3 at a time,
  timing proofs alone; negative proofs (broken fixtures must fail) and a
  replay of real candidate workspaces with expected verdicts, 3 runs
  each.
- **This amends #26** (every grader change ran every proof 20 times).
  **Why:** a narrow change re-ran 8 hours of proofs it could not affect,
  and 20 reference passes measure flakiness, not correctness: the
  coverage, proxy, torn-tail and ticket-2 bugs (rounds 87-89) passed
  every bar.

## 38. Rounds 92 and 93: the audit's leftovers, rules `.51` (2026-11-19)

- **Operator** (2026-11-19): "open 92 93".
- **Round 92** (rules `.51`): the stage-5 retry cut bounded by its own
  victim (R89-2); ticket 15 needs one conclusive revert (R89-1);
  coverage counts the server binaries tests spawn; scratch copies never
  follow symlinks or FIFOs; a restart failure after a scenario is named
  by the scenario and charged to the store's restart.
- **Round 93** (no bump): the peak wait matches `openrouter/` model names
  (G0; deepseek `.50` careers 1-2 phase 4 billed 2x, about $1.10); the
  grid checks a finished phase before the next (the checker's race);
  one deadline per ticket; spend survives a crash; zero budget refused;
  per-ledger grid state.
- **Impact:** the `.50` deepseek careers (median 74.8) stay valid under
  `.50`; `.51` careers restart at phase 1.

## 39. Models are data (2026-11-19)

- **Operator** (2026-11-19, on adding `tencent/hy4-flash`): "I need to be
  able to add models in future, why is it graded?", then "94 models as
  data".
- **Why:** the price table was compiled into the binary and part of the
  full key, so adding any model forced a rebuild and a rehearsal and
  blocked running grids, although only the new model's row was new.
- **Change** (round 94): a run-time model registry outside the global
  key; each cell records its row and hash, a career refuses a changed
  row, and the model check is tied to the row hash;
  `scripts/add-model.sh` writes a row from OpenRouter's endpoints at the
  base price. Adding a model needs the script, the model check and the
  operator's word, not a round; changing an existing model's row is a
  reviewed change.

## 40. One store loss can't poison a career, rules `.52` (2026-11-21)

- **Why:** mimo `.51` career 0 scored 10/10 and 12/12, then 4/22 and
  0/32: its store lost the earlier sentinel tables during ticket 11's
  verification (the transaction kill test runs on the real store; the
  model's recovery discarded data), the rollback snapshot was taken after
  the damage, and every later ticket failed `broke ticket 4`. Operator,
  2026-11-21: "95".
- **Change** (round 95): the transaction kill test on a scratch copy;
  the rollback snapshot only from a verified store; a store loss charged
  to the check that caused it, in the same ticket; the mimo case in the
  replay set.
- **Impact:** mimo `.51` career 0 is void (careers 1 and 2 never
  started); `.52` careers start at phase 1; deepseek `.50` stands as
  `.50`.

## 41. A messy rehearsal and a free canary before paid runs (2026-11-21)

- **Why** (operator, 2026-11-21: "analyze why we are still having these
  bugs in real tests, how to avoid them sooner?", then "96"): nine bugs
  since round 85 surfaced in paid runs or post-hoc audits. Every proof
  and rehearsal graded one perfect reference server behind a friendly
  stub, and the rehearsal never failed a ticket, so rollbacks, store
  snapshots, catch-ups and chaining after a failure were never exercised.
- **Change** (round 96): flawed candidates (lossy recovery, compact log,
  no ticket 2, weak tests, real replays) run whole careers in the `$0`
  rehearsal against written expectations; a chaos stub (slow streams,
  429s, empty answers, trigger words, calls open at a session's end);
  the rehearsal on the real entry points with real model names and a
  fake clock; and a free-model canary phase required before a paid grid
  on a new rules version.
- **Added 2026-11-22** (operator: "add R95-2 R95-3 to 96"): the zoo
  gains a lossy-flush candidate (a SIGTERM handler that drops the last
  committed rows; R95-2) and a sentinel-write-failure candidate (R95-3).
  Their expectations are the ideal behavior; the fixes are in round 96
  and `RULES_VERSION` becomes `.53`.

### AGENTS.md history (moved here on 2026-10-31)

- "While a cell runs" rules: operator, 2026-10-28.
- "Two rounds at once" (one `cargo test` on the host, the shared lock):
  operator, 2026-10-29, for rounds 45 and 48.
- "A new test must be seen failing": rounds 37 and 44 (tests that could
  never fail, or never pass).
- The rules freeze: declared at `.41` (2026-10-26, #20); round 36 bumped
  it to `.42`; `.44` is current.
- The full gate's length: round 31's record `3acf7ae264fe.txt`, 2367 s
  of tests; the fast gate's: `b898bcb6a83b.fast.txt`, 222 s.
- The flake bar's pace: `31.md`, "After the merge": 20 passes in 16.6 h.
- CI: the sandbox build with the runner's UID/GID (round 33); round 37
  removed round 35's two bench-host skips and added
  `r37_f1_worker_ports_do_not_collide`; round 43 deleted the retired
  verifiers, so coverage measures the whole active tree.

## 42. A model's own low score is never re-run (2026-11-28)

- **Why** (operator, 2026-11-28: "rule, continue mimo c3"): mimo's third
  `.53` career scored 0 on phase 1 (no `Cargo.lock`, its own contract
  miss) and was hidden and re-run (70.0). glm's second career then scored
  0 on phase 2 (its parser failed `WHERE ... and ... Or ...`). Re-running
  only the careers that went badly keeps the good draws and drops the bad
  ones: one re-run moved mimo's median from 23.8 to 68.6.
- **Rule:** a career is re-run only for a harness, grader or provider
  fault (a `provider_fault`, a harness fault, a grader bug shown by
  evidence). A low or zero score the model caused stands. When the guard
  holds on a model-caused 0, the reviewer shows the evidence, the
  operator confirms, the ledger row's stop is marked `ok` (the backup and
  the hidden marker go to `<git-common-dir>/sdb-gates/holds/`), the phase
  is unhidden, and the career continues from that phase.
- **Mimo:** the re-run career (`runs/.grid-v53c-mimo-ledger.tsv`, 70.0)
  is hidden; the original third career continues from its phase 1.

## 43. Free tests and an audit before every paid grid (2026-11-29)

- **Why** (operator, 2026-11-29: "this is happening very often that I
  start the grid and we find more problems", "adopt and open 99–103"):
  `.46`-`.53` cost about $53 of paid phases, and the whole-project review
  found grader bugs in `.53` that a free check would have caught.
- **Change:** `docs/TEST-STRATEGY.md`: contract check, regrade of
  finished careers, fault injection, a four-phase free pilot with seeded
  starts, a verdict audit, one paid pilot career on muse, then the
  line-up. Two clean rounds of the free steps before the pilot. A paid
  grid stops on the first harness finding that can change a score.
- **Parallel careers** (replaces the 2026-11-26 "3 careers in parallel"):
  a model's career 1 runs alone and is audited; then 2-3 in parallel.
- **Rules `.54`** (rounds 99 and 100; one bar after 99-103): ticket 18
  accepts a fast correct join; an undecided ticket 15 reverts to the
  previous accepted tree, and is a fault if that can't build. **Every
  `.53` model is rerun under `.54`, and `.53` is not published.**

## 44. The account key stays (2026-12-02)

Operator, 2026-12-02: "I keep it as it is". Round 102's review (R102-18)
found that every paid cell since at least 2026-11-26 ran with the account
key in the agent's container (no `OPENROUTER_MGMT_KEY` reached the cell,
so no capped run key was minted), and that the old omp harness's shared
`~/.omp` holds the key in 352 files. No leak was found (no workspace file
holds it; only `~/.omp` sessions were searched for reads), but egress
can't be checked. The key is not rotated. Open: capped run keys per cell
(`src/cost/keys.rs`) as the forward fix.
**Update 2026-12-02** (operator: "limited keys per run"; merged `dde0c7b`): every
non-rehearsal cell gets a capped key per ticket (max(2x budget, $2), 24 h,
revoked at the end); without one the ticket is an infra fault, never the
account key. Gate `sdb-gates/aab4170b6f1a.ready.txt` PASS; read-only review,
no blocker. Not yet seen in a real cell: check the first pilot ticket's
`[KEY] minted` line and that the key is revoked.

## 45. The second external review: four rounds before publishing, anti-cheat after the line-up (2026-12-07)

Operator, 2026-12-07, "yes to all" on the reviewer's plan:
- **Round 106 (rules `.56`)** completes the `.55` fixes (the psql check,
  an infra fault ending its ticket, ticket 18's send-side close and limit,
  ticket 15's marked coverage line and hanging suite). No paid cell before
  it merges.
- **Rounds 107-109** (tools, host safety, web UI) run alongside the pilot
  and the line-up; **the GUI deploy waits for round 109**.
- **Round 110** (reporting) before anything is published.
- **Round 111 (rules `.57`, anti-cheat)** after the line-up, so line-up
  careers then rerun under `.57`; until then round 107's audit flags the
  known cheating forms for a manual check.

## 46. The plan for cost and time (2026-12-07)

Operator, 2026-12-07, "yes all" on the reviewer's cost/time plan:
1. **The `.54` free pilot is stopped** (it tested replaced code and held the
   gates to its gaps). Its runs stay as evidence.
2. **Round 108 is trimmed** to what affects paid results (containers, archive
   and FIFO safety, billing in the egress proxy, Docker clean-up); the
   run-key ledger waits.
3. **Muse's career 1 is the pilot and counts**, audited ticket by ticket.
4. **Up to 3 lanes:** the next model's career 1 may run beside the previous
   model's careers 2-3 (AGENTS.md, replaces "one model per go-ahead"). Each
   model still starts on the operator's word; the stop rule halts every lane.
5. **`.57` (round 111) is for the next season;** the `.56` line-up is not
   re-run. Until then round 107's audit flags the known cheating forms for a
   manual check; a career found cheating is disqualified, not the line-up.
Also: after 107 and 108, one check cycle (the bar, then the canary beside
muse's exact replay); rounds 109, 112-114 wait until after the line-up;
round 110 before publishing.
Supersedes: DECISIONS #45's ".57 after the line-up, which then reruns", and
#43's separate muse pilot.

## 47. A slow provider's wall stop is not a score; parking slow models (2026-12-10)

Operator, 2026-12-10 ("4 do not count", "2 park"):
1. **A phase that hits the 8-hour wall because the provider is slow does not
   count.** It is treated like a provider fault (#42, round 68 F5): hidden,
   and the career is re-run from phase 1 on a day the provider runs at its
   usual pace. First case: mimo `.56` career 1 phase 1, 8.0 at the wall
   (`campaign_sdb-sql_openrouter_xiaomi_mimo-v2.6-flash_20261209_054829_w3`;
   60-155 s a turn, November 24-43 s). The reviewer reports a model's pace in
   its first hour, and the operator may hold it.
2. **A model-caused 0 stands, and the model may be parked.** ling-3.2-flash
   `.56` career 1 phase 1 scored 0 (no `Cargo.lock`; the ticket budget spent
   in 9 turns at 95 s a turn). The operator confirmed the 0 and parked the
   model: its careers do not continue in this line-up.

## 48. omp is retired; opencode is the only harness (2026-12-16)

Operator, 2026-12-16 ("plan to remove omp"), after round 124:
1. **omp is retired.** The omp runner, its tests and the Bun runtime leave
   the image; every graded cell, model check, rehearsal and smoke cell runs
   opencode. `--harness omp` and `SDB_*_HARNESS=omp` are refused with one
   retirement line. This closes #25's "the grid runs omp only" and the
   "omp for smoke and rehearsals" half of #31; #31's opencode decision
   stands, and every `.56` result already ran on opencode.
2. **R118-2 is closed by removal:** the omp fake-docker test that kept CI
   red no longer exists.
3. **The sandbox image updater stays** (`src/sandbox/omp_updater*`); a
   rename, if wanted, goes in its own commit.
4. **The model check runs a cell's request.** It sends the career's effort
   (`--effort`, default `SDB_CELL_EFFORT` or `high`), fails on a call cut at
   `finish_reason: length` (R123-4) and on a `provider.invalid-request`
   error (R123-3).

## 49. Standing rules for faults and haiku's bill at max (2026-12-22)

- **Why** (operator, 2026-12-22: "standing rules"): unattended grids stopped
  for answers that are always the same.
- **a)** haiku's billed-ratio guard at `max` is confirmed up to 4x (its row's
  override; Anthropic's 5x prompt rate above 100k tokens, #22/#32).
- **b)** a phase lost to a harness or provider fault (a dead billing sidecar, a
  dropped connection, empty responses) is rerun once automatically; a second
  fault on the same phase still holds the grid.
- Round 131 puts both in `scripts/grid.sh` (opt-in variables the chains set).

## 50. A model-caused zero is confirmed by the grid; a held career frees its lane (2026-12-22)

- **Why** (operator, 2026-12-22: "round 134"): the `.56` grids stopped about
  twice a day for verdicts that were always the model's, and a zero the model
  caused (#42) still waited for a person.
- **a)** a "0 points on an ok phase" guard is not held when the audit reads
  every failure of that cell as the model's (none harness or unclear unless
  waived); the row stays `ok` and the career goes on. An open verdict still
  holds.
- **b)** a guard or billed-ratio hold names its career, and the lane takes the
  next career instead of waiting; the held career runs again once its hold is
  released with the row `ok`.
- Round 134 puts both in `scripts/grid.sh` (`SDB_GRID_AUTO_CONFIRM_ZERO=1`,
  `SDB_GRID_HOLD_MOVES_ON=1`, opt-in variables the chains set) and teaches
  `scripts/verdict-audit.sh` the recurring model-fault shapes.

## 51. The board's rank is the position by median career (2026-12-23)

- **Why** (operator, 2026-12-23: "it is ugly and still the order is not
  correct", then "do it a-d"): the rows were ordered by the median career but
  labelled with the most likely rank (round 64 D1), a different statistic, so
  the labels ran out of order (#1=, #1=, #3, #1, ... #14, #12, #14, #12); and
  round 44 D2's chained overlap ties had merged the top eight into "#1=".
- **Decided:** a ranked model's rank is 1 + the ranked models whose median
  career has more points; equal medians share it. Under it the board shows
  the range of ranks the model takes in the middle 80 % of the combinations
  (the 10th to 90th percentile of round 136's exact counts). Models with
  fewer than 3 careers are listed in their own table, never ranked.
- Supersedes round 44 D2 (chained ties) and round 64 D1's most-likely badge
  for the label; the exact counts stay (round 136). Round 137 implements it.

## 52. `.57` is on hold; `.56` gets a maintenance round (2026-12-24)

Operator, 2026-12-24, "yes": `.57` has no date, because a bump means new
careers for every model that should appear on it.
- **On hold:** rounds 111, 127, 128 and 129. Nothing in them is built. Their
  specs stay as they are for a later season.
- **`.56` goes on:** models are still added to it. The parts of `.57` that
  change no score, no prompt and no ranked model's request go into round 141.
- **What `.56` keeps:** a full top (6 of 49 careers at 76) and 109 failed
  tickets that never got a repair round. Both hold for every model alike.
- **If `.57` comes later:** the line-up can be small, and the site first needs a
  page that keeps the `.56` results, because the portal shows the current rules
  only (round 138).
- **Instead of harder tickets on the same ladder,** the operator wants to think
  about a second career: `docs/PROPOSAL-second-career.md`, nothing decided.
Amends #46 item 5.

## 53. The second career is sdb-os: a microkernel that ends by running a 3D game (2026-12-24)

Operator, 2026-12-24: a new product ("C"), "a small microkernel operating
system or 3D game", then "yes" to the microkernel with the 3D game as its last
ticket, first five tickets first (`docs/PROPOSAL-sdb-os.md`).
- **Why not the game alone:** no outside reference grades it. Linux grades a
  kernel: the same RISC-V program runs on both.
- **Order:** a campaign gets its own rules version, key and image, so sdb-sql's
  `.56` season does not move; then tickets 0-4 with a reference kernel; then a
  pilot of three models, one phase each, at most $0.99 a phase. The pilot is
  paid and needs its own go-ahead.
- **Go on after the pilot only if** the three models separate and their
  failures are their own.
Amends #11's "one campaign".

## 54. The sdb-os proofs may run beside a cell (2026-12-24)

Operator, 2026-12-24: "yes" to an exception from "only unit tests and the fast
gate while a cell runs", so that round 143 needn't wait for the chain.
- **Limits:** only `scripts/os-proofs.sh`; at most 2 cores; a few minutes at a
  time; the grading lock of every running cell held while containers run.
- **Cost to a cell:** it may wait a few minutes for the lock. That wait is
  recorded and is outside its wall cap (round 48 F2).
- **Unchanged:** image builds, the full and `--ready` gates, sdb-sql's live
  proofs and the flake bar still wait for a gap.

## 55. sdb-os: the next tickets come before the pilot (2026-12-24)

Operator, 2026-12-24: "do next tickets". Tickets 5-7 are round 144, 8-10 round
145. The pilot stays paid and needs its own go-ahead.
- **Risk taken:** the pilot may still change tickets 0-4, and later tickets
  build on them.
Amends the order in #53.

## 56. A discounted bill is accepted for solar-mini-4-5 (2026-12-25)

Operator, 2026-12-25: "yes to both". OpenRouter bills `upstage/solar-mini-4-5`
at 30% of its list price (discount 0.7), and the model check had recorded that
ratio, so the grid's "bill under half the list" hold is confirmed for every
phase of its screening career. Scores and the cap use the list price as before.
- The same answer closed the two audit items of intellect-4's faulted phase 3
  (`docs/verdict-waivers.txt`): not scored, rerun once (#49).
- Round 140 A4 (draft) teaches the guard a recorded discount.

## 57. beam-1.0's phase 4 is a harness fault and is rerun once (2026-12-25)

Operator, 2026-12-25: "yes" to marking the phase as a harness fault, rerunning it
once for at most $0.99 and restarting the chain.
- **Why:** other load slowed the computer from about 22:40 to 00:10 UTC. Eight
  gradings of tickets 18-20 failed on the time limits for a start and a restart.
  On the quiet computer the same code started in about 12 s, inside both limits.
- **What counts:** the rerun's score replaces the 2.8 points, even if it is
  lower. Tickets 16 and 17 failed on the model's own code; the rerun repeats them
  too, because a phase is one session.
- The cause of the load is not known: nothing found on this computer explains it.
- Round 140 A5 (draft) times such a start again before it is called the model's.

## 58. sdb-os: tickets 11-13 are also built before the pilot (2026-12-25)

Operator, 2026-12-25: "yes" to building faster grading and tickets 11-13 now
(round 146), while the paid chain and the flake bar run.
- **Same risk as #55:** the pilot may change the early tickets, and then these
  change too. The pilot cannot start before the evening of 2026-12-26 anyway.
- Nothing here is paid. The pilot needs its own go-ahead.

## 59. Another service loaded the grading cores; two phases are rerun (2026-12-25)

Operator, 2026-12-25: limit the voice server, resume haiku at max, rerun
beam-1.0 and gpt-6-luna at max.
- **Why:** `voice-server.service`, another project on this computer, ran on all
  24 cores at low priority. While it was busy, servers that normally start in
  about 12 s missed the 20 s restart limit. The start times and the load are in
  `runs/evidence-beam1-rerun-20261225.txt`.
- **The service** may use cores 4-11 and 16-23 only, not the grading cores 0-3
  and 12-15 (`systemctl set-property --runtime`, so until the next reboot).
- **beam-1.0, career 1 phase 4** is rerun a second time, and **gpt-6-luna at max,
  career 1 phase 4** once, for at most $0.99 each. The rerun's score replaces
  the old one (0 and 13 points), even if it is lower.
- gpt-6-luna's tickets 18 and 19 had been waived as the model's on 2026-12-22.
  That was wrong, and its 13 points are on the site until the next publish.
- **Corrected the same day:** beam-1.0's server replays its whole log at every
  start, so its starts grew from 1 s to 21 s with the store. In the second rerun
  ticket 18 failed on the 20 s limit on a quiet computer: the model's. The load
  only added to it. This rerun's score stands, and there is no third one.
- gpt-6-luna's starts are slow too, but 9-13 s on the quiet computer, so its
  rerun stays justified.
- Not explained: the load of the night before (#57), which did not run at the
  service's low priority.
- Image builds of another project (`reminisce`) loaded all cores at 13:11-13:18
  UTC on 2026-12-25; no points were lost. Operator, 2026-12-25: "yes, limit the
  reminisce build container". `buildx_buildkit_devcache0` may use cores 4-11 and
  16-23 only (`docker update --cpuset-cpus`; undo with `0-23`).
- Round 140 A5 (draft) records other load on the grading cores.

## 60. Kimi K3.2 Flash is added and screened before the flake bar (2026-12-25)

Operator, 2026-12-25: "i wean to add kimim K3.2 flash", then "yues" to adding
`moonshotai/kimi-k3.2-flash` when the current paid runs end and to one
screening career at high, for at most $3.96, before the flake bar.
- **Order:** the bar, the merges of rounds 141-146, the site update and the
  sdb-os pilot move back by the length of that career (about 3 to 9 hours).
- Careers 2 and 3 need their own go-ahead. Given on 2026-12-26 ("yes, run
  kimi careers 2 and 3 side by side"), with career 1 already sure of 58.8 or
  more: at high, at most $3.96 each, started once career 1's failures are read.
- **Career 1 is 58.8** (10, 12, 22, 14.8; $2.00). The guard held phase 4
  because ticket 19's coverage measurement failed: the model's own test
  `failover_picks_highest_lsn_over_port` failed in that run after passing twice.
  The operator confirmed the 14.8 of 32 points on 2026-12-26.
- **Careers 2 and 3 are 65.8 and 70** ($1.58, $1.41), ended on 2026-12-26 without
  a hold: the median is 65.8, for $4.99 in all. Every lost ticket is the model's
  own: ticket 16 in all three careers; ticket 20 and the full version of 19 in
  career 1; the full versions of 5 and 15 in career 2.

## 61. A grader fault in the persistence reads; round 147; two load limits (2026-12-27)

Operator, 2026-12-27: "yes, limit both programs and rerun mistral's last phase",
to the question whether to open round 147 (the fix, then a free regrade of the
9 affected tickets) and to limit two programs.
- **The fault:** a persistence read can overflow 64 bits, which the task text
  says never happens, and the server is failed for it. On `.56` it failed 26
  gradings in paid cells, in 19 of 67 scored careers (`docs/rounds/147.md`). The
  audit had called them the model's, so #60's "every lost ticket is the model's
  own" is wrong for ticket 15 of Kimi K3.2 Flash's second career.
- **No paid run before the fix is merged** (the standing rule on harness
  findings).
- **mistral-5-nano, career 1 phase 4** is rerun once, for at most $0.99, after
  the fix. Its server restarted too slowly on 2026-12-22 while another service
  loaded the grading cores (`runs/evidence-mistral-nano-starts-20261226.txt`),
  and it answers an overflow with an error, so the fault would hit about one
  full grading in six. The new result replaces the old one, even if it is lower.
- **How the affected scores are corrected** is decided after the free regrade.
- **Limits, until grading is over:** the container `buildx_buildkit_arm-builder0`
  (`docker update --cpuset-cpus 4-11,16-23`; undo with `0-23`) and the login
  session `session-c172.scope` (`systemctl set-property --runtime`, until the
  next reboot; undo with `AllowedCPUs=0-23`) may use cores 4-11 and 16-23 only.
- **Done 2026-12-28:** phase 4 scored 21.2 of 32 (12.8 before), $0.44 at list price,
  $0.22 billed. The career is 48.2, or 51.2 with #65's correction of ticket 9. It
  lost ticket 8 to its own compile error; 16 and 18 need ticket 8. The audit found
  no harness fault.

## 62. particle-1 runs one career at max (2026-12-27)

Operator, 2026-12-27: "yes, run particle-1 at max after the merge, also think
about money limit".

- **particle-1 at max, one career,** at most $3.96, after rounds 141-147 are
  merged and mistral-5-nano's phase 4 is rerun. It stays at one career unless
  it beats its median at high (69).
- **The money limit:** measured, not decided. See `docs/OPEN-QUESTIONS.md`,
  "What the money limit really limits".
- **Result, 2026-12-28: 63 of 76** (10, 12, 22 and 19 of 32), $1.42, no harness
  fault. Below its median at high (69; 64 to 70 in three careers), so it stays at
  one career and off the public board. It lost two tickets, both its own:
  - **16, Larger than memory:** once a table no longer fits in memory (100,000 rows
    in the test), an `UPDATE` answers `OK 0` and changes nothing. Repeated for free
    on its ticket-16 code, 4 of 4 times, also without a kill.
  - **20, PostgreSQL wire protocol:** test coverage below the 80% gate on the first
    try of both versions, then a restart over the 20 s limit. Its server replays its
    whole log at each start: a restart with its check took 13 s at ticket 17 and
    24 s at ticket 20.

## 63. sdb-os retries lost tickets with a phase's leftover money (2026-12-27)

Operator, 2026-12-27: "yes", to opening round 148.

- **sdb-os** gives each lost ticket one second try after the phase's last ticket,
  with the money the phase has left. The cap stays at $0.99 per phase, and a pass
  scores the full points.
- **sdb-sql is unchanged.** The same rule there would change results, so it waits
  for `.57`.

## 64. The voice server gets 4 cores until grading is over (2026-12-27)

Operator, 2026-12-27: "yes".

- `voice-server.service` may use CPUs 8-11 only (was 4-11 and 16-23) until the
  long check, mistral-5-nano's phase 4 and particle-1's career at max are done.
  Runtime setting, gone after a reboot; undo with `systemctl set-property
  --runtime voice-server.service AllowedCPUs=0-23`.
- **Why:** from 07:37 UTC it used about 12 cores. It stayed off the grading
  cores, yet one free regrade took 940 s instead of 492 s and missed a 5 ms
  limit that the same server had met at 4.3-4.6 ms.
- The long check waits for two quiet minutes before each of its stages
  (`runs/chain-bar-147.sh`).
- **Correction, the same day: the reason above was wrong.** The regrade tool gave
  each trial its own grading lock, so three gradings shared the four grading
  cores; that slowed the trial (R147 Z3, `7f67b0d`). It missed the same limit
  again at 08:16 UTC with the voice server idle, and the other regrades took as
  long with it busy as with it idle (Kimi 238 s and 242 s, mistral-5-nano 140 s
  and 153 s). The limit is not needed for grading, and the long check no longer
  waits for the voice server. The operator said "yes" to going
  back to CPUs 4-11 and 16-23, set the same day.

## 65. Six `.56` scores are corrected from the free regrade (2026-12-27)

Operator, 2026-12-27: "yes".

- **Corrected**, because each ticket passed every fair try on its own commit with
  the fixed grader: kimi-k3.2-flash career 2 (65.8 to 68.8), muse-ember high (67
  to 70), deepseek-v4.1-flash-1214 max (71.8 to 76), qwen4-35b-a3b xhigh (55.4 to
  59.6), mistral-5-nano (39.8 to 42.8), intellect-4 (27.2 to 30.2).
- **Not corrected:** ernie-5.5's two tickets fail on the fixed grader too.
  inkling-2-small at max keeps its 23.2: it earned the ticket's points in its next
  phase. It never tried tickets 11 and 13 because of the fault; no paid rerun.
- Each correction shows its ticket and the old score, and the saved runs stay as
  they are. Round 149 builds it. Table: `docs/rounds/147.md`.
- This settles the open point in #61.

## 66. Rounds 141-149 are merged; the canary may cost a few cents (2026-12-28)

Operator, 2026-12-28: "yes", to merging and pushing rounds 141-149, to rebuilding
and restarting the engine and the Board, and to the canary with `muse-ember-1.1`
for about $0.10, at most $0.50.

- **The "free" canary was not free.** `scripts/free-canary.sh` defaults to a free
  model, which took 3 to 5 hours. On 2026-12-24 it ran with `muse-ember-1.1`
  (33 minutes, $0.09) and the reviewer called it free. A canary with a paid model
  needs the operator's word, like any paid cell.
- **Next, already approved:** mistral-5-nano's phase 4 (#61), then particle-1 at
  max (#62).

## 67. The Board's login and model list are fixed between two cells (2026-12-28)

Operator, 2026-12-28: "yes", to merging and pushing both fixes, replacing
`SDB_UI_TOKEN`, and rebuilding and restarting the engine and the Board right
after the canary (PASS on `2bf85447b442`, 10 of 10 points, $0.12).

- **Status, queue and console were refused through the Board** since round 109:
  its proxy sent the engine no login with reads (`src/web/queue.rs`,
  `engine_auth`). A restart also ended every login while an open page kept
  polling; the page now shows the login form.
- **"0 models"** was a download cut off after 5 s on a slow line. The Board waits
  45 s and reports a failure as one (`get_models`, `src/web/server.rs`).
- **The token was replaced** because that handler passed any bearer on as an
  OpenRouter key, and a check by the reviewer sent it there twice. It no longer
  does.
- No round: two commits on `board-login`, fast gate PASS on `9669c63eb`, merged as
  `a658ee3`. Neither graded key moved.

## 68. The sdb-os pilot: three models, one phase each (2026-12-28)

Operator, 2026-12-28: "ano", to the three models and at most $2.97 in all; again
"ano" the same evening, to fixing ticket 13 first (round 153) and starting only if the
new long check and the rehearsal passed.

- **Models, at high, phase 1 (tickets 0-4), at most $0.99 each:**
  `deepseek-v4.1-flash-1214`, `gpt-6-luna`, `mistral-5-nano`.
- **Both conditions met:** rehearsal PASS on `f3f291d` (tickets 0-13, $0); long check
  PASS on grader key `a68c261890ad` (28 proofs, 20 times each, 560 of 560, no rerun,
  2026-12-29 03:17 UTC). The model checks of 2026-12-28 passed ($0.0033).
- **Order:** deepseek alone until its first ticket is read, since no model has worked in
  the sdb-os image before; then the other two beside it.
- **After it:** #53 stands. sdb-os goes on only if the three models separate and their
  failures are their own; the operator decides.
- **Result, 2026-12-29:** all three passed tickets 0-4, each on the first try, 5 of 5
  points; no harness fault. Billed $0.42 in all: deepseek $0.19 (list $0.09), luna
  $0.11 (list $0.10), mistral $0.12 (list $0.24). Model turns: 79, 82 and 236.
- **They do not separate in phase 1**, so #53's condition is not met, and there is no
  failure to judge. sdb-sql's phase 1 did not separate them either (10 of 10 each at
  high on `.56`); mistral fell behind in its phase 2 (0 of 12, deepseek 12, luna 9-12).
- **Deepseek ran at its peak price** (03:19-03:47 UTC on a weekday), against #30: the
  reviewer started it by hand, and only `grid.sh` waits for off-peak. About $0.09 more
  on the bill; the score is computed at the list price and did not change.

## 69. The sdb-os pilot goes on with phase 2 (2026-12-29)

Operator, 2026-12-29: "ano", after three times 5 of 5 in phase 1 (#68).

- **The same three models at high, on their own phase 1 kernels:** tickets 5-10, at most
  $0.99 each, $2.97 in all. Luna and mistral at 07:46 UTC; deepseek at 10:00 UTC, when
  its peak price ends (#30).
- **Why:** sdb-sql's phase 1 did not separate these models either; its phase 2 did.
- **Tickets 14-20 wait** for this result and the operator's word (#53).
- **Result, 2026-12-29 10:20 UTC** (points of phase 2; both phases): deepseek 6 of 6 (11
  of 11), mistral 6 of 6 (11 of 11), luna 4 of 6 (Luna 9 of 11). No harness fault.
  Billed in phase 2: $0.18, $0.28 and $0.25; the whole pilot $1.14. Deepseek passed all
  eleven tickets on the first try; mistral needed one repair round, on ticket 7.
- **Luna's failure is its own:** ticket 7 says a program may ask for 8 MiB 14 times, and
  its kernel holds at most 1,024 pages (4 MiB) for a program (`MAX_ALLOCATIONS`). The
  second try raised the limit and broke tickets 6, 8 and 10. Ticket 9 needs ticket 7.
- **Not luck:** the two full-score kernels passed tickets 0-10 again on new seeds, $0.
- **What it does not show yet:** two of three models lost nothing, on 18-57 % of the
  phase's money (list price), so tickets 0-10 may be too easy to rank strong models. One
  career per model says little about the order.

## 70. The sdb-os pilot goes on with phase 3 (2026-12-29)

Operator, 2026-12-29: "ano", after 11, 11 and 9 of 11 points in phases 1-2 (#69).

- **The same three models at high, on their own kernels:** tickets 11-13, at most $0.99
  each, $2.97 in all, all three at once (deepseek is off-peak until 01:00 UTC).
- **Why:** it is built and checked, and it shows whether the ladder gets harder before
  tickets 14-20 are built. Those still wait for the operator's word (#53).
- **Result, 2026-12-29 10:59 UTC** (points of phase 3; all three phases): deepseek 3 of 3
  (14 of 14), mistral 3 of 3 (14 of 14), luna 3 of 3 (12 of 14). No harness fault.
  Billed in phase 3: $0.23, $0.38 and $0.19; the whole pilot $1.94. Each model needed one
  repair round, on ticket 12.
- **No score is changed.** Every failed check of the nine runs was read. **One was our
  test's fault** (corrected the same day; this entry first called all of them the models'
  own): in phase 2, at 07:55 UTC, luna failed ticket 5 with a kernel that kept every
  promise. Its turns take 10 ms, which no ticket forbids, and 33 `sched_yield`s beside a
  busy program made one line late. That cost luna a repair round ($0.013) and no point.
  All other failures are the models' own; the weaknesses below took no point either.
- **Luna's point for ticket 12 was luck.** Its kernel starts a group of programs with only
  the program counter and the stack pointer restored (`enter_user`), so a file server that
  was interrupted goes on with wrong registers and returns wrong bytes. The first check
  caught it. The repair changed something else, and the second check, on a new seed, did
  not hit it. On 16 new seeds the ticket catches it 3 times.
- **Ticket 13 can fail a right kernel.** Mistral's kernel failed one of six new seeds
  (`g6`, boot 8): the test takes 40 ms between two sleeping children as a certain order
  (`src/os/cases.rs:986`), but each child's sleep starts when the child starts. There a
  start took about 12 ms, which no ticket forbids, and every child woke at most 7 ms late,
  within ticket 5's limit. Ticket 8 has the same assumption (`src/os/cases.rs:512`).
- **Free regrade of the finished kernels**, six new seeds, tickets 0-13: deepseek 84 of
  84; mistral 83 of 84 (the case above); luna loses 7 and 9 every time and 12 twice.
- **#53's condition is met in part:** all failures but one are the models' own, and luna is
  behind, but deepseek and mistral both have every point, so the ladder has no room left
  to rank them.
- **No paid sdb-os run until both weaknesses are fixed** (draft round 154). That changes
  the grading, so sdb-os goes to `os.2` and these three careers can't be continued.

## 71. sdb-os's proofs run in lanes, and all of them belong to `ready` (2026-12-29)

Operator, 2026-12-29: "ano, zlúč kolá 155–158 a otvor kolo 159", to two proposals.

- **The rule:** a round that changes sdb-os (`src/os/`, `campaigns/sdb-os/`,
  `Dockerfile.os`) runs every sdb-os proof on the gated commit before `ready`.
  **Why:** rounds 155 and 156 were `ready` on the fast gate and their new proofs, and three
  older proofs were broken (R155-1, R156-1). The same full run found that ticket 14 would
  have failed a kernel that passes ticket 20 (R158-1).
- **The lanes:** with 64 proofs, 20 passes one at a time take about 20 h. Six at a time
  take about 4 h, on 12 of the host's 24 cores.
- **Unchanged:** the limits of #54 beside a cell. The lanes shrink to one by themselves
  when a cell runs, and the long check still refuses to start beside one.

## 72. New sdb-os careers on `os.2`, phases 1-4 (2026-12-29)

Operator, 2026-12-29: "ano", to three new careers for at most $11.88 in all, if the long
check passes.

- **Models, at high, one career each, at most $0.99 a phase:** `deepseek-v4.1-flash-1214`,
  `gpt-6-luna`, `mistral-5-nano`.
- **Why from phase 1:** their pilot (#68-#70) ran on `os.1`. Round 154 changed the grading,
  and a career keeps one rules version (`src/campaign.rs:1060`), so the pilot cannot go on
  into phase 4. The reviewer had told the operator several times that phase 4 alone was
  left, for $2.97; that was wrong, and was corrected before this yes.
- **Conditions:** the $0 rehearsal passed on `bcbf19e` (four phases, 21 tickets,
  2026-12-29); the 20-pass check on grader key `a2db5c16772b` must end in PASS.
- **How:** the four phases follow each other without another question. A career stops at the
  first phase with a fault of the harness, the provider or the time limit. Deepseek starts
  no phase in its peak hours or within 40 minutes of them (#30).
- **What it can show:** tickets 14-20 for the first time, and whether they separate the
  models (#53). The pilot's scores stay as they are and are not mixed with these.
- **Long check:** PASS on `a2db5c16772b`, 1,280 of 1,280, no rerun (2026-12-29 23:01 UTC).
  The careers ran from 23:05 to 05:45 UTC, one lane each.
- **Result, points of 21 (billed):** luna 21 ($1.25), every ticket on the first try;
  deepseek 20 ($2.07); mistral 17.4 ($1.62), provisional. $4.94 in all.
- **Lost by deepseek:** ticket 19, three times: on four processors its kernel loses lines
  and miscounts. Its last try also broke tickets 4, 9 and 17. Ticket 17 passed on its
  second try.
- **Lost by mistral:** ticket 15 in phase 3 (a file's contents differ after a boot; made up
  in phase 4 for 0.4 points), ticket 16 (out of money in the middle of an edit; the server
  does not build), and tickets 19 and 20, which were never tried.
- **Tickets 19 and 20 are the harness's fault, not mistral's.** Two helper agents in ticket
  18 spent money that the live meter did not see: $0.56 on a share of $0.14, so the phase
  ended at $1.10. Round 160 M1. The phase's new run waits for that fix and the operator.
- **The cap did not hold for deepseek's bill.** Phase 4 began 70 minutes before its peak
  hours, started by the reviewer's script, and took 5 h 17 min: list $0.97, billed $1.48.
  The reviewer had told the operator that $0.99 a phase was the most it could cost. The
  whole stayed under the approved $11.88. Round 160 M2 and M3.
- **Not luck:** the finished kernels passed every ticket they had won again on four new
  seeds: 84, 80 and 72 of as many, $0.
- **Tickets 14-20 separate the models** (#53), on one career each.
- **Mistral's phase 4 again, 2026-12-30, 09:46-10:31 UTC** (operator: "ano"; after round 160,
  `--refork`): 2.4 points once more, so its result is **17.4 of 21**, no longer provisional.
  List $0.97, billed $0.50; $5.44 in all for the three careers and this rerun.
  - Ticket 16 passed this time, and 18 again. Ticket 17, which passed before, failed: a file of
    a child had other contents after its server was killed.
  - Tickets 19 and 20 were tried and lost. Two helper agents spent most of each share ($0.15 of
    $0.17, $0.14 of $0.16). On four processors its kernel hangs; the game's screen driver was
    never written.
  - The new meter stopped a ticket with a helper three times, within $0.004 of its share.
  - On four new seeds the new kernel passed its 18 tickets again, 72 of 72, $0.

## 73. The second and third sdb-os careers on `os.2` (2026-12-30)

Operator, 2026-12-30: "ano, spusti obe kariéry pre všetky tri modely", at most $0.99 a phase
at list price, $23.76 in all.

- **What:** careers 2 and 3, phases 1-4, for `deepseek-v4.1-flash-1214`, `gpt-6-luna` and
  `mistral-5-nano`, at high. The models run side by side, the careers of one model one after
  the other. Career 1 is #72.
- **Expected:** about $9-10 billed, from career 1. A phase's own bill stops it at $1.25
  before its next ticket (round 160 M3), so only deepseek in its peak hours can pass the list.
- **Career 1 was audited first (#43):** deepseek's lost ticket 19 is in #72. Mistral's
  tickets 17 and 19 fail again on four new seeds, at the same boot, and ticket 20 has no
  screen driver. All are the models' own.
- **Stops:** at a fault of the harness, the provider, the time limit or the bill no lane
  starts another phase until the reviewer has looked. A rerun needs the operator's word.
- **The result** is the mean of the three careers, with the best and the worst beside it.
  Luna and deepseek are one ticket apart after career 1, so a tie is possible.
- **Started** 11:41 UTC, `runs/os-careers.sh`, on `a8cb330`: bar `a2db5c16772b` and
  rehearsal `dae5ac61d8f3` PASS, model checks of 2026-12-28.
- **Stopped at 12:40 UTC, no result lost but the running phases.** The kernel killed the user's
  service manager and with it all three lanes, in phase 3 of career 2 (tickets 13, 14 and 12).
  This system had not reached its own limit (at most 29 of 54 GB; `oom 0`, `oom_kill 32`), so
  the memory ran out on the machine that hosts it. Not the models' fault: about $0.53 billed
  for nothing. Phases 1 and 2 stand: 11 of 11 points for each model, $1.06.
- **The agents' containers went on for 33 s without a meter**, until the reviewer stopped them
  (R160-5, next: an agent must not outlive the program that counts its money).
- Phase 3 again, for each of the three, needs the operator's word. It came at 15:15 UTC
  ("pamat rioesim ide, pokracuj"); `runs/os-careers-b.sh` has run each lane in a unit of its own since.
- **Finished** 2026-12-30, 21:42 UTC. Points of 52, and what was billed:

  | | career 1 | career 2 | career 3 | mean | best | worst |
  |---|---:|---:|---:|---:|---:|---:|
  | deepseek-v4.1-flash-1214 | 48 ($2.07) | 52 ($0.94) | 52 ($0.99) | **50.7** | 52 | 48 |
  | gpt-6-luna | 52 ($1.25) | 46.2 ($1.91) | 40 ($2.27) | **46.1** | 52 | 40 |
  | mistral-5-nano | 38.2 ($1.56) | 30 ($1.35) | 7 ($0.87) | **25.1** | 38.2 | 7 |

  Careers 2 and 3: $8.33, and $0.53 lost in the crash; $23.76 at most were approved for them.
- **One career says little:** the same model and prompts gave 7 and 38 points, or 40 and 52.
- **What Luna lost in career 3 is its own** (audited on its kernels, $0): the kernel that passed
  ticket 17 hangs in 3 of 8 boots of other seeds, also when a boot gets 70 s instead of 10, and
  ticket 17 failed in every check of tickets 18 and 20. Ticket 19 did not build in the end.
- **But the same checks also blamed ticket 9 wrongly.** Its boots take that kernel 7-10 s alone,
  of 10 allowed, and longer beside seven others; only a ticket's first slow boot gets a second
  try. No score of the nine careers rests on it. The other tickets whose last check
  ended for lack of time: Luna's 15 in career 2 needs 21-26 s alone, and the two 19s of career 1
  failed on new seeds too (#72).
  Round 166 (draft) changes it, before phase 5.

## 74. sdb-os gets a fifth phase with six harder tickets (2026-12-30)

Operator, 2026-12-30: "sdb-os looks OK for the models, prepare a plan to make it harder"
(in Slovak), then "plan s ami pozdava" to the plan.

- **Tickets 0-20 stay.** Phase 5 adds: 21 threads that wait with `futex`; 22 memory on first
  use and copies that share pages; 23 signals; 24 more memory than the machine has, on the
  disk; 25 an unchanged SQLite, built for Linux; 26 SQLite on four processors through power
  cuts and a killed server. 21-25 do not need ticket 19.
- **Careers of `os.2` may go on into phase 5** (round 161 E1). This is an exception from
  "a bump restarts careers at phase 1", only when the older tickets are proved unchanged.
- **Points by phase:** 1, 2, 3, 4 and 5 a ticket, 82 in all.
- **Speed** (instructions per message, copy and file read) is shown beside the points and
  does not count, because the models of #72 and #73 were not told.
- **Rounds:** 161 the way into phase 5; 162-164 two tickets each, with the reference kernel
  and kernels that must fail; 165 speed. Then the 20-pass check and a rehearsal.
- **Paid, on its own word:** phase 5 after career 1 of the three models, at most $2.97, then
  after careers 2 and 3, at most $5.94.
- **Aim:** the best model wins 60-80 % of phase 5. A ticket that all or none of them win is
  changed before careers 2 and 3.
- **Left out:** fewer hints or harder checks in old tickets (all nine careers again, up to
  $44.55), less money a phase (it measures thrift), a network with TCP (too much for one
  ticket).
- **Tried ($0):** SQLite 3.46.0, the version that grades sdb-sql, builds unchanged as a static
  RISC-V program of 0.9 MB that keeps ticket 1's rules for programs. A small transaction
  makes 20 different Linux calls.

## 75. Rounds 161-165 merged, round 166 opened (2026-12-31)

Operator, 2026-12-31: "ano" to: merge rounds 161-165 and push; an agent whose harness died may
keep its container as long as it cannot spend after about 35 s (round 161 E3); build round 166,
merge and push it when its checks pass, and start the long check.

- **`os.3` is on master:** 27 tickets, 5 phases, 82 points. The stack changes no grader path of
  sdb-sql (key `15a3e7448cf3`), but its harness: sdb-sql needs a new $0 rehearsal before its next
  paid cell.
- **The long check waits for round 166**, because a change of the check makes it void. It takes
  about 11 h now (110 proofs, the heavy ones three at a time), not 4.
- The paid pilot of phase 5 (at most $2.97) still needs its own word.
- **Merged the same day:** round 166, with one exception that the operator confirmed ("ano"):
  ticket 19 keeps its 10 seconds in a second run, because time is what it measures.
- **The long check passed** on 2026-12-31 (`flake-a435f076e773`): 115 proofs, 20 of 20 each, no
  rerun, 10 h 44 min. It was stopped once after 3 passes to split two proofs that came near
  their 300 seconds (`309a86c`); the graded content is the same.
- **The $0 rehearsal passed** for `017a72045edc`, phases 1-5 in a chain.
- **An `os.2` career does go on** (tried at $0 on a copy of Luna's first one, without a model):
  phase 5 takes it under `os.3` on the new image, tickets 0-20 still pass, 21, 22,
  23 and 25 fail as long as nobody has written them, and 24 and 26 wait for 22 and 25.

## 76. The paid pilot of sdb-os phase 5 (2027-01-01)

Operator, 2027-01-01: "ano, spusti piatu fázu a pošli commity na GitHub": phase 5 after career 1
of three models, at most $2.97.

| Model | Tickets 21-26 won | Points of 30 | Career of 82 | Billed |
|---|---|---:|---:|---:|
| DeepSeek V4.1 Flash | 21, 22, 23, 25 | 20 | 68 | $0.97 |
| GPT-6 Luna | 21, 22 | 10 | 62 | $0.95 |
| Mistral 5 Nano | none | 0 | 39.8 | $0.99 |

- **No harness fault.** Every failed ticket was read: each is the kernel's own. All three phases
  are complete, $2.90 in all, between 47 min and 1 h 41 min.
- **The best model got 67 %** of the phase; 60-80 % was the aim. One career a model, so it says
  little yet about single tickets.
- **Nobody won 24 and nobody reached 26.** In 24 both stronger models passed every older ticket
  and failed the ticket's own boots. 26 waited for 19 (DeepSeek), for 25 (Luna), and for money (Mistral).
- **Money is what runs out:** Luna and Mistral spent their whole share on every new ticket.
- **R167-1: leftover money is cut too small.** Luna had $0.18 left, shared among four lost
  tickets: three tries of $0.04, each of which ended in the middle of an edit with a kernel
  that does not build. DeepSeek's one try of $0.08 ended the same way.
- **R167-2: an older ticket gets no second try.** `leftover_next` looks only at the phase's own
  tickets (`src/campaign.rs:4088`), so DeepSeek's 19, lost again at the start of the phase, kept
  26 shut although money was left.
- **R167-3: the hints name the wrong points.** They show a ticket's `tier`
  (`src/campaign.rs:3306`), "1 pts" for ticket 26, which counts 5. No score depends on it.

## 77. Phase 5 after careers 2 and 3 of two models (2027-01-01)

Operator, 2027-01-01: "ano, spusti ich a pošli záznam na GitHub": phase 5 after careers 2 and 3
of DeepSeek V4.1 Flash and GPT-6 Luna, at most $3.96. Billed $3.85, no harness fault.

| Career | Tickets 21-26 won | Points of 30 | Career of 82 |
|---|---|---:|---:|
| DeepSeek 1 / 2 / 3 | 21 22 23 25 / 21 22 / 21 22 25 26 | 20 / 10 / 20 | 68 / 62 / 72, mean 67.3 |
| Luna 1 / 2 / 3 | 21 22 / 22 / none | 10 / 5 / 0 | 62 / 51.2 / 40, mean 51.1 |
| Mistral 1 | none | 0 | 39.8 |

- **Mistral's careers 2 and 3 have no phase 5:** in career 3 every new ticket waits for a lost
  one, in career 2 three of the six do.
- **Tickets, of the seven careers:** 21 won by 4, 22 by 5, 23 by 1, 25 by 2. 26 was reached once
  and won (DeepSeek 3). **24 was tried five times and never won**: three times the first boot
  that fills memory and disk failed, twice only the fifth, with `mprotect` on pages that are away.
- **DeepSeek 2 lost ticket 25 though SQLite ran:** the boot of ticket 19 that it lost was run again
  on the saved kernel, for $0. It hangs 7 of 7 times, also with 60 seconds (2 of 2); the kernel
  before that ticket passes it 3 of 3 times.
- **Luna 3 lost the phase to an old bug of its own:** the kernel it began with fails ticket 17 in
  one of eight boots, on both seeds tried, and had passed it once by luck. Tickets 22 and 23
  passed their own boots and were lost to 17. So this career says little about the new tickets.
- **R167-4: "broke ticket 17" was not true there.** The harness does not look whether the kernel
  before the change fails the same boot, and the model looks for the fault in its new code.

## 78. sdb-os stays at `os.3` (2027-01-01)

Operator, 2027-01-01: "ano, zapíš opravy do kola 167 a pošli záznam na GitHub", to: keep the rules
`os.3` as they are, write the four repairs into the draft of round 167, and push the record.

- **Frozen:** tickets 0-26, their limits, and how a phase shares its money. Ticket 24 stays
  although nobody has won it yet.
- **Why:** the four faults meet every model alike, and a change would make the seven careers with
  phase 5 incomparable with later ones.
- **More models may run on `os.3`**, each on the operator's word: at most $4.95 a career.
- Round 167 is a draft for `os.4`. It opens only when the operator wants a new version.

## 79. Kimi K3.2 Flash on sdb-os, one career (2027-01-01)

Operator, 2027-01-01: "spusti sdb-os pre Kimi K3.2 Flash": one career on `os.3`, phases 1-5, at
effort high, at most $4.95. The model check passed first ($0.003).

| Phase | Points | Lost |
|---|---:|---|
| 1-3 | 32 of 32 | nothing; ticket 6 on its second try |
| 4 | 12 of 20 | 18, 20 |
| 5 | 0 of 30 | 21, 22, 23, 25; 24 and 26 waited for 22 and 25 |

- **44 of 82 points, $3.61 billed, 4 h 6 min, no harness fault.** Each lost ticket was read:
  the faults are the kernel's. First careers of the others: DeepSeek 68, Luna 62, Mistral 39.8.
- **One career does not place it against Luna**, whose three careers gave 62, 51.2 and 40. All
  three of DeepSeek's are above it (62-72).
- **Leftover money again:** four second tries of $0.03-0.06 in phase 5, none passed, two did not
  build. With the earlier ones that is 0 of 19 (round 167). In phase 2 a second try with up to
  $0.14 won ticket 6 back and opened three more tickets.
