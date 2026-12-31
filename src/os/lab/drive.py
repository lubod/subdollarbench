"""Runs inside the sdb-os image, in a container without a network.

linux: compile every program of /lab/programs and run on Linux those that
       /lab/groups names (qemu-riscv64, one binary for both sides). A line there
       is a folder, or -, and programs that run in it one after the other.
boot:  boot /lab/kernel with the bundles that /lab/rows names. The boots of one
       line follow each other on the same disk, /lab/disks/<the first one>.

One result line per item goes to /lab/results; the output goes beside the
input. The last line is DONE: without it the harness reports a fault of its
own, never a failed ticket."""
import os
import resource
import select
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor

LAB = os.environ.get("SDB_OS_LAB", "/lab")
TARGET = "riscv64gc-unknown-none-elf"
FLOOD = 1 << 20
JOBS = int(os.environ.get("SDB_OS_JOBS", "2"))
# How long the disk takes for one request, at the least.
WAIT = 0.0001
READY = b"sdb-os: ready"
# How long one boot may take: a ticket's own limit, or this one.
SECONDS, LIMITS = float(os.environ.get("SDB_OS_BOOT_SECONDS", "10")), {}
# How many times as long its second run may take, when it is not twice.
SECOND = {}
# After so many seconds no boot gets a second run; the harness waits a little longer.
TRIES, STARTED = float(os.environ.get("SDB_OS_TRIES_SECONDS", "900")), time.monotonic()


class Output:
    """What a program has printed so far."""

    def __init__(self, program):
        self.program, self.text, self.lock = program, b"", threading.Lock()
        os.set_blocking(program.stdout.fileno(), False)

    def more(self):
        """Take what is there; False at the end."""
        with self.lock:
            while len(self.text) <= FLOOD:
                try:
                    chunk = os.read(self.program.stdout.fileno(), 65536)
                except BlockingIOError:
                    return True
                if not chunk:
                    return False
                self.text += chunk
            return True


def limited(cmd, seconds, folder=None, disk=None, keys=None, player=None):
    """Output (stdout only, at most FLOOD bytes) and how it ended."""
    p = subprocess.Popen(cmd, stdin=subprocess.PIPE if player else keys or subprocess.DEVNULL, stdout=subprocess.PIPE,
                         stderr=subprocess.DEVNULL, cwd=folder)
    out, end, why = Output(p), time.monotonic() + seconds, None
    if disk:
        disk.output = out
    while why is None:
        left = end - time.monotonic()
        if left <= 0:
            why = "hang"
        elif select.select([p.stdout.fileno()], [], [], left)[0]:
            if not out.more():
                break
            if len(out.text) > FLOOD:
                why = "flood"
            elif player:
                player.look(out.text, p.stdin)
    if why is None:
        try:
            p.wait(max(0.1, end - time.monotonic()))
        except subprocess.TimeoutExpired:
            why = "hang"
    if why:
        p.kill()
        p.wait()
    return out.text[:FLOOD], why or "rc %d" % p.returncode


FLAGS = ["--edition", "2021", "-Copt-level=2", "-Cpanic=abort", "--target", TARGET, "-L", f"{LAB}/lib"]
USES_LAB = ["--extern", f"lab={LAB}/lib/liblab.rlib"]
# A program that uses messages has a twin for Linux, which has no such calls.
TALKS = "use talk::*;"
# One of tickets 21 and later.
HARD = "use hard::*;"
# One that is SQLite as the image has it.
SQLITE, SQL = "// SQLite\n", "/usr/local/share/sdb-os/sql"


def library(name, out, *flags):
    r = subprocess.run(["rustc", "--crate-name", name, "--crate-type", "rlib", *FLAGS, *flags,
                        f"{LAB}/lib/{name}.rs", "-o", f"{LAB}/lib/{out}"], capture_output=True, text=True)
    if r.returncode:
        sys.exit(f"library {out}: {r.stderr[:300]!r}")


def libraries():
    library("lab", "liblab.rlib")
    library("talk", "libtalk-kernel.rlib", *USES_LAB)
    library("talk", "libtalk-twin.rlib", *USES_LAB, "--cfg", "twin")
    library("hard", "libhard.rlib", *USES_LAB)


