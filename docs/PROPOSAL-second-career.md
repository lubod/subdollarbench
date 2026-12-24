# Proposal: a second career

Drafted 2026-12-24 (operator: "start to think about second career", instead of
rerunning the grid for `.57`). Status: **the operator chose shape C, a new
product, on 2026-12-24;** the product is discussed in `docs/PROPOSAL-sdb-os.md`.
The recommendation of A below was not taken. Nothing is built.

## Why

The SQL ladder no longer separates the best models. In the nine top rows of the
published `.56` board (27 careers, medians 62.8 to 76):

| Tickets | Passed in full by the top nine rows |
|---|---|
| 0-9, 11-14 (14 tickets) | 100 % |
| 10, 15 | 93 %, 89 % |
| 17, 19, 20 | 96 %, 85 %, 85 % |
| **18** hostile input | **59 %** |
| **16** larger than memory | **44 %** |

59 % of what those careers spent went to tickets 0-15. A harder phase 4
(round 128) would add room, but every model would pay for the easy tickets
again. A second career can start where the first one stops.

## Three shapes

| | A. The inherited codebase | B. Continue your own | C. A new product |
|---|---|---|---|
| Start | every model gets the same finished SQL database, written by someone else | each model's own `.56` workspace | an empty folder |
| Measures | working in unfamiliar code: find, fix, extend, not break | more depth on the same product | the same skill as sdb-sql, in another field |
| Fair | yes, one start for all | no, a weak first career is carried over | yes |
| Verifier | reuses the SQL one and its oracle | reuses it | new: the SQL one is 15,930 lines, and its rules took from 2026-10-26 (`.41`) to 2026-12-07 (`.56`) to settle |
| Easy tickets paid for again | none | none | most of them |

## Recommendation: A, the inherited codebase

It measures something the board does not have yet, and what most paid
development is: joining a project. sdb-sql is all green-field. It also reuses
the oracle (SQLite), the harness, the grid and the board.

**A first ladder, 12 tickets in 3 phases.** Every check has a free oracle.

| # | Ticket | Graded by |
|---|---|---|
| 0 | One bug report with a failing query | SQLite, and the whole old suite |
| 1 | Three user complaints in plain words, no query given | SQLite on the planted bugs' area |
| 2 | `WITH`, recursive too | SQLite |
| 3 | "The nightly report got slow" | speed against the starting build on the same host |
| 4 | `UPSERT` and `RETURNING` | SQLite |
| 5 | Window functions | SQLite |
| 6 | A damaged store: save every intact row | the rows the harness wrote |
| 7 | A new file format, old stores still open, `kill -9` in the middle | the same store read back |
| 8 | Sorts, joins and groups larger than memory | SQLite, under a memory cap |
| 9 | 1,000 idle connections and hostile clients under a memory cap | the scripted scenario of ticket 18, extended |
| 10 | Online backup and restore to a point in time | the harness's own history |
| 11 | A network split that heals late | acknowledged writes, one leader |

"Do not break what works" is graded on every ticket: the inherited suite runs
each time, and a regression costs points.

**Room at the top:** aim for the best model to score about 60 % in the pilot. If
it scores more than 80 %, the tickets are too easy to publish.

**Cost.** The cap is $0.99 a phase, so $2.97 a career. Six models with three
careers each cost at most $53 metered. The same six at high on `.56` were billed
about $28 for four phases. Haiku's bill runs about 2.5 times its metered cost.

## What has to be solved

1. **Whose code is it?** A workspace from a ranked model favours that model.
   Options: one from an unranked model; one written for this purpose; or a
   ranked one, with that model marked on the board. Whichever it is, bugs are
   planted by hand and the origin is published.
2. **Two seasons side by side.** Today there is one `RULES_VERSION`
   (`src/report/rules.rs:1046`), one active campaign (`src/campaign.rs:491`),
   and `campaigns` is a grader path. Without a version and a key per campaign,
   every change to the second career would ask for a new flake bar on `.56`,
   and a bump would restart it. This comes first.
3. **Leaks.** The repo is public. The starting code and the planted bugs stay
   out of it until the first results are published, so that no model has been
   trained on them.
4. **The site** needs a second board, not a second column: the points do not
   add up across careers.

## A cheap way to find out

1. Pick one candidate codebase and plant five bugs (tickets 0 and 1 only).
2. Run the two tickets with the test model, then with one top and one middle
   model: at most $0.99 each.
3. Go on only if the three separate, and the failures are the models' own.

## For the operator

1. Is this what "second career" means, or is it something else (a new product,
   or more careers for some models)?
2. If yes: A, B or C?
3. For A: whose code is the starting point?
