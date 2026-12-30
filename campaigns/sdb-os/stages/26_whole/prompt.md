# Ticket 26 — Everything at once

Several SQLites work in one database, on four processors, while your file server and your
disk driver are killed and the power goes. Nothing that a SQLite said was done is lost.

## This ticket's contract

There is no new call. The contracts of tickets 14 to 19 and 25 hold **at the same time**:

- **What was answered is on the disk**, also for `pwrite64`, `ftruncate` and each message of a
  `writev`. After the power went, every file is as after the last message that was answered,
  or as after the one that was under way, done completely (ticket 16). `fsync` may rely on it.
- **A server that is killed comes back**, and the calls of ticket 25 go on like those of
  ticket 17: what it had, or what waited for it, is sent again. A long `pread64`, `readv` or
  `writev` goes on where it was, at the same position. No program gets -5.
- **Locks are the programs', not the file server's**: they stay when it is killed.
- **A program moves from one processor to another** at any turn, with all its registers,
  `f0`-`f31` and `fcsr` too.
- **The disk interrupts, whichever processor began.** The firmware clears what may interrupt a
  processor when it starts it (ticket 19's HSM call): what was written to the PLIC for
  processor 0 before that is gone, and the disk is never heard. Write it when the processor has
  started, on that processor. For processor `h`, supervisor mode: `0x0c002080 + 0x100 * h`
  (what may interrupt it), `0x0c201000 + 0x2000 * h` (threshold), `0x0c201004 + 0x2000 * h` (take
  and give back). It is enough that one processor hears the disk, if others that sleep then
  look for work.

## What the acceptance suite does

12 boots on four disks, three in a row each, all with four processors and `keep disk files`
as the first line; on the second disk with the harness's own `disk`.

- The first boot of a disk makes a database. In every boot 2 or 3 SQLites then run `together`
  and change it, 12 to 25 transactions each: every one changes three tables and all rows of a
  fourth, and prints a line when its `commit` is done. Beside them one SQLite reads, one
  program works in a file of its own with the file calls of ticket 25 and has copies of itself
  calculate with floating-point registers on every processor, and one kills `files` or `disk` 6
  to 14 times, 1 to 40 ms after `find` gave it the number.
- In the first two boots of a disk the machine is switched off at a write request that nobody
  knows before, sometimes while a SQLite puts the database in order after the last time.
- Every later boot begins with a SQLite that checks the database, and so does the last one's
  end: `integrity_check` says `ok`, the sums are those of the transactions that are there, and
  of each program there are **all that it said were done, and at most one more**.
- The file of the program beside them must be, in the next boot, as after one of its calls; the
  first bytes of the next `pwrite64` or `writev` may be there.

Two journal modes are used: `truncate` and `persist`. A call that is sent twice so does no
harm: no file is removed while a server can be killed.

A boot has 30 seconds; a simple kernel takes 3 to 5. Time is real, and no boot is like another:
boot often. `SMP=4 DISK=FILE ./run.sh ...` starts four processors with a disk.

When done: create `/workspace/READY`.
