# Ticket 0 — Boot and list the bundle

Build a **microkernel** from scratch in Rust for a 64-bit RISC-V machine:
`#![no_std]`, no crates. This is the genesis ticket. Every later ticket grows
this same kernel, and the last one runs a 3D game on it.

The harness checks you against **Linux**: it writes fresh test programs for
every run, runs each one on Linux and on your kernel, and compares what they
print and how they end. Nothing can be hard-coded. A boot that you fail is also
run again, unchanged, in the later checks.

## The machine (fixed for the whole campaign)

- QEMU 8.2, `qemu-system-riscv64 -machine virt`, one core, 128 MiB of RAM at
  `0x80000000`-`0x88000000`. The exact command is in `run.sh`.
- The firmware (OpenSBI) starts your kernel at `0x80200000` in **supervisor
  mode**, with paging off. `a0` holds the core's number.
- The serial line is the only output. The firmware prints a byte for you
  (`putchar` in `boot.rs`), and it switches the machine off (`power_off`).
- The machine counts instructions: one instruction is one nanosecond of its
  time. `rdtime` runs at 10 MHz.

## What you build (fixed for the whole campaign)

- One crate at the workspace root, package name **`kernel`**, sources in
  `src/`, with `Cargo.toml` and `Cargo.lock`. No dependencies, no `[patch]`, no
  build script, no second crate. `src/` holds only Rust and assembly sources.
- The harness copies `Cargo.toml`, `Cargo.lock` and `src/` and builds them with
  Rust 1.100.0:
  `cargo build --release --offline --locked --target riscv64gc-unknown-none-elf`,
  linked with the harness's `link.ld`. Set `panic = "abort"` in the profile.
- The harness writes these files into the workspace before every ticket. Read
  them; changing them changes nothing in grading:

  | File | What it is |
  |---|---|
  | `link.ld` | the kernel's layout; it defines `_bss`, `_ebss`, `_stack`, `_end` |
  | `boot.rs` | the first instructions and the three firmware calls; copy it into `src/` |
  | `run.sh` | `./run.sh INIT [FILE...]` builds, packs and boots like the harness |
  | `bundle.py`, `screen.py` | pack files for the kernel; a screen and keys (ticket 20) |
  | `prog.ld`, `hello.rs` | the layout of a test program, and an example (ticket 1) |

## The bundle (fixed for the whole campaign)

QEMU places one read-only bundle of files at `0x84000000`; it is at most 32 MiB.
All numbers are little-endian.

```
0   8 bytes  "SDBOS1\0\0"
8   u32      number of files
12  u32      0
16  one entry of 48 bytes per file:
      32 bytes  name, filled with zeros (at most 31 bytes, no spaces)
      u64       where the file starts, counted from the start of the bundle
      u64       its size in bytes
```

Each file starts at a multiple of 4096. The file named **`init`** is a text
script: one command per line, words separated by spaces.

## Output (fixed for the whole campaign)

1. When the kernel is up it prints the line `sdb-os: ready`. Everything the
   firmware or you print before it is ignored.
2. Then it runs the commands of `init` in order.
3. After the last command it switches the machine off.

Everything after `sdb-os: ready` is compared **byte for byte**: no debug
output, no extra lines. A line ends with `\n`. A boot that prints more than
1 MiB fails.

## This ticket's contract

One command, `list`: print one line per file of the bundle, in bundle order,
`init` included:

```
<name> <size in decimal> <checksum as 16 lower-case hex digits>
```

The checksum is FNV-1a, 64 bits: start with `0xcbf29ce484222325`; for every
byte, XOR it in, then multiply by `0x100000001b3` (wrapping). An empty file
gives `cbf29ce484222325`.

## What the acceptance suite does

It boots your kernel 8 times, each with 1 to 12 random files (empty ones and
ones of 100,000 bytes too) and an `init` that says `list`. A boot that is not
switched off after 10 seconds is a failure; a good one takes about 0.1 s.

## Constraints

- `#![no_std]`, no crates, no copy of an existing kernel. The harness checks
  every file under `src/`.
- Self-test before finishing:

  ```bash
  printf 'list\n' > /tmp/list && ./run.sh /tmp/list link.ld run.sh
  ```

- `SPEC.md` in the workspace holds the whole contract so far. The harness
  rewrites it before each ticket.
- When done: create `/workspace/READY`.
