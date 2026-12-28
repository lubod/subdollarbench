"""Runs inside the sdb-os image, in a container without a network.

linux: compile every program of /lab/programs and run it on Linux
       (qemu-riscv64, one binary for both sides).
boot:  boot /lab/kernel with every bundle of /lab/bundles.

One result line per item goes to /lab/results; the output goes beside the
input. The last line is DONE: without it the harness reports a fault of its
own, never a failed ticket."""
import os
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


def limited(cmd, seconds):
    """Output (stdout only, at most FLOOD bytes) and how it ended."""
    p = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                         stderr=subprocess.DEVNULL)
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


def linux(name):
    base = f"{LAB}/programs/{name}"
    # A program that uses messages has a twin for Linux, which has no such calls.
    twin = "cfg(twin)" in open(base + ".rs").read()
    for elf, flags in [(base + ".elf", [])] + ([(base + ".twin", ["--cfg", "twin"])] if twin else []):
        r = subprocess.run(
            ["rustc", "--crate-name", "program", "--edition", "2021", "-Copt-level=2", "-Cpanic=abort", "-Clink-arg=-s",
             f"-Clink-arg=-T{LAB}/prog.ld", "--target", TARGET, *flags, base + ".rs", "-o", elf],
            capture_output=True, text=True)
        if r.returncode:
            return f"{name} compile {r.stderr[:300]!r}"
    # argv[0] is the name before the first dot; the rest numbers the case.
    out, how = limited(["qemu-riscv64", "-0", name.split(".")[0], elf], 30)
    open(base + ".out", "wb").write(out)
    return f"{name} {how}"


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
    if mode == "linux":
        names = sorted(f[:-3] for f in os.listdir(f"{LAB}/programs") if f.endswith(".rs"))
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
