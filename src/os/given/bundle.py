#!/usr/bin/env python3
"""bundle.py OUT INIT FILE...: pack files for the kernel (SPEC.md, "The bundle").

INIT becomes the file `init`; every other file keeps its name."""
import os
import struct
import sys


def pack(files):
    head = b"SDBOS1\0\0" + struct.pack("<II", len(files), 0)
    at = (16 + 48 * len(files) + 4095) & ~4095
    body = b""
    for name, data in files:
        head += name.encode().ljust(32, b"\0") + struct.pack("<QQ", at + len(body), len(data))
        body += data + b"\0" * (-len(data) % 4096)
    return head.ljust(at, b"\0") + body


if __name__ == "__main__":
    out, init, *rest = sys.argv[1:]
    named = [("init", init)] + [(os.path.basename(p), p) for p in rest]
    with open(out, "wb") as f:
        f.write(pack([(n, open(p, "rb").read()) for n, p in named]))
