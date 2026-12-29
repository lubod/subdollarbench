# Ticket 17 — A server that is killed comes back

Any program can end any other one. When it is your file server or your disk driver, a
new one starts, and the programs that use files notice nothing.

## This ticket's contract

- **`kill`** (call 129, `a0` = a program's number, `a1` = signal), as on Linux:
  - **9** ends that program at once, whatever it does or waits for. It is as if it had
    ended by a wrong access: its parent's `wait4` gives signal 9, a program that `init`
    started gets its line `[name] killed 9`, everybody who waits for it gets -3 (ticket
    10), its open files are closed, its memory and the disk's registers are free.
  - **0** does nothing, and says whether the program is there.
  - The result is 0. For a number that no program has: **-3**. A program that has
    ended is there until its parent has waited for it. A signal over 64: -22. Other
    signals, and numbers below 1, are not asked for.
  - A program can end itself; then the call does not return.
- **`keep NAME...`** in `init` is `server NAME...`, but each time such a program ends,
  for whatever reason, the kernel starts it again at once, without limit.
- **From the end of a kept program that had called `provide(k)` until the next
  `provide(k)`:**
  - `find(k)` waits, and then gives the new number.
  - A call that needs the file server waits. A call that the old server had, or that
    waited for it, is **sent again** to the new one: the same message, with the same
    position. No program gets -5.
- So the open files of all programs must go on working: **a file keeps its number**
  (the answer to `56`) in every later file server, as long as it is there.
- Your file server can be told -3 when it sends to `disk`, or when it answers a
  program that is gone. It may also end by itself and be started again: lines
  `[files] ...` other than `killed 9` are not compared.
- A message may so be done twice. The suite only does calls that allow it while a
  server can be killed: `openat` without "only if it is new" and without "empty it",
  `read`, `write` at a position (no `O_APPEND`), `lseek`.

Without `keep`, everything is as before.

## What the acceptance suite does

8 boots on three disks, as in ticket 15: three, three and two in a row, with `keep disk
files` as the first line, then `run` of 2 or 3 programs. A program does what those of
ticket 12 do, and between its calls it kills `files` or `disk` three times. Then 2 to 4
children write and read files of their own while it kills 3 to 20 times more, 0 to 6 ms
after `find` gave it the number. It also kills children that compute, sleep, call
`sched_yield`, read a file, wait for a child, for a message or in a message to their
parent, or have ended already, or up to 80 one after the other that have five files
open; and in the end sometimes itself. The next boot looks at
all files.

On the second disk the harness brings its own `disk` program; it is killed too.

A boot has 30 seconds, and up to 45 servers are killed in one: a new `files` should
call `provide` within 0.1 seconds.

When done: create `/workspace/READY`.
