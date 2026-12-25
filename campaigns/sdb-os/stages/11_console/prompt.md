# Ticket 11 — A console program

So far the kernel prints. In a microkernel that is the work of a program: other
programs still call `write`, and the kernel passes it on as a message.

## This ticket's contract

One new call of this campaign:

| `a7` | Call | Result |
|---|---|---|
| 503 | `provide(service)` | the caller becomes this service; `1` is the console. 0, or -16 if a living program is it already, or -22 for any other number |

**While a program is the console**, a `write(1 or 2, address, length)` of every
*other* program prints nothing by itself. The kernel does a `call` (ticket 8) to
the console program in the writer's name:

- **The message** is four 64-bit numbers, `64, number, 0, 0` (`number` is the 1 or
  2), then the bytes of the write, at most 4064 in one message. `receive` gives
  the writer's number as the sender.
- **The answer** is two 64-bit numbers. The first one says how many bytes the
  console took, or is an error below 0. The second one is not used here.
- **A longer write goes in pieces** of 4064 bytes, one after the other; other
  writers may come in between. If the console takes less than the whole piece,
  the write ends there. The result is the sum of what was taken. If the answer is
  an error, the result is the error, or the sum if there is one already.
- **First the checks**, as before: a number other than 1 and 2 gives -9, a buffer
  that is not all the program's own gives -14, a length of 0 gives 0. The console
  hears nothing of these.
- The writer waits in the same line as programs that `send` or `call`.

And:

- **What the console program itself writes**, the kernel prints, as before.
- **When the console program ends** or is stopped, every write that waits for it,
  taken or not, gives **-5**. From then on the kernel prints again, and another
  program can `provide(1)`.
- The lines `[name] exit 7` always come from the kernel.
- A child does not become the console by `clone`.

## What the acceptance suite does

8 boots `run` 2 to 5 programs, one after the other. A program does 2 to 4 of
these: starts a child that becomes the console and prints the number, the length
and a hash of every message; then it writes up to 8 times, up to 12,000 bytes from
anywhere in a page, to a console that takes everything or only some of it; lets 2 to
4 children write at the same time, up to 6,000 bytes; tries 3 to 6 calls that must
give an error; or lets 2 to 4 children wait for a console that ends, then writes
without one and with a new one. The console program ends when it gets an empty
message.

As in ticket 8, the harness compiles each program a second time for Linux, with
direct function calls in place of the messages, and both must print the same.

When done: create `/workspace/READY`.
