# Proposal: sdb-os, a microkernel that ends by running a 3D game

Drafted 2026-12-24. Status: **chosen by the operator on 2026-12-24 (DECISIONS
#53): the microkernel, with the 3D game as its last ticket; tickets 0-4 first.**

## TL;DR

- The model writes a small **microkernel** in Rust, without the standard library
  or crates, for a 64-bit RISC-V machine in QEMU.
- **Linux is the reference.** The harness makes ordinary RISC-V programs from a
  seed, runs them on Linux and on the model's kernel, and compares output and
  exit codes. It is what SQLite is for sdb-sql.
- The **3D game is the last ticket**: a game of ours runs as a program on the
  model's system, and every pixel must match the same game on Linux.

## Why not the game alone

| | Microkernel | 3D game or engine |
|---|---|---|
| Exact reference | Linux, free | none: we would write a full engine and rule on every rounding |
| What can be graded | output, exit codes, isolation, crashes, speed | pictures and rules we invent; "is it fun" cannot be graded |
| Later tickets lean on earlier ones | strongly: memory, processes, messages, servers | less: sound, menus and levels stand alone |
| Faults to inject | kill a server, cut the power, hostile programs, no memory | few |
| Speed measured without noise | yes, counted instructions | only if it runs in the same emulator |
| Nice to show | dull until the end | very |

A grader without an outside reference is the main risk. The SQL grader had one,
and its rules still took from 2026-10-26 (`.41`) to 2026-12-07 (`.56`) to settle.
Ending on the game keeps the part people want to watch: one picture or clip per
model, from its own operating system.

## What was tried ($0, 2026-12-24)

In a throwaway container without network, QEMU 7.2, no KVM
(`/home/ubuntu/sdb-os-spike/`):

- a kernel of 20 lines builds in 0.3 s, and boots, prints and powers off in under
  0.1 s;
- with `-icount`, repeated runs execute exactly the same number of instructions,
  so a speed score does not depend on the host's load;
- a static RISC-V program on QEMU's Linux emulation gives Linux's own answers,
  error codes included (bad file 9, bad pointer 14);
- a fixed-point 3D maze gives the same picture, byte for byte, on the bare kernel
  and on Linux, for three seeds.

Later the same day: one binary gives the same output and exit code on Linux and
on a small reference kernel, for tickets 0-4 (`docs/rounds/143.md`). Not tried
yet: a disk, several cores.

## The contract, in short

- The harness gives the boot stub, the linker script, the QEMU command and the
  list of system calls. Ticket 0 must not be a test of knowing magic numbers.
- Programs are the harness's: static RISC-V binaries. The ordinary calls (`write`,
  `read`, `exit`, `mmap`, ...) use Linux's numbers and errors, so the same binary
  runs on Linux. The message calls are our own, with rules in the ticket.
- It must really be a microkernel: the console, the file system and the disk
  driver are programs. That is graded by behaviour: the harness kills one, or
  swaps the file server for its own, and the kernel must carry on.
- Money, phases, repair rounds, lite variants and the board work as in sdb-sql.

## A first ladder: 20 tickets, 4 phases

| Phase | Tickets | Graded by |
|---|---|---|
| 1 Core (order changed in round 143) | 0 boot and list the bundle; 1 run programs in turn; 2 a wrong access stops only its program; 3 bad calls and bad pointers; 4 several programs share the processor | Linux; the harness's memory probes |
| 2 Processes (changed in round 144) | 5 programs that sleep; 6 start a copy, wait, exit codes; 7 memory on request; 8 messages; 9 shared memory and rights; 10 a partner that dies | Linux; message rules checked by a model of the queue |
| 3 Servers | 11 console server; 12 file server in memory; 13 pipes; 14 disk driver as a program; 15 files that survive a restart | Linux; the disk image read back |
| 4 Hard | 16 power cut during writes; 17 a killed server comes back; 18 hostile programs and no memory left; 19 four cores; **20 the 3D game**, pixel-exact, within an instruction budget | acknowledged writes; the scripted scenario; Linux, pixel by pixel |

(21 tickets with number 0, as in sdb-sql.)

## Risks

1. **Known material.** xv6, rCore and "Writing an OS in Rust" are in every
   model's training data. Our own message rules, seeded programs and the
   servers-as-programs check keep a copied tutorial from passing past phase 1.
2. **All or nothing at the start.** A kernel that does not boot shows nothing.
   The boot stub, a panic printer and QEMU's trap log are given; the pilot
   measures ticket 0 first.
3. **We need our own correct kernel.** Linux answers what a program should print;
   it does not show that the grader accepts a good microkernel. A reference
   kernel that passes all tickets must be written, as sdb-sql has `ref_server.rs`.
   This is the largest piece of work.
4. **Four cores.** With `-icount`, QEMU runs the cores in turn, so it repeats but
   hides real races. Ticket 19 needs runs without it, which can be flaky.
5. **The SQL season must not move.** One `RULES_VERSION`
   (`src/report/rules.rs:1046`), one active campaign (`src/campaign.rs:491`) and
   one sandbox image serve sdb-sql today, and `campaigns` is a grader path. The
   new campaign needs its own rules version, grader key and image first.

## Order

1. **A campaign has its own rules, key and image** (tooling; no change for `.56`).
2. **Phase 1 only:** the contract, tickets 0-4, the program generator, the Linux
   runner and a reference kernel for those five.
3. **Pilot:** one phase each for a top, a middle and a weak model, at most $0.99
   each. Go on only if they separate and the failures are the models' own.
4. Phases 2-4, one at a time, each with its reference and its seen-failing
   kernels.

## Decided

- The product: a microkernel, with the 3D game as its last ticket (#53).
- The pilot's three models and its go-ahead: DECISIONS #68 (2026-12-28).
