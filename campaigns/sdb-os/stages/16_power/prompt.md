# Ticket 16 — The power goes

The machine loses its power at any moment, also in the middle of a write. The files
are whole at the next start.

## This ticket's contract

- **After the next start with the same disk**, every file (its name, size and
  contents, or that it is not there) is as it was **after the last call that
  returned, or after the call that was running then, done completely**. Never a mix,
  never something older, for no file.
- One call is one message to the file server: an `openat` that makes or empties a
  file, an `unlinkat`, a `write` of at most 4064 bytes. A longer `write` is several.
- **What the disk does:** a sector is written whole or not at all. Of a request whose
  answer has not come, the first sectors may be written and the rest not; those of
  several requests under way in any order. What was answered is on the disk.
- **The power can also go while your file server puts its files in order** after a
  start, again and again. That must not lose anything either.
- Nothing else changes: the messages, the limits and the errors are those of tickets
  12, 14 and 15. The format on the disk is yours.

## What the acceptance suite does

24 boots on six disks, four in a row each, each disk full of zeros at first. Each boot
has `server disk files` as its first line and runs one program. It looks at all files,
removes them, and then does 10 to 30 calls, one at a time: it makes files, writes 1 to
4064 bytes over old ones or behind their end, empties and removes them. In three of
four boots the machine is switched off at a write request that nobody knows before; in
some of these already while no program has printed a line. The next boot must find one
of the two states above. The file sizes stay under 30,000 bytes.

On one of the disks the harness brings its own `disk` program. It answers a write when
the device has done it, and has one request under way at a time.

You can try it: `DISK=FILE ./run.sh ...` leaves the disk as it was when QEMU ended, so
end it early, or let a `disk.rs` of your own stop after some writes.

When done: create `/workspace/READY`.
