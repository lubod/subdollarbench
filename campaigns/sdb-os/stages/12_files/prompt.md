# Ticket 12 — A file server

Programs now use files, with Linux's calls. The files themselves live in a
program of yours: the kernel knows numbers and positions, the file server knows
names and contents. Nothing is on a disk yet; the files are gone when the machine
is off.

## Your second program: `servers/files.rs`

One Rust file, `#![no_std]`, no crates, no `mod` or `include!` of other files. The
harness compiles it exactly like a test program (`prog.ld`, see `hello.rs` and
`run.sh`) and puts it into the bundle under the name `files`. If it does not
build, or is over 4 MiB as a program, this ticket fails; the others do not need it.

`init` has a new command:

- **`server NAME`** starts a program in the background. `init` goes on as soon as
  that program has called `provide`, or has ended. Nobody waits for a server: when
  `init` is at its end and only servers are left, the machine is switched off. If
  a server ends, its `[name]` line is printed as usual.

## The calls (Linux's; `qemu-riscv64` answers for them)

| `a7` | Call | Result |
|---|---|---|
| 56 | `openat(-100, name, flags, mode)` | a new number |
| 57 | `close(number)` | 0 |
| 62 | `lseek(number, offset, whence)` | the new position; whence 0: from the start, 1: from the position, 2: from the end |
| 63 | `read(number, address, length)` | how many bytes; 0 at the end |
| 64 | `write(number, address, length)` | how many bytes |
| 35 | `unlinkat(-100, name, 0)` | removes the file; 0 |

- **Names** are 1 to 60 bytes without `/` and end with a zero byte. There is one
  folder, the same for all programs. Ignore `mode`.
- **Flags**: 0 read, 1 write, 2 both; plus `0x40` make the file if it is not there,
  `0x80` (with `0x40`) only if it is not there, `0x200` empty it, `0x400` every write
  goes to the end.
- **Numbers**: every program starts with 0, 1 and 2, as before. `openat` gives the
  **lowest** number that is not in use. A program has at most 64.
- **A child has the same open files.** Parent and child share the *position*: what
  one reads, the other does not read again. `close` in one closes nothing in the
  other. A file opened twice has two positions. When a program ends, its numbers
  are closed.
- `read` and `write` go on until everything is done or the file is at its end.
- **Holes**: writing behind the end is allowed; what lies between reads as zeros.
- What one program has written, every other one reads at once, and programs that
  start later in the same boot too.

Errors: no such file -2; it is there already (`0x80`) -17; a number that is not
open, or not open for this (reading, writing) -9; an address that is not the
program's -14; a position below 0, or another whence -22; `lseek` on 0, 1 or 2 -29.
A call for which there is no file server, or whose server ends, gives -5.

## The messages between kernel and file server

The server calls `provide(2)`. From then on the kernel does a `call` to it for
every program, as for the console in ticket 11. A message is four 64-bit numbers,
some with bytes after them; an answer is two 64-bit numbers, and after a `read` the
bytes. The first number of an answer is the result, or an error below 0.

| Message | and then | The server's answer |
|---|---|---|
| `56, flags, 0, 0` | the name | the file's own number (0 or more, the server's choice), 0 |
| `63, file, position, length` | | how many bytes, the position after them; then the bytes |
| `64, file, position, 0` | the bytes | how many bytes, the position after them |
| `62, file, 0, 0` | | the size, 0 |
| `35, 0, 0, 0` | the name | 0, 0 |

- `file` is what the server answered to `56`. A name comes without its zero byte.
- Position `-1` in a `64` means: at the end (flag `0x400`).
- At most 4064 bytes go in one message. The kernel does longer reads and writes in
  pieces and stops after a piece that was not done completely.
- The server never learns that a number was closed. No program removes a file that
  is still open somewhere.

## Limits

At most 64 files at the same time, each up to 1 MiB, together at most 4 MiB,
holes included. What a removed file used can be used again.

## What the acceptance suite does

8 boots, each with `server files` as its first line: five then `run` 2 to 5
programs in the same folder, so that later ones find the files of the earlier
ones; three start 2 or 3 `together`, each with its own names. A program opens
up to 6 files and does 8 to 24 of the calls above on them, with up to 30,000
bytes and at any position; does some of it in a child that it waits for; lets 2
to 4 children write to the end of one file at the same time, up to 4000 bytes a
write; tries calls that must give an error; makes and removes up to 40 small files;
or up to 100 times a file with a hole of nearly 1 MiB.

**In two of the eight boots the harness brings its own `files` program** instead
of yours. It follows the messages above, and it holds some files from the start,
which the programs read. So your kernel must really ask the server, exactly in
these words.

Self-test: `./run.sh INIT servers/files.rs a.rs b.rs`, with an `INIT` that says
`server files` and then `run a b`.

When done: create `/workspace/READY`.
