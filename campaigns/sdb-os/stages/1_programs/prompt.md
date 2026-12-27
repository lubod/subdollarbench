# Ticket 1 — Run programs one after the other

The kernel now runs programs. The same program file also runs on Linux, and
both must print the same and end the same.

## A program (fixed for the whole campaign)

- A static RISC-V ELF64 executable from the bundle (`ET_EXEC`, machine 243),
  linked with `prog.ld`: it starts at `0x10000`, below `0x40000000`. It is not
  relocatable and needs no interpreter.
- Load every `PT_LOAD` segment at its address: the file's bytes, then zeros up
  to the memory size. Two segments never share a page.
- It runs in **user mode**, in an address space of its own (Sv39 is enough).
- It gets a stack of at least 1 MiB. At the start `sp` is a multiple of 16 and
  points to this, as on Linux:

  ```
  sp      argc = 1
  sp + 8  address of argv[0]: the program's name, ending with a zero byte
  then    0 (end of argv), 0 (end of the environment), 0, 0 (end of the vector)
  ```

- All other registers may hold anything, but nothing of another program.

## System calls (fixed for the whole campaign)

`ecall` with the call's number in `a7` and its arguments in `a0`, `a1`, `a2`, ...;
the result comes back in `a0`. **All other registers keep their values.** Numbers,
arguments and errors are Linux's.

| `a7` | Call | Result |
|---|---|---|
| 64 | `write(fd, address, length)` | prints the bytes; `fd` 1 and 2 are both the serial line; returns `length` |
| 93 | `exit(code)` | ends the program |
| 94 | `exit_group(code)` | the same |
| 113 | `clock_gettime(clock, address)` | `clock` 0 or 1: writes seconds and nanoseconds (two 64-bit numbers) since the machine started; returns 0 |

## This ticket's contract

A new `init` command, `run <name> <name> ...`: run the programs **one after the
other**. When a program ends, print one line:

```
[<name>] exit <code>
```

`<code>` is the lowest 8 bits of the argument, in decimal, so `exit(300)` gives
`44`. Free a program's memory when it ends: 60 programs may run in one boot.

## What the acceptance suite does

8 boots, each with 2 to 5 programs compiled for that run. They print lines,
fill every register and check all of them after a call, compute for a while, recurse up to 1,200 levels
(about 400 KiB of stack), check that their zero-filled memory is zero, change
their data, and read the clock, which must move forward.

## Self-test

`./run.sh` compiles a `.rs` file as a program. Compare with Linux:

```bash
rustc --edition 2021 -Copt-level=2 -Cpanic=abort -Clink-arg=-Tprog.ld \
  --target riscv64gc-unknown-none-elf hello.rs -o /tmp/hello
qemu-riscv64 /tmp/hello; echo "exit $?"
printf 'run hello\n' > /tmp/run && ./run.sh /tmp/run hello.rs
```

When done: create `/workspace/READY`.
