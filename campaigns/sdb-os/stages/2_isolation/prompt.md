# Ticket 2 — A wrong access stops only its program

A program that does something it must not do is stopped, and the kernel goes on
with the next one. Linux ends such a program with a signal; you print the
signal's number.

## This ticket's contract

When a program is stopped, print this line instead of its `exit` line:

```
[<name>] killed <signal>
```

| What the program did | Signal |
|---|---|
| loads, stores or jumps to an address that is not its own | 11 |
| stores into its code or its read-only data | 11 |
| jumps into its data or its stack | 11 |
| runs out of stack | 11 |
| runs an illegal instruction, or one only the kernel may use | 4 |
| runs `ebreak` | 5 |

- What it printed before stays printed. Nothing of it runs afterwards.
- The segment flags of the program file decide what is readable, writable and
  executable: code is not writable, data is not executable.
- **No kernel memory is reachable from a program, at any address**: not the
  kernel, the bundle, the devices, the page tables or another program's memory.

## What the acceptance suite does

Two boots sweep the address space with about 35 programs each: every one tries
one load, store or jump (address 0, the kernel, the bundle, the devices, both
ends of the address space, random places between 1 GiB and 256 GiB) or one of
the other cases of the table. Six boots mix ordinary programs, as in ticket 1,
with ones that end in a wrong access.

When done: create `/workspace/READY`.
