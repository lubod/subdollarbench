# Ticket 13 — Pipes

A pipe joins programs: what one writes, another one reads, and each waits for the
other when it must. The answers are Linux's. This ticket needs no file server.

## The calls

| `a7` | Call | Result |
|---|---|---|
| 59 | `pipe2(address, 0)` | makes a pipe; writes two 32-bit numbers to `address`: first the one to read from, then the one to write to; 0 |
| 24 | `dup3(old, new, 0)` | `new` becomes a second number for what `old` is; if `new` was open, it is closed first; gives `new` |

`read`, `write`, `close` and the numbers work as in ticket 12: `pipe2` gives the
two lowest numbers that are not in use, a child has the same open numbers as its
parent, and when a program ends or is stopped, its numbers are closed.

- A pipe holds **65,536 bytes**.
- **Reading** gives what is there, up to the length asked for, without waiting for
  more. An empty pipe makes the reader wait, as long as some program still has a
  number to write to it. When no program has one, a read gives **0**.
- **Writing** waits for room until everything is written, and gives the whole length.
  Up to **4096 bytes** in one write stay together: bytes of other writers never come
  between them. A longer write may be split.
- **Writing to a pipe that nobody can read** stops the program with signal 13, also
  when it is already waiting for room: `[name] killed 13`, and 13 in the status for
  `wait4`. "Nobody" counts the writer's own numbers too.
- A length of 0 gives 0 and never waits.
- A program that waits uses no processor time.
- After `dup3(number, 1, 0)`, everything the program and its later children write
  to 1 goes into the pipe. After `dup3(number, 0, 0)` they read from it at 0. Before
  that, a read from 0 gives 0.

Errors: an address that is not the program's -14; a number that is not open, or the
wrong end of the pipe -9; `dup3` with the same number twice -22; `lseek` on a pipe
-29.

## Limits

At most 32 pipes and 30 programs at the same time.

## What the acceptance suite does

8 boots; five `run` 2 to 5 programs, three start 2 or 3 `together`. A program does 2
to 4 of these:

- up to 16 single calls on up to three pipes, some of them in a child: writes of up
  to 65,536 bytes, reads, closes, second numbers, calls that must give an error;
- a child sends the program up to 300,000 bytes, or gets them, with pieces of a
  different length on each side; the reader or the writer may start late;
- 2 to 4 children write records of up to 4096 bytes into one pipe at the same time;
- 2 to 4 children end at different times, by `exit` or by a signal, and the reader must
  see the end only after the last one;
- the reader closes while a writer waits for room;
- a chain of up to 18 programs, joined by pipes, that finds prime numbers;
- a child whose 0 and 1 are pipes;
- up to 1,500 pipes, one after the other, some of them left open by a program that
  ends.

When done: create `/workspace/READY`.
