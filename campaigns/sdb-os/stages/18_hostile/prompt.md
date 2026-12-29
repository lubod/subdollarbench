# Ticket 18 — Hostile programs

A program may take all the memory, start as many children as it can, and send
nonsense to the kernel and to your file server. Nobody else notices, and when it is
gone everything it took is free again.

## This ticket's contract

- **No memory left.** Areas are still given out as in ticket 7. A program that touches
  a new page of its area when there is no memory left is ended with **signal 9**, as
  Linux does it. Only that one: the program that asks for the page.
- **What a program already has stays its own.** Its code, its data, its stack (1 MiB)
  and every page it has written to, also before a `clone`, never need memory that could
  be missing. The kernel itself never stops for want of memory.
- **No place for a child**: `clone` gives **-11** or **-12**, nothing has changed, and it
  works again when there is room. At least 30 programs fit, as before.
- **`answer`**, a new call for servers:

  | `a7` | Call | Result |
  |---|---|---|
  | 508 | `answer(to, address, length)` | as `send`, but it never waits: if `to` does not wait in a `call` to this program or in a `receive` that takes its message now, the message is lost and the result is **-11** |

- **Your file server hears nonsense**: any program can `send` it any bytes. A message
  that is not one of ticket 12's five (shorter than 32 bytes, another number in front, a
  file number that it never gave) changes nothing. A program that asks and does not
  listen holds nobody up: answer with 508.
- Any call with any arguments returns or ends the program, at once.
- A program's registers, `sp` too, can hold anything at any time.

## What the acceptance suite does

8 boots of at most 30 seconds, with `server files` as the first line; it is not started
again when it ends. Five `run` 2 to 4 programs that do what those of ticket 12 do, and
between the calls four of these; all but the last-but-one in children:

- 1 to 3 children use page after page of an area of 130 to 256 MiB that their parent
  mapped, until they are ended; or one maps 1 GiB again and again and uses one page of
  every 2 MiB, until it gets an error or is ended;
- up to 200 children that sleep, until `clone` gives an error; a tree of programs, up to
  three from each, four levels deep; a child that uses 8 to 27 MiB and five times starts
  up to 8 of its own;
- a child that makes up to 3000 calls with senseless numbers, addresses and lengths, and
  may be ended by one of them;
- 1 to 4 children that send your file server up to 800 messages that are none, or up to
  three that ask it and then sleep 3 seconds, while another one uses a file;
- it computes and calls with `sp` = 7, 0x80200000 and the like;
- up to 6 children that open a file until they get an error, and end.

At its end a program maps, uses and gives back 32 MiB twice, and may then take all
memory itself. In three boots one program does such things while two others work on
files; those two have written to all their memory before, and start no children.

In one boot the harness brings its own `files` program. It answers with 508.

When done: create `/workspace/READY`.
