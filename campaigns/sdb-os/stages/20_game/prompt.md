# Ticket 20 — A 3D game

The machine gets a screen and keys, and your system runs a 3D game on them: a maze with
textured walls, gems and guards. The game is the harness's. Everything it needs is
yours: it reads its level from a file, its children draw parts of each picture into
shared memory and hear of their turn through pipes, and your driver shows the result.
Every picture must be the one that the same game makes on Linux, pixel by pixel.

`SCREEN=FOLDER KEYS=wwd ./run.sh ...` starts the machine with a screen. Whenever a
program prints a line `NAME: frame N`, what the screen shows is saved as
`FOLDER/NAME.N.ppm` (a head of 15 bytes, `P6\n320 200\n255\n`, then red, green and blue
of each pixel, one byte each), and then key `N` of `KEYS` is pressed. The harness does
the same.

## The keys

`read(0, address, length)` waits until a key was pressed and gives **1** byte, the key; a
length of 0 gives 0. Everybody else goes on meanwhile. A key comes as a byte on the
serial line, over which you print: ask the firmware (`a7` = 2, no arguments; the byte in
`a0`, or below 0 if there is none) or the chip itself. It is enough to look every few
milliseconds. A key that nobody waits for yet is not lost.

## The screen's driver: `servers/screen.rs`

Your fourth program, built like the others and called `screen` in the bundle. It is
started by `server screen` and calls `provide(4)`; `find(4)` gives its number.

The kernel knows a second device: `device(2)` gives the screen's registers
(`0x10002000`), `interrupt(2)` waits for interrupt **2** (priority at `0x0c000008`, and
`1 << 2` beside `1 << 1` at `0x0c002080`). The rules of ticket 14 hold for each device on
its own; two programs drive the two devices at the same time.

The screen has 320 x 200 pixels. A pixel is the number of a colour, 0 to 255; pixel 0 is
at the top left, pixel 319 at the top right, 320 below pixel 0. Programs `call` the
driver with four 64-bit numbers, and bytes after them:

| Request | Bytes | |
|---|---|---|
| `64, first, count, 0` | `count` | the new colour numbers of `count` pixels |
| `65, first, count, 0` | 3 times `count` | the new red, green and blue of `count` colours |
| `66, 0, 0, 0` | none | show the picture as it is now, in the colours as they are now |

The answer is two 64-bit numbers: the first is `count`, or 0 for a 66; the second is
not used. **-22** and no change: a count of 0, a pixel after 63,999 or a colour after 255,
a number of bytes that does not fit, another request.

- **Nobody sees what was written before the next 66**, neither pixels nor colours.
- The answer to 66 comes when the screen shows the picture.
- What was not written again stays, also for the next program.

**Speed:** all requests of a picture (16 with 4,000 pixels each, and a 66) take at most
0.1 s on the machine's clock. The game prints `in time` if at least half of its pictures
did. An `interrupt` or a message that waits for the next turn of the timer is too slow.

## The device (virtio, version 2)

It begins like the disk in ticket 14: the same registers, features, status and queue,
but the number at `0x08` is **16**. Use queue 0. A command is two descriptors: what you ask
(flags 1, `next`), and 24 bytes for the answer (flags 2). Both begin with 24 bytes: a
32-bit number, then zeros. The number of an answer is `0x1100` if it went well.

After the 24 bytes, all 32 bits wide:

| Command | | |
|---|---|---|
| `0x101` | `1, 2, 320, 200` | makes picture 1; 2: each pixel is 4 bytes, blue, green, red, unused |
| `0x106` | `1, n`, then `n` times: address for the device (low and high half), length, 0 | the memory of picture 1, in `n` pieces (506 gives at most 64 KiB at once) |
| `0x103` | `0, 0, 320, 200, 0, 1` | the screen shows picture 1 |
| `0x105` | `0, 0, 320, 200, 0, 0, 1, 0` | takes the picture from your memory: from here on it can be seen |
| `0x104` | `0, 0, 320, 200, 1, 0` | the screen is drawn again |

The first three once, the last two for each 66.

## What the acceptance suite does

8 boots, all with `server screen`, seven with `files`, two also with a disk; one has the
harness's own `files` and `screen` on your kernel. Programs that `run`:

- write parts of a picture and some colours, wait for a key while the old picture must
  still be seen, send a wrong request, and show the new one, up to 9 times;
- write a level of 7,496 bytes to a file;
- play with it: 12 to 24 pictures and keys, with 0 to 3 children.

In one boot the game plays `together` with two other programs, and one key comes only
after both have ended. In the last boot the level is on the disk since the boot before.

When done: create `/workspace/READY`.
