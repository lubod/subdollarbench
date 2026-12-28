# Ticket 5 — Programs that sleep

Until now every program was ready to run. A sleeping program is not: it gives
the processor to the others until its time has come. When all of them sleep,
the machine waits.

## This ticket's contract

| `a7` | Call | Result |
|---|---|---|
| 115 | `clock_nanosleep(clock, 0, address, 0)` | `clock` is 1; at `address` are seconds and nanoseconds (two 64-bit numbers). Sleeps at least that long, then returns 0 |
| 124 | `sched_yield()` | lets another ready program run; returns 0 |

Errors, as on Linux:

| Case | Result |
|---|---|
| the 16 bytes at `address` are not readable by the program | -14 |
| nanoseconds below 0 or above 999,999,999, or seconds below 0 | -22 |

- **Never too early:** by the program's own clock (call 113) at least the time
  it asked for has passed.
- **Not too late:** a program whose time has come runs again after at most 10 ms
  for each other program that is ready.
- With `run`, the next program starts when the one before it has ended, asleep
  or not. With `together`, sleepers and computing programs share the processor.
- When every program sleeps, set the timer and wait with `wfi`. QEMU then skips
  to the timer at once. A loop that reads the clock is hundreds of times slower
  in QEMU, and the boot is over after 10 seconds.

## What the acceptance suite does

8 boots, each with 2 to 5 programs; one boot uses `run`, the others `together`.
A program sleeps 2 or 3 times, 1 to 189 ms each, and prints a line after every
sleep; between them it may yield or make a bad call from the table. In some of
the boots one program computes for more than 80 ms and never sleeps.

Each program's own lines must be Linux's, in order. Lines of different programs
are compared where the order is certain: if a sleeper's line is due (its sleeps
added up, plus 25 ms for the start; with a program that computes, plus 10 ms for
each sleep and 10 ms more) before another program can reach its line, it must
come first.

## Self-test

`qemu-riscv64 <program>` gives Linux's answers for these calls too.

When done: create `/workspace/READY`.
