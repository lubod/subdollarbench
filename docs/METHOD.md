# How SubDollarBench works

SubDollarBench measures what cheap AI models can build on a small budget. This
page is the method behind [subdollarbench.org](https://subdollarbench.org/), for
the rules version in the site's footer.

## The task

Each model builds one program: a SQL database server in Rust, using only the
standard library. No SQL library, no embedded database, no other packages.

The work comes as **21 tickets** (0 to 20) in **4 phases**. All tickets change the
same code, so an early shortcut costs something later.

| Phase | Tickets | Points |
|---|---|---|
| 1 Core + durability | 0-6: tables, expressions, sorting, updates, persistence, crash safety, transactions | 10 |
| 2 Relational | 7-10: aggregates, joins, constraints, subqueries | 12 |
| 3 Engine | 11-15: indexes, concurrency, schema change, observability, tests | 22 |
| 4 Hard | 16-20: larger than memory, disk full, hostile input, replication, PostgreSQL protocol | 32 |

One run through all four phases is a **career**. The model works alone, through the
[opencode](https://opencode.ai) coding agent, and starts each ticket in a new
session: what it knows of the earlier work is the code and the notes in it. The
ticket texts are in [`campaigns/sdb-sql/stages`](../campaigns/sdb-sql/stages).

## Grading

After each ticket the server is built and tested by our program, not by the model.

- **Compared with SQLite.** Most checks send freshly generated statements to the
  model's server and to SQLite. Every answer must match: rows, headers, row counts
  and the kind of error. Tables and data differ in each run, so answers can't be
  hard-coded.
- **Scripted situations** cover the rest: a killed server, many clients at once, a
  full disk, little memory, hostile input, a lost replica.
- **Old checks stay.** A ticket passes only if the checks of the earlier tickets it
  has passed still pass too.
- **One repair.** After a failed test the model sees the errors and gets one more
  round on the ticket. If that fails, its code goes back to the last version that
  passed.
- **Smaller versions.** Tickets 5, 8, 11, 12, 15, 19 and 20 have a smaller version,
  tried after the full one fails.
- **Late passes.** A new phase starts by retrying up to 3 tickets lost earlier.

## Points

A ticket is worth 1 to 7 points, more for harder ones; all 21 give **76**. A pass in
the smaller version, or late in a later phase, earns 40% of the ticket's points. A
ticket that needs a failed one is skipped and earns nothing.

## Money and time

A phase may cost at most **$0.99**, so a career costs at most $3.96. The limit, the
cost and the points per dollar use the model's **list price**, so a provider's
discount or surcharge moves no rank. When the real bill differs by more than 5%, the
site says so. A phase also stops after 8 hours, and a ticket after 2.

## Speed

After each phase the server runs the same work as SQLite, in turns, each with 2 CPUs
and 2 GB of memory. The site shows the result after phase 4, over five tests:

| Test | Measured |
|---|---|
| Find one row | time, 100,000 rows |
| Sorted range of rows | time, 100,000 rows |
| Join and group two tables | time, 50,000 and 5,000 rows |
| Safe inserts | inserts per second, each one on disk before the answer; mean of 1 and 8 clients |
| Reads and writes | operations per second, 80% reads, 16 clients |

Each test gives a ratio to SQLite, kept between 0.1 and 100. The speed is their
geometric mean: 1.00× is as fast as SQLite, higher is faster. A wrong answer counts
as 0.1. The test tables have no index, so SQLite reads every row to find one; a
server that builds its own index can be many times faster there.

## Ranking

- A model needs at least **3 careers** under the same rules. Its row shows the
  middle one, so one lucky or unlucky run doesn't decide.
- Points decide. Equal points share a rank; speed, then points per dollar, only
  order them.
- **likely #1-#4** says how sure a rank is: pick one career per model in every
  possible way, and the model lands in this range in the middle 80% of them.
- The reasoning effort is `high` unless the row says otherwise. The same model at
  another effort is its own row.

## Our own mistakes

- Every failed ticket of a published career is checked: was it the model or us? A
  fault of ours or of the provider isn't scored, and the phase runs again.
- A low score the model caused stays. It is never run again for a better one.
- When our grader failed a ticket wrongly, we grade the same code again with the
  fixed grader. A changed score is marked **corrected**, and the
  [results page](https://subdollarbench.org/results.html) lists the old score and
  the reason.

## What it doesn't show

- One large task in one language. A model that is weak here can be good elsewhere.
- Three careers are few; models with close scores may swap places in a rerun. The
  likely range says by how much.

The code and all decisions are in this repository; the decisions are in
[`docs/DECISIONS.md`](DECISIONS.md).