def build(work):
    """The crate is named after its place in the list: rustc calls its object
    files after the crate and the output's name up to the first dot, so two
    programs of one name in two boots would overwrite each other's."""
    number, name = work
    base = f"{LAB}/programs/{name}"
    text = open(base + ".rs").read()
    if text == SQLITE:
        shutil.copyfile(SQL, base + ".elf")
        os.chmod(base + ".elf", 0o755)
        return
    talks = TALKS in text
    hard = ["--extern", f"hard={LAB}/lib/libhard.rlib"] if HARD in text else []
    for elf, talk in [(base + ".elf", "kernel")] + ([(base + ".twin", "twin")] if talks else []):
        r = subprocess.run(
            ["rustc", "--crate-name", f"program{number}", *FLAGS, *USES_LAB, *(["--extern", f"talk={LAB}/lib/libtalk-{talk}.rlib"] if talks else []), *hard,
             "-Clink-arg=-s", f"-Clink-arg=-T{LAB}/prog.ld", base + ".rs", "-o", elf],
            capture_output=True, text=True)
        if r.returncode:
            why = [w.strip() for w in r.stderr.splitlines() if '"rust-lld" "-fl' not in w]
            sys.exit(f"{name} does not compile: {' | '.join(why)[:900]}")


def linux(group):
    folder, *names = group.split(" ")
    lines = []
    for name in names:
        base = f"{LAB}/programs/{name}"
        elf = base + (".twin" if os.path.exists(base + ".twin") else ".elf")
        # argv[0] is the name before the first dot; the rest numbers the case.
        pressed = open(base + ".keys", "rb") if os.path.exists(base + ".keys") else None
        # The emulator can hang when a program with threads copies itself (a lock of its
        # own stays taken in the copy). Those programs make their files anew: once more.
        for seconds in [15, 30, 30] if HARD in open(base + ".rs").read() else [30]:
            out, how = limited(["qemu-riscv64", "-0", name.split(".")[0], elf], seconds,
                               None if folder == "-" else f"{LAB}/{folder}", keys=pressed)
            if how != "hang":
                break
        open(base + ".out", "wb").write(out)
        lines.append(f"{name} {how}")
    return "\n".join(lines)


class Disk(threading.Thread):
    """The file as a network disk (NBD) for one QEMU: each answer comes after
    WAIT seconds, so programs do other things and end while one is on its way.

    With `log`, it remembers each write: how many lines the programs had printed
    (of those that have `counted` in them), the length of the output, where, what. See `power_cut`."""

    def __init__(self, path, log=False, counted=b""):
        super().__init__(daemon=True)
        self.counted = counted
        self.log, self.output = [] if log else None, None
        self.file = open(path, "r+b", buffering=0)
        self.address = tempfile.mktemp(prefix="disk")
        self.listener = socket.socket(socket.AF_UNIX)
        self.listener.bind(self.address)
        self.listener.listen(1)
        self.start()

    def run(self):
        try:
            self.peer = self.listener.accept()[0]
            self.greet()
            while self.serve():
                pass
        except (OSError, struct.error):
            pass  # QEMU has ended.

    def take(self, n):
        out = b""
        while len(out) < n:
            more = self.peer.recv(n - len(out))
            if not more:
                raise OSError("closed")
            out += more
        return out

    def greet(self):
        self.peer.sendall(b"NBDMAGICIHAVEOPT" + struct.pack(">H", 3))
        self.take(4)
        while True:
            _, option, n = struct.unpack(">8sII", self.take(16))
            self.take(n)
            say = lambda kind, data=b"": self.peer.sendall(
                struct.pack(">QIII", 0x3E889045565A9, option, kind, len(data)) + data)
            if option in (6, 7):  # what is it, and begin
                say(3, struct.pack(">HQH", 0, os.fstat(self.file.fileno()).st_size, 1))
                say(1)
                if option == 7:
                    return
            else:
                say(1 << 31 | 1)

    def serve(self):
        _, _, kind, handle, at, n = struct.unpack(">IHHQQI", self.take(28))
        if kind == 2:
            return False
        data = b""
        if kind == 1:
            self.write(at, self.take(n))
        elif kind == 0:
            data = os.pread(self.file.fileno(), n, at)
        time.sleep(WAIT)
        self.peer.sendall(struct.pack(">IIQ", 0x67446698, 0, handle) + data)
        return True

    def write(self, at, data):
        if self.log is not None:
            self.output.more()
            text = self.output.text
            lines = text[text.find(READY):].split(b"\n")[1:-1] if READY in text else []
            lines = sum(not l.startswith(b"[") and self.counted in l for l in lines)
            self.log.append((lines, len(text), at, data))
        os.pwrite(self.file.fileno(), data, at)

    def close(self):
        self.listener.close()
        os.remove(self.address)


