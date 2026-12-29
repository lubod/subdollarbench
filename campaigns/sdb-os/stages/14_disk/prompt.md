# Ticket 14 — A disk driver

The machine gets a disk. In a microkernel its driver is a program like any other:
the kernel gives it the device's registers, memory that the device can reach, and
its interrupts, and knows nothing about disks.

`DISK=FILE ./run.sh ...` starts the machine with this file as its disk (a multiple
of 512 bytes). Without it there is none, as in the tickets before.

## New calls of this campaign

| `a7` | Call | Result |
|---|---|---|
| 503 | `provide(3)` | the caller is the disk |
| 504 | `find(service)` | the number of the living program that is this service (1 console, 2 files, 3 disk); -3 if none is; -22 for another service |
| 505 | `device(1)` | the disk's 4096 bytes of registers become part of the program's memory, to read and to write; their address |
| 506 | `dma(length, address)` | new memory, as from `mmap`, whose pages lie side by side in the machine; its address. Where it begins **for the device** is written to `address` (64 bits) |
| 507 | `interrupt(1)` | waits until the disk has raised its interrupt; 0 |

- **Only for programs that `init` started with `server`**: anybody else gets **-1**
  from 505, 506 and 507, whatever the arguments.
- 505 and 507 for another device than 1: -22. 505 while a living program has the
  device: -16. 507 by a server that does not have it: -1.
- 506: a length of 0 or over 65,536: -22; an address that is not the program's: -14.
  One program asks for at most 1 MiB.
- **An interrupt that came before the call counts**: 507 then returns at once. The
  kernel lets the disk interrupt again only when the program calls 507 the next
  time, so the program first answers the device (register `0x64`).
- Who waits in 507 uses no processor time.
- **When the driver ends**, the kernel resets the device (0 to register `0x70`)
  before anybody else gets its memory.
- A driver does not `clone` itself.

`server a b` starts `b` when `a` has called `provide` or has ended.

## The interrupt controller (PLIC), for the kernel

All 32 bits wide; the disk is interrupt **1**.

| Address | |
|---|---|
| `0x0c000004` | priority of interrupt 1: write 1 |
| `0x0c002080` | what may interrupt core 0 in supervisor mode: write `1 << 1` |
| `0x0c201000` | threshold: write 0 |
| `0x0c201004` | read: the number of the waiting interrupt, or 0; it is now taken. Write the number back: the device may interrupt again |

It arrives as `scause` `0x8000000000000009` if bit 9 of `sie` is set; `wfi` ends for
it as for the timer.

## The disk (virtio, version 2), for the driver

Registers at `0x10001000`, all 32 bits wide:

| Offset | |
|---|---|
| `0x00`, `0x04`, `0x08` | read `0x74726976`, 2, and 2 for a disk (0: no disk) |
| `0x20`, `0x24` | the features you want, 32 bits at a time; which 32 bits (0 or 1) |
| `0x30`, `0x34`, `0x38` | which queue; its largest size (read); its size |
| `0x44` | 1: the queue is ready |
| `0x50` | write the queue's number: there is something new in it |
| `0x60`, `0x64` | why it interrupted; write the same bits here to answer |
| `0x70` | status; 0 resets the device |
| `0x80`/`0x84`, `0x90`/`0x94`, `0xa0`/`0xa4` | where the three parts of the queue are for the device: low and high half |
| `0x100`/`0x104` | the number of sectors: low and high half |

To begin: status 0, then 1, then 3; features `0` for half 0 and `1` for half 1;
status 11, which must still read with bit 8 set; choose queue 0, set its size (8
is enough), the three addresses, ready; status 15.

The three parts of a queue of `n` (all in memory from 506, zeros at first):

1. **Descriptors**, `n` times 16 bytes: address for the device (64 bits), length (32),
   flags (16; 1: goes on with `next`, 2: the device writes here), `next` (16).
2. **What you ask**: flags 0 (16), a counter (16), then `n` times 16 bits. Put the
   first descriptor's number at place `counter % n`, then add 1 to the counter, then
   write `0x50`.
3. **What is done**, at an address that is a multiple of 4: flags (16), a counter
   (16), then `n` times two 32-bit numbers. The counter grows by 1 for each request
   that is done.

A request is three descriptors, one after the other: 16 bytes for the device to
read (32 bits: 0 read, 1 write; 32 bits 0; 64 bits: the first sector), the data, and one
byte that the device writes (0: it went well). Put a `fence` between the steps.

## Your third program: `servers/disk.rs`

One file, built like `servers/files.rs`; its name in the bundle is `disk`. It calls
`provide(3)` when it is ready. A sector has 512 bytes. Other programs find it with
504 and `call` it:

| Message | and then | The answer |
|---|---|---|
| `62, 0, 0, 0` | | the number of sectors, 0 |
| `63, sector, count, 0` | | `count`, 0; then the bytes |
| `64, sector, count, 0` | the bytes | `count`, 0 |

Four 64-bit numbers in a message, two in an answer. `count` is 1 to 7. Anything else,
or a sector that the disk doesn't have: -22, and nothing is read or written. The
answer to a `64` comes when the device has written it.

## What the acceptance suite does

8 boots with a disk of 64 to 4096 sectors that is full of bytes, each with `server
disk` as its first line: five then `run` 2 to 5 programs, three start 2 or 3
`together`, each on its own part of the disk. A program reads and writes sectors,
copies some, lets 2 to 4 children do it at the same time, and tries calls that must
give an error. After the machine is off, **the whole disk** must be what Linux makes
of the same calls on a file.

**In two of the eight boots the harness brings its own `disk` program** instead of
yours, so your kernel must do exactly what is written here.

When done: create `/workspace/READY`.
