# Ticket 9 — Shared memory

Messages copy. For large data, programs share pages instead: both see the same
memory. The kernel only has to set it up and to know when the last one has let
go of it.

## This ticket's contract

`mmap(0, length, protection, 0x21, -1, 0)` makes a **shared** area. It works like
the private areas of ticket 7 (`0x22`), with these differences:

- **A child shares it.** After `clone`, parent and child have the same pages at
  the same address: what one writes, the other reads, at once and in both
  directions. This holds for children of children too.
- **Also for pages nobody has touched yet.** Whoever touches a page first, all
  see the same page.
- **Everything else stays private**: other areas, data and stack are copied, as
  before.
- **Protection and holes are each program's own.** `mprotect` or `munmap` in one
  program changes nothing for the others: they keep the page and its contents.
- **The memory is free again when the last program has given it back** or ended.

Shared areas are at most 1 MiB, so you may give them memory at once. Linux has
these calls: `qemu-riscv64` answers for them.

## What the acceptance suite does

8 boots: five `run` 2 to 5 programs, three start 2 or 3 `together`. A program has
one or two shared areas and a private one, of up to 60,000 bytes. Two or three
times it starts a child that reads, writes, protects or gives back parts of them
and may end with a forbidden access; then the parent reads all it still has. Some
count in turn with a child through one shared page, with `sched_yield` while they
wait. Some share up to 1 MiB with a child, up to 100 times.

When done: create `/workspace/READY`.
