# Ticket 22 — Copies that share memory

A child is still a full copy of its parent (ticket 6), but copying memory that nobody
changes is waste. From now on a page has one place in memory for all copies of a program,
until one of them writes to it.

## This ticket's contract

- **After `clone` parent and child use the same pages of their areas.** The first one that
  writes to a page gets a page of its own; nobody else sees the change. This holds for
  copies of copies.
- **A page that only one program still has is its own**: a write needs no new memory then.
- **Reading costs nothing.** A page of an area that was never written holds zeros and takes
  memory only when somebody writes to it, also when it was read before.
- **What the kernel writes for a program counts as its writing**: the results of
  `clock_gettime`, `read`, `wait4`, `pipe2`, `receive` and the others go into the page of
  the program that called, and nobody else sees them.
- **Rights are each program's own**, as before. A page may be shared by two programs and be
  read-only, forbidden and writable again in one of them. Forbidden accesses still end the
  program with signal 11.
- Shared areas (`0x21`, ticket 9) stay shared.
- **When there is no memory left** for a program that writes to a page of an area, it is
  ended with signal 9 (ticket 18), also when it had that page together with others.
  Ticket 18's promise for what a program has written before a `clone` now holds for its
  code, data and stack: these you may copy at `clone`, as before.

| `a7` | Call | Result |
|---|---|---|
| 233 | `madvise(address, length, 4)` | the pages are given back, the area stays: they read as zeros; returns 0 |

It changes nothing for other programs that have these pages. A length counts up to the end
of its last page. An address that is not a multiple of 4096: -22. Length 0: 0.

## What the acceptance suite does

**This is measured by memory, not by time.** The machine has 128 MiB. No boot needs more than
50 MiB, with 1.3 MiB for each program, if only pages are copied that somebody writes to. If
`clone` copies all, six of the eight need at least 130 MiB, and it fails there.

8 boots. Six `run` 2 programs. Each does two of these, and two of those below:

- writes to all of up to 30 MiB, then starts up to 9 children that all exist at the same
  time; each child and the program write to some pages and check all of them; or a child
  starts a child, up to 9 deep;
- reads every page of an area of up to 256 MiB, itself and with `write`;
- up to 12 times writes to 23 MiB and gives it back with `madvise`; up to 12 times starts a
  child that ends, and writes to all of its 30 MiB again;
- up to 7 children write to all of their copies of 30 MiB, more than there is: the kernel
  may end them, but not the program, and its memory stays as it is.

Two boots start 3 programs `together`. They have areas of up to 200 pages that parent and
child share: the kernel writes into them, `mprotect` changes them, `madvise` gives them
back, and shared areas lie beside them.

When done: create `/workspace/READY`.
