# Ticket 6 — Start a copy and wait for it

A program can now start another one: a copy of itself, as `fork` does on Linux.
The parent waits for it and learns how it ended.

## This ticket's contract

| `a7` | Call | Result |
|---|---|---|
| 220 | `clone(17, 0, 0, 0, 0)` | starts a copy; returns the child's number to the parent and 0 to the child |
| 260 | `wait4(number, address, options, 0)` | waits until the child with that number has ended (`-1`: any child), writes its status as a 32-bit number, forgets the child, and returns its number |
| 172 | `getpid()` | the program's own number, above 0 |
| 173 | `getppid()` | its parent's number |

- **The child is a full copy** at the moment of the call: memory, stack and all
  registers but `a0`. After that, neither sees what the other writes.
- **Status:** a program that called `exit(code)` gives the lowest 8 bits of the
  code times 256; one that was stopped gives the signal's number (4, 5 or 11).
- `options` 1 (`WNOHANG`) does not wait: if the child still runs, the result is
  0. With `options` 0 the parent is not ready while it waits.
- `wait4` for a number that is not a child of this program, or for `-1` without
  any child, gives -10.
- A child may start children of its own.
- **Only programs that `init` started get an `exit` or `killed` line.** Children
  end silently, and what they print has the parent's name.
- A child's memory is free again once its parent has waited for it.

## What the acceptance suite does

8 boots, each with 2 to 5 programs; five boots use `run`, three `together`. A
program does 2 to 5 of these: starts a child that prints lines, spoils its
memory and ends or is stopped, then looks at its own memory; starts up to 8
children that compute at the same time, changes its memory meanwhile, and waits
for them by number in any order, or for any; starts a tree of children three
levels deep; starts up to 90 children one after the other; asks for a running
child with `options` 1; waits without a child; compares the numbers.

Every program waits for all its children, no boot has more than 60 programs at
the same time, and they use less than 90 MiB with a stack of 1 MiB each if
you copy only what a program uses.

When done: create `/workspace/READY`.
