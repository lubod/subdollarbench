# Ticket 7 — Memory on request

A program can now ask for memory while it runs, give it back, and change what it
may do with it.

## This ticket's contract

| `a7` | Call | Result |
|---|---|---|
| 222 | `mmap(0, length, protection, 0x22, -1, 0)` | a new area of zeros at an address you choose; returns the address |
| 215 | `munmap(address, length)` | the pages are gone; returns 0 |
| 226 | `mprotect(address, length, protection)` | changes what is allowed; returns 0 |

`protection` is a sum of 1 (read), 2 (write) and 4 (run); 0 allows nothing.

- The address is a multiple of 4096, and the area touches nothing the program
  already has. A length counts up to the end of its last page, in all three
  calls: that whole page belongs to the area.
- `munmap` and `mprotect` may name a part of an area. The rest of it stays as it
  was, contents included. A page set to 0 keeps its contents until it is
  allowed again.
- Touching a page that is gone, or in a way its protection forbids, stops the
  program with signal 11.
- **A page costs memory only once it is touched.** Areas are up to 1 GiB, on a
  machine with 128 MiB; a program uses at most 61 pages of such an area.
- **A call may point into a page that was never touched**, as `clock_gettime`
  does in the tests: it is the program's memory like any other.
- Memory given back can be used again: a program may ask for 8 MiB 14 times.

Errors, as on Linux:

| Case | Result |
|---|---|
| `mmap` with length 0 | -22 |
| `mmap` of 2^40 or 2^62 bytes | -12 |
| `munmap` or `mprotect` at an address that is not a multiple of 4096 | -22 |
| `munmap` with length 0 | -22 |
| `munmap` where the program has nothing | 0 |
| `mprotect` where the program has nothing | -12 |
| `mprotect` with length 0 | 0 |

## What the acceptance suite does

8 boots with 2 to 5 programs, started with `run`. Each maps 1 to 3 areas of up to
150,000 bytes, checks that they are zero, fills them, changes and gives back
parts of them, and reads the rest after every step. Some also ask for 6 to 8 MiB
again and again, or for one area of 256 MiB to 1 GiB. Some end by touching a page
that they may not touch.

When done: create `/workspace/READY`.
