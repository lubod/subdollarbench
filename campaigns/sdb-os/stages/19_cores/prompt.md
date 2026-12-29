# Ticket 19 — Four processors

The machine has four processors, and all of them run programs at the same time.

## This ticket's contract

- **The same kernel runs on one processor and on four.** The older tickets still boot
  it on one. Nothing in the bundle says how many there are.
- The firmware starts one processor, **any of the four**, at your entry point, with its
  number in `a0`. The others wait until you start them, with the firmware's HSM
  extension:

  | `a7` | `a6` | Arguments | |
  |---|---|---|---|
  | 0x48534D | 0 | `a0` = processor's number, `a1` = where it starts (a physical address), `a2` = anything | It starts there in supervisor mode, without page tables, with its number in `a0` and your value in `a1`. For a processor that is not there: an error below 0 in `a0` |

- **When four programs are ready, four run.** A program that computes does not hold up
  one on another processor, and a processor without work takes over a program that
  became ready within a few milliseconds.
- Everything else is as before, for every program: its registers, its memory, the
  order of messages, `wait4`, shared memory, files. A line that a program prints with
  one `write` stays in one piece.
- Each processor has its own timer (firmware call as in ticket 4), its own `satp`,
  `sscratch` and `stvec`.

A way that works: one lock around the whole kernel, taken when a program enters it and
given back when a processor returns to a program or waits with `wfi`.

## What the acceptance suite does

8 boots with four processors and `server files` as the first line. Five start 5 programs
`together`, never more than 30 with their children: they write and read files, also 3
children at the same time; use servers of their own with up to 4 clients; start up to 25
children one after the other; share memory, map it and give it back; compute.

Three `run` two programs that need the whole machine: four children meet up to 14,000
times in shared memory, where each one waits for the other three in a loop, without a
call. With four processors this takes well under a second. With fewer it takes a turn
of the timer each time, and the boot does not end within its 10 seconds.

**Time is real here**, not a count of instructions, and no boot is like another. A
fault that you see once in twenty boots is a fault: boot often. `SMP=4 ./run.sh ...`
starts four processors.

When done: create `/workspace/READY`.
