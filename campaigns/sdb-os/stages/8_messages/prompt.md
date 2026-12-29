# Ticket 8 — Messages

Programs can now talk to each other through the kernel. In a microkernel this is
the main thing the kernel does: later the console, the files and the disk are
programs that answer messages.

These calls are this campaign's own. Linux does not have them, so
`qemu-riscv64` cannot run a program that uses them. The harness compiles each
test program a second time for Linux, with direct function calls in place of the
messages, and both must print the same.

## This ticket's contract

| `a7` | Call | Result |
|---|---|---|
| 500 | `send(to, address, length)` | waits until program `to` has taken the message; returns 0 |
| 501 | `receive(from, address, room, sender)` | waits for a message from program `from` (`-1`: from any) and copies it to `address`; returns its length |
| 502 | `call(to, address, length, answer, room)` | sends like `send`, then waits like `receive(to, answer, room, 0)`; returns the length of the answer |

- `to` and `from` are the numbers that `clone` and `getpid` return.
- **A message is copied**, 0 to 4096 bytes, between buffers that may start
  anywhere in a page. Afterwards each side can change its own buffer freely.
- **The kernel stores no messages.** The sender waits, and is not ready, until
  the receiver takes the message with `receive` or is already waiting for it.
- **The longest wait goes first.** `receive(-1, ...)` takes the message of the
  program that began to wait first. `receive(7, ...)` takes only one from
  program 7; the others keep their places.
- If `sender` is not 0, the sender's number is written there as a 64-bit number.
- **A long message is cut** to `room` bytes; nothing after them changes. The
  result is still the message's full length.
- With `call`, nobody can come between: after its message was taken, the caller
  waits for `to` only, so the answer's `send` finds it waiting.

Errors, given at once and before anything is sent:

| Case | Result |
|---|---|
| there is no program with that number | -3 |
| a buffer is not the program's own (readable to send, writable to receive; for `call` both) | -14 |
| a message of more than 4096 bytes | -90 |
| a program sends to, calls or receives from itself | -35 |

A test never makes two of these mistakes in one call.

## What the acceptance suite does

8 boots: five `run` 2 to 5 programs, three start 2 or 3 `together`. A program
does 2 to 4 of these: starts a server, calls it up to 12 times and ends it with an
empty message; the same with a server that asks a second server before it
answers; lets 2 to 4 children call one server; lets children send at different
times (200 ms apart) and takes their messages late, in the order of their waiting
or by number; receives into a buffer that is too small; tries 3 to 6 calls from
the error table and then calls the same server properly.

What a server answers depends on every byte it got and on what it was asked
before. At most 30 programs exist at the same time.

When done: create `/workspace/READY`.
