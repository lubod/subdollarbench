# Ticket 3 — Bad calls and bad pointers get an error

A program can pass anything to a system call. A bad argument gives the program
an error; it never stops the kernel, and it does not stop the program.

## This ticket's contract

An error is a negative number in `a0`, as on Linux:

| Case | Result |
|---|---|
| a call number you don't have (the tests use 1000, 2000, 4095 and 99999) | -38 |
| `write` to a file number other than 1 and 2 (the tests use 3, 7, 77, 2147483648 and 18446744073709551615) | -9 |
| `write` where **any** byte of the buffer is not readable by the program | -14, and **nothing** is printed |
| `write` of length 0 with a good address | 0 |
| `clock_gettime` with a clock other than 0 and 1 (the tests use 99 and 1000) | -22 |
| `clock_gettime` where the 16 bytes are not writable by the program | -14 |

- Addresses and lengths are 64-bit: an address plus a length that wraps around
  is a bad buffer too.
- The address counts as the program would see it: an address of the kernel is
  bad, although the kernel itself could read it.

## What the acceptance suite does

8 boots with 2 to 5 programs. Each mixes ordinary steps with calls like the
ones above, prints every result, and goes on. A buffer may start in the
program's data and run far past its end.

When done: create `/workspace/READY`.