def power_cut(path, log, text, cut):
    """The machine has run to its end; now choose the moment at which its power
    went, among the writes that it made. The disk and the output become what they
    were then: all writes before, and the first sectors of that one.

    `cut`: (early, after, place, eighths). `early`: during the writes before the
    first line, if there are any. Else during the first call after `after` lines
    that writes. `place`: which of these writes, in percent; how many eighths of
    its sectors are made. None: nothing was written then."""
    early, after, place, eighths = cut
    first = [i for i, w in enumerate(log) if w[0] == 0] if early else []
    if not first:
        later = [w[0] for w in log if w[0] >= after]
        first = [i for i, w in enumerate(log) if later and w[0] == later[0]]
    if not first:
        return None
    # Ticket 26, from 100 on: one of the smallest that can be torn, because what says where a
    # file is, is small. First one of the places that they go to, then one of the writes
    # there: else most would hit SQLite's journal, whose loss it bears.
    if place >= 100:
        torn = [i for i in first if len(log[i][3]) > 512]
        least = min((len(log[i][3]) for i in torn), default=0)
        torn = [i for i in torn if len(log[i][3]) == least]
        places = sorted({log[i][2] for i in torn})
        if places:
            first = [i for i in torn if log[i][2] == places[place % len(places)]]
        place = place * 7 % 100
    n = len(first) * place // 100
    lines, length, at, data = log[first[n]]
    sectors = len(data) // 512
    made = sectors * eighths // 8
    shutil.copyfile(path + ".before", path)
    with open(path, "r+b") as f:
        for _, _, a, d in log[:first[n]] + [(0, 0, at, data[:made * 512])]:
            f.seek(a)
            f.write(d)
    return text[:length], f"cut {lines} {n + 1} {len(first)} {made} {sectors}"


stopped = set()
CUTS, COUNTED = {}, {}
# How many processors a boot has, when it is more than one.
CORES = {}
# The keys of a boot that has a screen: for each program one after each picture.
# HOLD: after this one the next key comes only when so many programs have ended.
KEYS, HOLD = {}, {}


def held(name, n, text):
    """Whether key n has to wait for the other programs: who waits for a key must
    not hold them up."""
    after, ends = HOLD.get(name, (0, 0))
    return ends > 0 and n == after and sum(l.startswith(b"[") for l in text[text.find(READY):].split(b"\n")) < ends


def boot(name, disk, times=1):
    """`name` is <ticket>-<case>; a hang ends the ticket's other boots."""
    ticket = name.split("-")[0]
    seconds = times * LIMITS.get(ticket, SECONDS)
    if ticket in stopped:
        return "skipped"
    # Idle time is skipped, but not while the disk may still answer.
    has, idle, served, player = [], "off", None, None
    if name in KEYS:
        for old in [f for f in os.listdir(f"{LAB}/bundles") if f.startswith(name + ".") and f.endswith(".ppm")]:
            os.remove(f"{LAB}/bundles/{old}")
        from screen import Player  # given/screen.py
        keys = KEYS[name]
        idle, player = "on", Player(
            lambda who, n, text: None if held(name, n, text) else keys.get(who, "")[n:n + 1].encode(),
            lambda who, n: f"{LAB}/bundles/{name}.{who}.{n}.ppm" if n < len(keys.get(who, "")) else None)
        has = player.options
    if os.path.exists(disk):
        shutil.copyfile(disk, disk + ".before")
        idle, served = "on", Disk(disk, name in CUTS, COUNTED.get(name, b""))
        has = [*has, "-global", "virtio-mmio.force-legacy=false", "-drive",
               f"file=nbd+unix:///?socket={served.address},format=raw,if=none,id=disk",
               "-device", "virtio-blk-device,drive=disk,bus=virtio-mmio-bus.0"]
    # Counted instructions make a boot repeat itself, but only one processor runs at
    # a time then. With several, time is the host's.
    cores = ["-smp", "1", "-icount", f"shift=0,sleep={idle}"]
    if name in CORES:
        cores = ["-smp", CORES[name], "-accel", "tcg,thread=multi"]
    out, how = limited(
        ["qemu-system-riscv64", "-machine", "virt", "-m", "128M", *cores, "-display", "none",
         "-serial", "stdio", "-monitor", "none", "-bios", "default",
         "-kernel", f"{LAB}/kernel",
         "-device", f"loader,file={LAB}/bundles/{name},addr=0x84000000,force-raw=on", *has], seconds, disk=served, player=player)
    if player:
        player.close()
    if served:
        served.join(5)
        served.close()
    if name in CUTS and how == "rc 0":
        out, how = power_cut(disk, served.log, out, CUTS[name]) or (out, how)
    if how == "hang":
        stopped.add(ticket)
    open(f"{LAB}/bundles/{name}.out", "wb").write(out)
    return how


