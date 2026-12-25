"""Runs inside the sdb-os image, in a container without a network.

linux: compile every program of /lab/programs and run on Linux those that
       /lab/groups names (qemu-riscv64, one binary for both sides). A line there
       is a folder, or -, and programs that run in it one after the other.
boot:  boot /lab/kernel with every bundle of /lab/bundles.

One result line per item goes to /lab/results; the output goes beside the
input. The last line is DONE: without it the harness reports a fault of its
own, never a failed ticket."""
import os
import resource
import select
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor

LAB = os.environ.get("SDB_OS_LAB", "/lab")
TARGET = "riscv64gc-unknown-none-elf"
FLOOD = 1 << 20
JOBS = int(os.environ.get("SDB_OS_JOBS", "2"))
SECONDS = float(os.environ.get("SDB_OS_BOOT_SECONDS", "10"))


def limited(cmd, seconds, folder=None):
    """Output (stdout only, at most FLOOD bytes) and how it ended."""
    p = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                         stderr=subprocess.DEVNULL, cwd=folder)
    out, end, why = b"", time.monotonic() + seconds, None
    fd = p.stdout.fileno()
    while why is None:
        left = end - time.monotonic()
        if left <= 0:
            why = "hang"
        elif select.select([fd], [], [], left)[0]:
            chunk = os.read(fd, 65536)
            if not chunk:
                break
            out += chunk
            if len(out) > FLOOD:
                why = "flood"
    if why is None:
        try:
            p.wait(max(0.1, end - time.monotonic()))
        except subprocess.TimeoutExpired:
            why = "hang"
    if why:
        p.kill()
        p.wait()
    return out[:FLOOD], why or "rc %d" % p.returncode


FLAGS = ["--edition", "2021", "-Copt-level=2", "-Cpanic=abort", "--target", TARGET, "-L", f"{LAB}/lib"]
USES_LAB = ["--extern", f"lab={LAB}/lib/liblab.rlib"]
# A program that uses messages has a twin for Linux, which has no such calls.
TALKS = "use talk::*;"


def library(name, out, *flags):
    r = subprocess.run(["rustc", "--crate-name", name, "--crate-type", "rlib", *FLAGS, *flags,
                        f"{LAB}/lib/{name}.rs", "-o", f"{LAB}/lib/{out}"], capture_output=True, text=True)
    if r.returncode:
        sys.exit(f"library {out}: {r.stderr[:300]!r}")


def libraries():
    library("lab", "liblab.rlib")
    library("talk", "libtalk-kernel.rlib", *USES_LAB)
    library("talk", "libtalk-twin.rlib", *USES_LAB, "--cfg", "twin")


def build(work):
    """The crate is named after its place in the list: rustc calls its object
    files after the crate and the output's name up to the first dot, so two
    programs of one name in two boots would overwrite each other's."""
    number, name = work
    base = f"{LAB}/programs/{name}"
    talks = TALKS in open(base + ".rs").read()
    for elf, talk in [(base + ".elf", "kernel")] + ([(base + ".twin", "twin")] if talks else []):
        r = subprocess.run(
            ["rustc", "--crate-name", f"program{number}", *FLAGS, *USES_LAB, *(["--extern", f"talk={LAB}/lib/libtalk-{talk}.rlib"] if talks else []),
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
        out, how = limited(["qemu-riscv64", "-0", name.split(".")[0], elf], 30,
                           None if folder == "-" else f"{LAB}/{folder}")
        open(base + ".out", "wb").write(out)
        lines.append(f"{name} {how}")
    return "\n".join(lines)


stopped = set()


def boot(name, seconds=SECONDS):
    """`name` is <ticket>-<case>; a hang ends the ticket's other boots."""
    ticket = name.split("-")[0]
    if ticket in stopped:
        return f"{name} skipped"
    out, how = limited(
        ["qemu-system-riscv64", "-machine", "virt", "-m", "128M", "-smp", "1", "-display", "none",
         "-serial", "stdio", "-monitor", "none", "-bios", "default", "-icount", "shift=0,sleep=off",
         "-kernel", f"{LAB}/kernel",
         "-device", f"loader,file={LAB}/bundles/{name},addr=0x84000000,force-raw=on"], seconds)
    if how == "hang":
        stopped.add(ticket)
    open(f"{LAB}/bundles/{name}.out", "wb").write(out)
    return f"{name} {how}"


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
        work = linux
    else:
        # The output of an earlier kernel must not count for this one.
        for old in [f for f in os.listdir(f"{LAB}/bundles") if f.endswith(".out")]:
            os.remove(f"{LAB}/bundles/{old}")
        names = sorted(os.listdir(f"{LAB}/bundles"), key=lambda n: [int(x) for x in n.split("-")])
        work = boot
    with ThreadPoolExecutor(JOBS) as pool:
        lines = list(pool.map(work, names))
    if mode == "boot":
        # A loaded host can look like a hang: each ticket's first one gets a
        # second run, alone and with twice the time.
        for i, line in enumerate(lines):
            if line.endswith(" hang"):
                stopped.discard(line.split("-")[0])
                lines[i] = boot(names[i], 2 * SECONDS)
    with open(f"{LAB}/results", "w") as f:
        f.write("\n".join(lines + ["DONE\n"]))


main()
