# Ticket 4 — Several programs share the processor

Until now one program ran at a time. Now the timer takes the processor away
from a program, so that several run side by side.

## This ticket's contract

A new `init` command, `together <name> <name> ...`: start all the programs, let
them share the processor, and go on with the next command when all have ended.

- A program runs for **at most 10 ms** (10 million instructions) while another
  one is ready. It need not make any call for the switch to happen.
- Every program sees its own registers and memory only, as if it ran alone.
- One `write` of at most 256 bytes appears in one piece: lines of different
  programs may alternate, but they never mix.
- The `exit` and `killed` lines are as before, each when its program ends.

## What the acceptance suite does

8 boots, each with 2 to 5 programs. Each prints one line at once, then computes
for at least 40 ms and prints six more. Each program's own lines must be Linux's, in order,
and no program may end before every other one has printed its first line.

When done: create `/workspace/READY`.