def row(names, results):
    for name in names:
        results[name] = boot(name, f"{LAB}/disks/{names[0]}")


def again(rows, results):
    """A slow kernel, or a loaded host, can look like a hang (R166 F1): every boot that ran
    out of time gets a second run, alone and mostly with twice the time, and then what was skipped
    after them. The first one that runs out of time again settles it: its ticket has failed,
    and its other slow boots are `slow`, which says nothing about them. A boot for which no
    time is left is `late`."""
    settled, of = set(), lambda name: name.split("-")[0]
    for kind in ["hang", "skipped"]:
        for names in rows:
            ticket, disk = of(names[0]), f"{LAB}/disks/{names[0]}"
            for name in names:
                if results[name] != kind or ticket in settled:
                    continue
                if time.monotonic() - STARTED > TRIES:
                    results[name] = "late"
                    continue
                if kind == "hang" and os.path.exists(disk):
                    shutil.copyfile(disk + ".before", disk)
                stopped.discard(ticket)
                results[name] = boot(name, disk, SECOND.get(ticket, 2))
                if results[name] == "hang":
                    settled.add(ticket)
                    slow = [n for n in results if results[n] == "hang" and n != name and of(n) == ticket]
                    results.update({n: "slow" for n in slow})


def main():
    mode = sys.argv[1]
    # 1, not 0: the kernel then starts no crash reporter for a program that ends
    # by a signal (0.2 s each; it ignores 0 when a reporter is set).
    resource.setrlimit(resource.RLIMIT_CORE, (1, 1))
    if mode == "linux":
        libraries()
        with ThreadPoolExecutor(JOBS) as pool:
            list(pool.map(build, enumerate(sorted(f[:-3] for f in os.listdir(f"{LAB}/programs") if f.endswith(".rs")))))
        names = open(f"{LAB}/groups").read().splitlines()
        with ThreadPoolExecutor(JOBS) as pool:
            lines = list(pool.map(linux, names))
    else:
        # The output of an earlier kernel must not count for this one.
        for old in [f for f in os.listdir(f"{LAB}/bundles") if f.endswith(".out")]:
            os.remove(f"{LAB}/bundles/{old}")
        rows = [line.split(" ") for line in open(f"{LAB}/rows").read().splitlines()]
        if os.path.exists(f"{LAB}/cuts"):
            for line in open(f"{LAB}/cuts").read().splitlines():
                line, _, counted = line.partition("\t")
                CUTS[line.split()[0]] = [int(n) for n in line.split()[1:]]
                COUNTED[line.split()[0]] = counted.encode()
        if os.path.exists(f"{LAB}/cores"):
            CORES.update(line.split() for line in open(f"{LAB}/cores").read().splitlines())
        if os.path.exists(f"{LAB}/limits"):
            for line in open(f"{LAB}/limits").read().splitlines():
                ticket, seconds, second = line.split()
                LIMITS[ticket], SECOND[ticket] = float(seconds), int(second)
        sys.path.append(LAB)
        sys.dont_write_bytecode = True
        if os.path.exists(f"{LAB}/keys"):
            for line in open(f"{LAB}/keys").read().splitlines():
                boots, who, keys, after, ends = line.split(" ")
                KEYS.setdefault(boots, {})[who] = keys
                HOLD[boots] = (int(after), int(ends))
        results = {}
        # Each processor is a thread that never waits: those boots come after the
        # others, and only as many at a time as there is room for.
        many = [names for names in rows if names[0] in CORES]
        with ThreadPoolExecutor(JOBS) as pool:
            list(pool.map(lambda names: row(names, results), [n for n in rows if n not in many]))
        with ThreadPoolExecutor(max(1, JOBS // 4)) as pool:
            list(pool.map(lambda names: row(names, results), many))
        again(rows, results)
        lines = [f"{name} {results[name]}" for names in rows for name in names]
    with open(f"{LAB}/results", "w") as f:
        f.write("\n".join(lines + ["DONE\n"]))


main()
