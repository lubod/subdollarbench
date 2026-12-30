# Ticket 21 — Threads

A program can now have several threads: they run at the same time in the same memory,
and wait for each other in the kernel with `futex`. The calls are Linux's, as a C
library uses them.

## This ticket's contract

| `a7` | Call | Result |
|---|---|---|
| 220 | `clone(0x3d0f00, stack, number, tls, cleared)` | starts a thread; returns its number to the caller |
| 178 | `gettid()` | the thread's own number |
| 98 | `futex(address, 0, value, time)` | sleeps while the word at `address` (32 bits) holds `value` |
| 98 | `futex(address, 1, count, 0)` | wakes up to `count` threads that sleep on that word; returns how many |
| 93 | `exit(code)` | ends **this thread**; the program ends with its last one |
| 94 | `exit_group(code)` | ends the program with all its threads |

**A thread:**

- It starts after the `ecall`, with 0 in `a0`, `stack` in `sp`, `tls` in `tp`, and every
  other register as the caller had it.
- Its number is unlike that of every program and thread that exists. The first thread's
  number is the program's. Before `clone` returns, the number is also at the address
  `number` (32 bits).
- When it ends with `exit`, the kernel writes 0 to the word at `cleared` (32 bits) and
  wakes one thread that sleeps on it. That is how others wait for its end; its stack may
  be used again then.
- **Everything else belongs to the program**, and all threads have it together: memory and
  areas, whoever asked for them; open files and their numbers; `getpid` and `getppid`;
  children: each thread may `wait4` for each of them.
- A wrong access of one thread, or `kill(program, 9)`, ends the whole program with that
  signal, and `wait4` says so. Threads that sleep or wait for something end too.
- `clone(17, 0, 0, 0, 0)` in a thread makes a copy of the program with **only this
  thread** in it. The copy's number is a program's: there `gettid` and `getpid` are equal.
- Threads share the processor as programs do: none can hold up the others.
- To servers a thread is a sender of its own: `receive` gives the number of the **thread**
  that sent, and an answer to that number reaches this thread. Several threads of a
  program can wait for your file server at the same time.

**`futex`:**

- If the word does not hold `value`, the result is -11, at once.
- `time` 0: no limit. Otherwise it is the address of 64-bit seconds and nanoseconds, how
  long to sleep at the most: after that, never before, the result is **-110**. A time
  with 10^9 nanoseconds or more: -22.
- Woken by another thread: 0.
- An address that is not a multiple of 4: -22. An address without memory: -14.
- `0 + 128` and `1 + 128` are the same calls: they only say that no other program uses the
  word.
- **Which word it is:** in a shared area (ticket 9) all programs that have the page mean
  the same word. Elsewhere the same address in another program, also in a child, is
  another word.

## What the acceptance suite does

8 boots: five `run` 4 programs, three start 3 `together`; in three boots `server files` is
the first line, once with the harness's own server. At most 30 programs and threads exist
at the same time, at most 16 threads beside a program's first, each with a stack of 16 KiB from
`mmap`. A program does 3 to 5 of these:

- up to 16 threads compute at the same time and check `tp` and their numbers;
- threads change numbers behind a lock made of `futex`; hand things on through a few
  places, some make them and some take them; take turns, up to 60 rounds;
- all of `futex`'s results above; it wakes sleeping threads one or more at a time and
  counts them, also while a child has a copy of the memory;
- threads map areas at the same time, protect one or give it back;
- one opens a pipe, others write into it, the last one closes it; each writes and reads a
  file of its own at the same time;
- a child whose threads compute, sleep or wait ends in every way above, up to 14 times;
- up to 7 threads start a child each, and all wait for theirs at the same time;
- up to 200 threads one after the other; a parent and a child take turns on a word in
  shared memory; both use the same private address and must not hear each other.

When done: create `/workspace/READY`.
