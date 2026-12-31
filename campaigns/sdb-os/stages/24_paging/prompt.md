# Ticket 24 — More memory than the machine has

Programs may now hold more memory than the machine has: pages that don't fit are on the disk,
and come back when somebody touches them. No program notices, it only takes longer. The
kernel still knows no disk: a program of yours moves the pages.

## This ticket's contract

No new calls for programs. In the boots of this ticket

- the first line is **`server disk swap`**: ticket 14's disk driver, then your new program
  `servers/swap.rs`, one file, built like `servers/files.rs`. It finds the disk with 504 and
  talks to it as ticket 14 says; it has the whole disk, which is full of zeros at first.
  Nobody else uses the disk.
- **How kernel and `swap` talk to each other is yours.** The numbers 520 to 529 are free for
  calls between them, and `provide(5)` for `swap` to say that it is ready. Other programs
  are not to get anywhere with these.
- the bundle has a file `big`, about 60 MiB: so the machine has 64 MiB for kernel and
  programs, and 1 or 2 more above the bundle.

What has to be true:

- **Memory from `mmap`** (`flags` 0x22) can go to the disk, also what copies share after `clone`.
  Code, data, stacks, shared memory (0x21), page tables and all of a server may stay.
- **The kernel's own accesses count too**: buffers, names, results and `futex` words that a
  call points to can be on the disk, one part here and one there.
- A page comes back with the bytes and the rights it had, also if `mprotect` changed the
  rights while it was away. After `munmap` or `madvise(.., 4)`, or when the last program that
  had it has ended, its place on the disk is free again.
- Programs that wait for a page don't hold up the others for good, and need no
  processor time.
- **Only when memory and disk are both full** does a program end for want of memory, with
  `killed 9` as in ticket 18: the one that asks for more. The others keep what they have.

## What the acceptance suite does

8 boots, **two of them with the harness's own `disk`**: five `run` 1 to 3 programs, three
start 2 or 3 `together`. The programs of a boot hold at most 76 MiB from `mmap` at the same
time, in numbers that nothing makes smaller; the disk has 16 to 40 MiB: room for what the
memory cannot hold, but not for all. Not everything is read one after the other: a machine
that moves a page for every 4 or 5 accesses is fast enough. A program

- fills up to 75 MiB, then reads and changes pages here and there; three such programs one
  after the other move more to the disk than it has room for, the last one alone: what is in
  memory again needs its place there no more;
- fills some, and 2 or 3 children write to most of their copies and look at them, twice;
- keeps some in use while other areas are filled and given back over and over, also more in
  all than the disk has;
- uses addresses in such areas for `write` and `read` on a pipe, `clock_gettime`, `wait4` and
  `rt_sigprocmask`, protects single pages, starts children all the while;
- in one boot, with a disk of 10 MiB, has a child that wants more than memory and
  disk together, while the program looks at its own pages.

One boot may take 30 seconds.

When done: create `/workspace/READY`.
