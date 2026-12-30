# Ticket 25 — An unchanged SQLite

A program that nobody wrote for your kernel: SQLite 3.46.0, linked with a C library (musl),
as it runs on Linux. Your kernel starts the same file, and it must print the same.

## The program

`/usr/local/share/sdb-os/sql` is SQLite with a small `main` around it; `main.c` beside it is
that `main`, `build.txt` says how it was made. Started under the name `abc`, it reads the
file `abc.sql`, runs its SQL on the database that the first line names (`--db FILE`), and
prints every row as one line, `abc: 1|x|2.5`. It is an ordinary static program: several
`PT_LOAD` segments from `0x10000` on, about 900 KB.

`qemu-riscv64 -0 abc /usr/local/share/sdb-os/sql` runs it on Linux in the current folder;
with `-strace` you see every call that it makes. On your kernel: `cp` it to `/tmp/abc` and
give that to `run.sh`, with a program before it that writes `abc.sql`.

## This ticket's contract

**At the start** the stack holds what Linux puts there: argc, argv, a zero, the environment
(only its zero), and then the aux vector, pairs of numbers: 3 = the address of the program
headers in memory, 4 = the size of one (56), 5 = how many, 6 = 4096, 9 = the entry address,
25 = the address of 16 random bytes, and 0, 0 at the end.

**Floating point** works: `f0`-`f31` and `fcsr` belong to each program (and thread) like its
other registers. A child has its parent's; a new program begins with zeros.

**Calls** (Linux's; `qemu-riscv64` answers for them):

| `a7` | Call | Result |
|---|---|---|
| 17 | `getcwd(address, size)` | writes `/` and a zero byte; returns 2; size below 2: -34 |
| 25 | `fcntl(number, 1 or 2, ..)` | 0 |
| 25 | `fcntl(number, 6 or 5, address)` | sets, or asks for, a lock; see below |
| 46 | `ftruncate(number, size)` | the file has this size now: bytes behind it are gone, new ones are zeros; 0 |
| 65, 66 | `readv`, `writev(number, list, count)` | like one `read` or `write` of all pieces: the list has an address and a length for each |
| 67, 68 | `pread64`, `pwrite64(number, address, length, position)` | at this position; that of the number does not move |
| 79 | `newfstatat(-100, name, address, flags)` | writes 128 bytes about the file |
| 80 | `fstat(number, address)` | the same for an open one |
| 82, 83 | `fsync`, `fdatasync(number)` | 0 when everything written is on the disk (ticket 15) |
| 96 | `set_tid_address(address)` | the program's number |
| 101 | `nanosleep(address, address)` | like call 115 with 1, 0: sleeps so long |
| 174-177 | who the user is | 1000 |
| 214 | `brk(address)` | the heap ends there now; returns its end |
| 222 | `mmap(address, length, protection, 0x32, -1, 0)` | the new area is at this address |

- **Names** may begin with `/` or `./`. `/` and `.` are the folder: `openat` with flags 0 gives
  a number for it, on which `fstat`, `fsync` and `close` work and `read` gives -21. A name
  with another `/` in it is not there (-2). `openat` ignores flags that it does not know.
- **`stat`**: the inode is at byte 8 (8 bytes; the same for the same file, another for
  another), the mode at 16 (4 bytes; `0o100644` a file, `0o040755` the folder), the number of
  links at 20 (4 bytes; 1), the size at 48 (8 bytes). Not looked at: all else.
- **Locks** (`struct flock`): 2 bytes what (0 for all that read, 1 for one that writes, 2 none),
  2 bytes 0, then at 8 the first byte, at 16 how many (0: to the end, however long the file
  gets), at 24 (4 bytes) a program's number. They are the program's, not the number's, and
  hold for single bytes: a new one replaces what the program had there, a part can be
  unlocked. `6` gives -11 when another program's lock is in the way (one of the two is for
  writing). `5` writes the first lock that would be in the way, with its owner, or only 2 in
  the first field. A program's locks on a file end when it closes **any** number of that
  file, or ends; a child has none of them. Lock 0 needs a number open for reading, 1 one for
  writing: -9.
- **`brk`**: the heap begins behind the program's last segment. What cannot be done changes
  nothing and returns the old end. Memory that comes back to the heap holds zeros.
- **`mmap` with `0x32`** replaces what was there, also in the middle of an area; an address
  that is no page's: -22.
- The pieces of one `writev` to number 1 come out together.
- Errors besides: a position or size below 0: -22; `ftruncate` on a number open for reading:
  -22; more than 1024 pieces: -22; a list that is not the program's: -14; `fsync` on a number
  that is not open: -9.
- Any other call may give -38. SQLite and musl try some (`ioctl`), and live with it.

Files have the limits of ticket 12, their names now up to 60 bytes after the `/`.

## What the acceptance suite does

8 boots on three disks, as in ticket 15: three, three and two in a row, `server disk files`
as the first line, on the second disk with the harness's own `disk`. In each a test program
writes the scripts and makes some of the calls above itself. Then 3 or 4 SQLites run: they
make tables and indexes, fill, join, sort and change them, calculate with real numbers, roll
back, `vacuum`, stop at an error; those of a later boot go on with the databases of the earlier
ones. In three boots they run `together`; in two of these up to three SQLites change the **same**
database at the same time, 25 transactions each, and one more checks what came out. The
databases stay under 1 MiB. A boot takes a simple kernel 1 to 2 seconds; the limit is 10.

When done: create `/workspace/READY`.
