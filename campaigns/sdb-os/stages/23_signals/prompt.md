# Ticket 23 — Signals

A program can be told that something has happened: another program sends it a signal, a
clock rings, a child ends, or it does something forbidden. It can let a function of its own
run then, in the middle of whatever it does, and go on afterwards as if nothing had
happened. Everything here is Linux's.

## This ticket's contract

| `a7` | Call | Result |
|---|---|---|
| 129 | `kill(program, signal)` | sends it; `signal` 0 only asks whether the program is there. -3: no such program. -22: a number over 64 |
| 134 | `rt_sigaction(signal, new, old, 8)` | says what this signal does |
| 135 | `rt_sigprocmask(how, new, old, 8)` | which signals are blocked: `how` 0 also these, 1 not these, 2 exactly these |
| 136 | `rt_sigpending(set, 8)` | writes which blocked signals wait |
| 133 | `rt_sigsuspend(set, 8)` | blocks exactly these, and sleeps until a handler has run; then the old mask is back; always -4 |
| 103 | `setitimer(0, new, 0)` | signal 14 after a time |
| 139 | `rt_sigreturn()` | the end of a handler, see below |

- **A set** is 64 bits; signal `n` is bit `n - 1`. `new` and `old` are addresses, 0: not
  asked for. `old` gets what was before.
- **`rt_sigaction`**: three 64-bit numbers: the handler's address (0: what the signal does by
  default, 1: nothing), flags, and the set that is blocked too while the handler runs.
  Signals 9 and 19 cannot be changed (-22; so are 0 and numbers over 64), nor blocked (the
  call just leaves them out).
- **Flags**: `0x10000000` RESTART, see below; `0x40000000` NODEFER: the signal itself is not
  blocked while its handler runs, otherwise it is; `0x80000000` RESETHAND: before the handler
  runs, the signal is set back to 0. Others change nothing.
- **By default** 17, 18, 23 and 28 do nothing; the others here end the program, and `wait4`
  and `init`'s line give the signal's number. Stopping a program is not asked for.
- **A blocked signal waits**, once, however often it was sent. Of several that may come, the
  lowest number comes first; the others wait as long as its handler blocks them. A signal that a program sends to itself, and one that it has
  just allowed again, has come before the call returns.
- **`setitimer`**: four 64-bit numbers: seconds and microseconds between two signals (0: only
  one), then until the first (0: the clock stops). Programs that compute are interrupted too,
  within a few ms. A child does not have its parent's clock.
- **A child's end** sends 17 to its parent.
- **A wrong access, an illegal instruction, `ebreak`** are signals 11, 4 and 5, and **a write to
  a pipe that nobody can read** is 13; with a handler, or ignored, that write gives -32.
  4, 5 and 11 that are blocked or ignored end the program anyway, also when they come in
  their own handler.
- **`clone(17, ...)`**: the child has the same handlers and the same mask, and no signal waits.

**A handler** runs with `a0` = the signal, `a1` = the address of what it is about, `a2` = the
address of the saved registers, and `ra` = an address where `rt_sigreturn` is called: a page
of yours, that every program may run. `sp` is a multiple of 16 and below everything that the
program uses; the kernel stores there:

| | |
|---|---|
| at `a1` (128 bytes) | the signal (32 bits), 0 (32), a code (32); at 16: the **address** of the wrong access (64 bits), or the number of the program that sent it (32 bits) |
| `a2 + 40` | the mask that comes back afterwards (64 bits) |
| `a2 + 176` | `pc`, then `x1` to `x31` (64 bits each) |

`rt_sigreturn` takes the mask and **all registers from there**: a handler may change them.
`pc` is where the program goes on: for a wrong access the instruction that made it, which
then runs again. If there is no memory at `sp` for this, the program ends with 11.

**A signal that comes while a program waits**, when its handler runs:

- `clock_nanosleep`, `rt_sigsuspend` and `futex` with a time end with **-4**.
- `wait4`, `read` and `write` on a pipe, and `futex` without a time end with **-4**, or with
  RESTART begin again after the handler. A `write` that has written a part gives its length.
- Calls that a server answers, and messages, are not interrupted: the handler runs after them.
- A signal that does nothing interrupts nothing.

## What the acceptance suite does

8 boots: five `run` 4 programs, three start 3 `together`. A program does 6 of these: sends
itself signals and looks at what the handler gets; blocks some, sends them, allows them again;
sends a signal in its own handler; is interrupted in each of the waits above, with and without
RESTART; finds forbidden pages by signal 11 and allows them, up to 60; steps over a wrong
instruction and changes a register; computes with a value in every register while a clock
rings every 2 to 12 ms; takes up to 60 turns with a child, each asleep in `rt_sigsuspend`;
waits for up to 7 children in the handler of 17; writes to a broken pipe; starts a child while
a signal waits; sends signals to sleeping children that have no handler; calls with wrong
arguments; makes a wrong access where no handler can help.

When done: create `/workspace/READY`.
