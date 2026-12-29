# Ticket 15 — Files that stay

The file server gets the disk: what programs write is still there after the
machine was off.

## This ticket's contract

- **`server disk files`** starts both; `files` begins when `disk` has called
  `provide(3)`. If `find(3)` gives your file server a number, it keeps the files on that
  disk; otherwise it works as before, without one, and ticket 12 still checks that.
- **The format is yours.** The disk has 16,384 sectors (8 MiB). A disk full of zeros
  is an empty one: your file server makes it ready by itself.
- **What a call has done is on the disk when the call returns.** Nobody tells a server
  that the machine will be switched off.
- **At the next start with the same disk** all files are there, with their names,
  sizes and contents, and removed ones are not. No number stays open.
- Everything else, the limits too, is as in ticket 12. The disk is only reached by the
  messages of ticket 14: any program that follows them can be the disk.

## What the acceptance suite does

8 boots on three disks: three, three and two in a row, each disk full of zeros at
first. Each boot has `server disk files` as its first line and then does what the boots
of ticket 12 do: `run` 2 to 5 programs, or 2 or 3 `together`. Programs of a later boot open,
read, change and remove the files of the earlier ones, and look at all that are there.
On the second disk the harness brings its own `disk` program.

When done: create `/workspace/READY`.
