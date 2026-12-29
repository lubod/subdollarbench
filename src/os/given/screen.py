"""The screen and the keys of `./run.sh`; the harness uses the same class.

SCREEN=FOLDER KEYS=wwd ./run.sh ...: at each line `NAME: frame N` that a program
prints, what the screen shows is saved as FOLDER/NAME.N.ppm (`P6`, width, height,
255, then red, green and blue of each pixel). Then key N is pressed."""
import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import time

FRAME = re.compile(rb"^([^\s:]+): frame (\d+)\r?$")
# On the virtio bus's second place: registers at 0x10002000, interrupt 2.
DEVICE = ["-global", "virtio-mmio.force-legacy=false", "-device", "virtio-gpu-device,bus=virtio-mmio-bus.1"]


class Player:
    def __init__(self, keys, picture):
        """`keys(name, n, text)`: the byte to press after frame n, or None if it is
        too early (`text`: all that was printed); `picture(name, n)`: the file for
        what the screen shows."""
        self.keys, self.picture, self.seen, self.peer = keys, picture, 0, None
        self.waits = []
        self.address = tempfile.mktemp(prefix="screen")
        self.options = [*DEVICE, "-qmp", f"unix:{self.address},server=on,wait=off"]

    def ask(self, command, **arguments):
        self.peer.write(json.dumps({"execute": command, "arguments": arguments}).encode() + b"\n")
        self.peer.flush()
        while True:
            line = self.peer.readline()
            if not line:
                raise OSError("QEMU has ended")
            said = json.loads(line)
            if "error" in said:
                raise RuntimeError(said["error"]["desc"])
            if "return" in said:
                return

    def look(self, text, keyboard):
        """What the machine has printed so far, and where its keys come from."""
        while (end := text.find(b"\n", self.seen)) >= 0:
            line, self.seen = text[self.seen:end], end + 1
            if not (m := FRAME.match(line)):
                continue
            name, n = m[1].decode("ascii", "replace"), int(m[2])
            path = self.picture(name, n)
            try:
                if self.peer is None:
                    s = socket.socket(socket.AF_UNIX)
                    s.settimeout(10)
                    s.connect(self.address)
                    self.peer = s.makefile("rwb")
                    self.peer.readline()
                    self.ask("qmp_capabilities")
                if path:
                    self.ask("screendump", filename=os.path.abspath(path))
                self.waits.append((name, n))
            except OSError:
                pass  # QEMU has ended.
        for wait in list(self.waits):
            key = self.keys(*wait, text)
            if key is not None:
                self.waits.remove(wait)
                try:
                    keyboard.write(key)
                    keyboard.flush()
                except OSError:
                    pass

    def close(self):
        try:
            os.remove(self.address)
        except FileNotFoundError:
            pass  # QEMU has removed it.


def main():
    folder, keys, seconds, *command = sys.argv[1:]
    os.makedirs(folder, exist_ok=True)
    player = Player(lambda _, n, text: keys[n:n + 1].encode(), lambda name, n: f"{folder}/{os.path.basename(name)}.{n}.ppm")
    p = subprocess.Popen(command + player.options, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    text, end = b"", time.monotonic() + float(seconds)
    os.set_blocking(p.stdout.fileno(), False)
    while time.monotonic() < end:
        chunk = p.stdout.read()
        if chunk == b"":
            break
        if chunk:
            sys.stdout.buffer.write(chunk)
            sys.stdout.flush()
            text += chunk
            player.look(text, p.stdin)
        else:
            time.sleep(0.002)
    else:
        p.kill()
    ended = p.wait()
    player.close()
    sys.exit(ended)


if __name__ == "__main__":
    main()
