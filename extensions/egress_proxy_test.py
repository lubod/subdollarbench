#!/usr/bin/env python3
"""R108 S3: the egress proxy's billing and tunnel rules, run by the gate.

A local fake upstream returns a gzip JSON body with a usage cost; the proxy
must read a chunked request body, keep the query string and bill the real
cost. A loopback CONNECT tunnel (test-only door) must survive 90 s idle,
past the 60 s header-read guard. A non-443 or private/metadata target is
refused. No external network is used.

R141 M2: the edge cases (a signed chunk size, an oversized body, an empty
allowlist, a dead first address, a tunnel whose other end never closes) and
200 tunnels read by a client that wakes 20 ms late. Every check runs, and
the failures are listed together; `--only a,b` runs some of them.
"""
import gzip
import http.server
import json
import os
import socket
import subprocess
import sys
import tempfile
import threading
import time
import traceback

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PROXY = os.path.join(ROOT, "extensions", "egress_proxy.py")
UPSTREAM_SEEN = []


class Upstream(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        n = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(n)
        UPSTREAM_SEEN.append((self.path, body))
        payload = json.dumps({
            "id": "gen-s3",
            "model": "openrouter/test/model",
            "usage": {"cost": 0.00123},
        }).encode()
        gz = gzip.compress(payload)
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Encoding", "gzip")
        self.send_header("Content-Length", str(len(gz)))
        self.end_headers()
        self.wfile.write(gz)

    def log_message(self, *args):
        pass


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


def wait_port(port, timeout=10):
    end = time.time() + timeout
    while time.time() < end:
        try:
            s = socket.create_connection(("127.0.0.1", port), timeout=0.2)
            s.close()
            return True
        except OSError:
            time.sleep(0.05)
    return False


def http_request(port, request):
    s = socket.create_connection(("127.0.0.1", port), timeout=10)
    s.sendall(request)
    out = b""
    while True:
        chunk = s.recv(65536)
        if not chunk:
            break
        out += chunk
    s.close()
    return out


def chunked_body(body):
    out = b""
    for start in range(0, len(body), 17):
        part = body[start:start + 17]
        out += ("%x\r\n" % len(part)).encode() + part + b"\r\n"
    return out + b"0\r\n\r\n"


def read_head(sock):
    """A CONNECT reply up to its blank line, and whatever came after it: the
    first tunnel bytes can arrive in the same read (R139-2)."""
    data = b""
    while b"\r\n\r\n" not in data:
        chunk = sock.recv(200)
        if not chunk:
            break
        data += chunk
    head, _, rest = data.partition(b"\r\n\r\n")
    return head, rest


def read_n(sock, have, n):
    while len(have) < n:
        chunk = sock.recv(n - len(have))
        if not chunk:
            break
        have += chunk
    return have


class Proxy:
    """The real proxy on a free loopback port."""

    def __init__(self, allow, bill="", upstream="", wrapper=None, port_443=0):
        self.port = free_port()
        env = dict(os.environ)
        env.update({"ALLOWLIST": allow, "SDB_PROXY_TEST_LOOPBACK": "1",
                    "SDB_TEST_443": str(port_443)})
        for name, value in (("BILL_LOG", bill), ("BILL_UPSTREAM", upstream)):
            env.pop(name, None)
            if value:
                env[name] = value
        argv = [PROXY, str(self.port)]
        if wrapper:
            argv = ["-c", wrapper] + argv
        self.proc = subprocess.Popen(
            [sys.executable] + argv, env=env,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        assert wait_port(self.port), "the proxy did not start"

    def connect(self, target):
        s = socket.create_connection(("127.0.0.1", self.port), timeout=10)
        s.sendall(("CONNECT %s HTTP/1.1\r\nHost: %s\r\n\r\n"
                   % (target, target)).encode())
        return s

    def sockets(self):
        """How many sockets the proxy holds open."""
        base = "/proc/%d/fd" % self.proc.pid
        n = 0
        for fd in os.listdir(base):
            try:
                n += os.readlink(os.path.join(base, fd)).startswith("socket:")
            except OSError:
                pass
        return n

    def stop(self):
        self.proc.terminate()
        try:
            self.proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.proc.kill()


class Echo:
    """Says hello, then echoes. `hold` keeps each connection open, and
    silent, after the peer closed its end."""

    def __init__(self, hold=False):
        self.sock = socket.socket()
        self.sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.sock.bind(("127.0.0.1", 0))
        self.sock.listen(16)
        self.port = self.sock.getsockname()[1]
        self.hold = hold
        self.held = []
        threading.Thread(target=self.accept, daemon=True).start()

    def accept(self):
        while True:
            try:
                conn, _ = self.sock.accept()
            except OSError:
                return
            threading.Thread(target=self.talk, args=(conn,), daemon=True).start()

    def talk(self, conn):
        try:
            conn.sendall(b"hello")
            while True:
                d = conn.recv(65536)
                if not d:
                    break
                conn.sendall(d)
        except OSError:
            pass
        if self.hold:
            self.held.append(conn)
        else:
            conn.close()


def post(body_head, body):
    return (b"POST /api/v1/chat/completions?trace=1 HTTP/1.1\r\n"
            b"Host: egress-proxy\r\nContent-Type: application/json\r\n"
            b"Authorization: Bearer fixture\r\n" + body_head +
            b"Connection: close\r\n\r\n" + body)


CHUNKED = b"Transfer-Encoding: chunked\r\n"


def check_billing(proxy, bill):
    """Chunked request body, gzip response, query kept, real cost."""
    payload = json.dumps({
        "model": "openrouter/request/model",
        "messages": [{"role": "user", "content": "hello"}],
    }).encode()
    resp = http_request(proxy.port, post(CHUNKED, chunked_body(payload)))
    assert resp.startswith(b"HTTP/1.1 200"), resp[:200]
    assert UPSTREAM_SEEN, "the upstream saw no request"
    path, body = UPSTREAM_SEEN[-1]
    assert path == "/api/v1/chat/completions?trace=1", path
    assert body == payload, (body, payload)
    # The bill is written after the response stream; poll briefly.
    for _ in range(100):
        if os.path.isfile(bill) and os.path.getsize(bill) > 0:
            break
        time.sleep(0.05)
    lines = [json.loads(x) for x in open(bill) if x.strip()]
    assert len(lines) == 1, lines
    assert lines[0]["cost"] == 0.00123, lines[0]
    assert lines[0]["model"] == "openrouter/test/model", lines[0]


def check_idle_tunnel(proxy, bill):
    """A CONNECT tunnel idle for 90 s is not cut at 60 s."""
    echo = Echo()
    tunnel = proxy.connect("127.0.0.1:%d" % echo.port)
    head, rest = read_head(tunnel)
    assert b"200" in head, head
    assert read_n(tunnel, rest, 5) == b"hello"
    time.sleep(90)
    tunnel.sendall(b"ping")
    tunnel.settimeout(10)
    assert read_n(tunnel, b"", 4) == b"ping", "the tunnel was cut while idle"
    tunnel.close()


def check_refused(proxy, bill):
    """Only 443, and no private or metadata address."""
    for target in ("openrouter.ai:80", "169.254.169.254:443"):
        s = proxy.connect(target)
        head, _ = read_head(s)
        s.close()
        assert b"403" in head, (target, head)


def check_late_client(proxy, bill):
    """200 tunnels, each read 20 ms late, so the reply and the first tunnel
    bytes arrive together."""
    echo = Echo()
    for i in range(200):
        s = proxy.connect("127.0.0.1:%d" % echo.port)
        time.sleep(0.02)
        head, rest = read_head(s)
        assert b"200" in head, (i, head)
        assert read_n(s, rest, 5) == b"hello", i
        s.close()


def check_chunk_sizes(proxy, bill):
    """A signed or malformed chunk size is a 400 at once, never forwarded."""
    for size in (b"-5", b"+5", b"0x5", b"5_0", b""):
        seen = len(UPSTREAM_SEEN)
        s = socket.create_connection(("127.0.0.1", proxy.port), timeout=5)
        s.sendall(post(CHUNKED, size + b"\r\nhello\r\n0\r\n\r\n"))
        head, _ = read_head(s)
        s.close()
        assert head.startswith(b"HTTP/1.1 400"), (size, head)
        assert len(UPSTREAM_SEEN) == seen, (size, "was forwarded")


def check_body_cap(proxy, bill):
    """12 MB passes whole; past 16 MB is a 413, by length or by chunks."""
    big = b"x" * (12 * 1024 * 1024)
    resp = http_request(
        proxy.port, post(b"Content-Length: %d\r\n" % len(big), big))
    assert resp.startswith(b"HTTP/1.1 200"), resp[:200]
    assert any(len(b) == len(big) for _, b in UPSTREAM_SEEN), "cut short"
    for head in (b"Content-Length: 17000000\r\n\r\n",
                 CHUNKED + b"\r\n1036640\r\n"):
        s = socket.create_connection(("127.0.0.1", proxy.port), timeout=5)
        s.sendall(b"POST /api/v1/x HTTP/1.1\r\nHost: egress-proxy\r\n" + head)
        got, _ = read_head(s)
        s.close()
        assert got.startswith(b"HTTP/1.1 413"), (head, got)


def check_empty_allowlist(proxy, bill):
    """An empty ALLOWLIST lets nothing through, a name ending in a dot
    included. (The loopback door makes the target reachable here.)"""
    echo = Echo()
    for allow in ("", " , "):
        closed = Proxy(allow, wrapper=RESOLVER, port_443=echo.port)
        try:
            s = closed.connect("one.test.:443")
            head, _ = read_head(s)
            s.close()
            assert b"403" in head, (allow, head)
        finally:
            closed.stop()


# Runs the proxy with a resolver of its own: `one.test` is a working IPv4
# address, `two.test` has a dead IPv6 one before it. 443 is the echo's port.
RESOLVER = """
import socket, sys
real = socket.getaddrinfo
def fake(host, *a, **k):
    four = (socket.AF_INET, socket.SOCK_STREAM, 6, "", ("127.0.0.1", 0))
    six = (socket.AF_INET6, socket.SOCK_STREAM, 6, "", ("::1", 0, 0, 0))
    if str(host).startswith("one.test"):
        return [four]
    if str(host).startswith("two.test"):
        return [six, four]
    return real(host, *a, **k)
socket.getaddrinfo = fake
import os
connect = socket.create_connection
port = int(os.environ.get("SDB_TEST_443", "0"))
def mapped(addr, *a, **k):
    return connect((addr[0], port if addr[1] == 443 and port else addr[1]), *a, **k)
socket.create_connection = mapped
sys.argv = sys.argv[1:]
src = open(sys.argv[0]).read()
exec(compile(src, sys.argv[0], "exec"), {"__name__": "__main__"})
"""


def check_second_address(proxy, bill):
    """The IPv4 address is tried when the IPv6 one does not answer."""
    echo = Echo()
    two = Proxy("two.test", wrapper=RESOLVER, port_443=echo.port)
    try:
        s = two.connect("two.test:443")
        head, rest = read_head(s)
        assert b"200" in head, head
        assert read_n(s, rest, 5) == b"hello"
        s.close()
    finally:
        two.stop()


def check_half_closed(proxy, bill):
    """A tunnel whose client left is dropped, also when the other end stays
    open and silent."""
    echo = Echo(hold=True)
    own = Proxy("127.0.0.1")
    try:
        before = own.sockets()
        for _ in range(5):
            s = own.connect("127.0.0.1:%d" % echo.port)
            head, rest = read_head(s)
            assert b"200" in head, head
            read_n(s, rest, 5)
            s.close()
        end = time.time() + 25
        while own.sockets() > before and time.time() < end:
            time.sleep(0.25)
        assert own.sockets() <= before, (
            "%d sockets held after the clients left" % (own.sockets() - before))
    finally:
        own.stop()


CHECKS = [check_billing, check_refused, check_chunk_sizes, check_body_cap,
          check_empty_allowlist, check_second_address, check_late_client,
          check_half_closed, check_idle_tunnel]


def main():
    only = None
    if len(sys.argv) > 2 and sys.argv[1] == "--only":
        only = {"check_" + name for name in sys.argv[2].split(",")}
    work = tempfile.mkdtemp(prefix="sdb-egress-test-")
    bill = os.path.join(work, "billed.jsonl")
    upstream = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Upstream)
    threading.Thread(target=upstream.serve_forever, daemon=True).start()
    proxy = Proxy("openrouter.ai,127.0.0.1,169.254.169.254", bill,
                  "http://127.0.0.1:%d" % upstream.server_address[1])
    failed = []

    def run(check):
        t0 = time.time()
        try:
            check(proxy, bill)
            print("ok   %-22s %5.1f s" % (check.__name__[6:], time.time() - t0))
        except Exception:
            failed.append(check.__name__[6:])
            print("FAIL %-22s %s" % (
                check.__name__[6:],
                traceback.format_exc().strip().splitlines()[-1]))

    chosen = [c for c in CHECKS if only is None or c.__name__ in only]
    # The two that mostly wait run beside the others.
    slow = [threading.Thread(target=run, args=(c,)) for c in chosen
            if c in (check_idle_tunnel, check_half_closed)]
    try:
        for t in slow:
            t.start()
        for c in chosen:
            if c not in (check_idle_tunnel, check_half_closed):
                run(c)
        for t in slow:
            t.join()
    finally:
        proxy.stop()
        upstream.shutdown()
    if failed or not chosen:
        print("RESULT: FAIL (%s)" % (", ".join(failed) or "no check ran"))
        return 1
    print("RESULT: PASS (egress proxy self-test)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
