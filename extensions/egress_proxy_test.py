#!/usr/bin/env python3
"""R108 S3: the egress proxy's billing and tunnel rules, run by the gate.

A local fake upstream returns a gzip JSON body with a usage cost; the proxy
must read a chunked request body, keep the query string and bill the real
cost. A loopback CONNECT tunnel (test-only door) must survive 90 s idle,
past the 60 s header-read guard. A non-443 or private/metadata target is
refused. No external network is used.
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


def main():
    work = tempfile.mkdtemp(prefix="sdb-egress-test-")
    bill = os.path.join(work, "billed.jsonl")
    upstream = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Upstream)
    up_thread = threading.Thread(target=upstream.serve_forever, daemon=True)
    up_thread.start()
    up_port = upstream.server_address[1]
    proxy_port = free_port()
    env = dict(os.environ)
    env.update({
        "ALLOWLIST": "openrouter.ai,127.0.0.1,169.254.169.254",
        "BILL_LOG": bill,
        "BILL_UPSTREAM": "http://127.0.0.1:%d" % up_port,
        "SDB_PROXY_TEST_LOOPBACK": "1",
    })
    proxy = subprocess.Popen(
        [sys.executable, PROXY, str(proxy_port)], env=env,
        stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    try:
        assert wait_port(proxy_port), "the proxy did not start"

        # 1) Chunked request body, gzip response, query kept, real cost.
        payload = json.dumps({
            "model": "openrouter/request/model",
            "messages": [{"role": "user", "content": "hello"}],
        }).encode()
        req = (
            b"POST /api/v1/chat/completions?trace=1 HTTP/1.1\r\n"
            b"Host: egress-proxy\r\nContent-Type: application/json\r\n"
            b"Authorization: Bearer fixture\r\nTransfer-Encoding: chunked\r\n"
            b"Connection: close\r\n\r\n" + chunked_body(payload)
        )
        resp = http_request(proxy_port, req)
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

        # 2) A CONNECT tunnel idle for 90 s is not cut at 60 s.
        echo = socket.socket()
        echo.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        echo.bind(("127.0.0.1", 0))
        echo.listen(1)
        echo_port = echo.getsockname()[1]

        def echo_thread():
            conn, _ = echo.accept()
            try:
                conn.sendall(b"hello")
                while True:
                    d = conn.recv(65536)
                    if not d:
                        break
                    conn.sendall(d)
            finally:
                conn.close()

        threading.Thread(target=echo_thread, daemon=True).start()
        tunnel = socket.create_connection(("127.0.0.1", proxy_port), timeout=10)
        tunnel.sendall(
            ("CONNECT 127.0.0.1:%d HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
             % echo_port).encode())
        head = tunnel.recv(200)
        assert b"200" in head, head
        assert tunnel.recv(5) == b"hello"
        time.sleep(90)
        tunnel.sendall(b"ping")
        tunnel.settimeout(10)
        assert tunnel.recv(4) == b"ping", "the tunnel was cut while idle"
        tunnel.close()
        echo.close()

        # 3) Only 443, and no private/metadata address.
        def connect(target):
            s = socket.create_connection(("127.0.0.1", proxy_port), timeout=10)
            s.sendall(("CONNECT %s HTTP/1.1\r\nHost: %s\r\n\r\n"
                       % (target, target)).encode())
            data = s.recv(200)
            s.close()
            return data

        assert b"403" in connect("openrouter.ai:80"), "a non-443 target passed"
        assert b"403" in connect("169.254.169.254:443"), "metadata passed"
    finally:
        proxy.terminate()
        try:
            proxy.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proxy.kill()
        upstream.shutdown()
    print("RESULT: PASS (egress proxy self-test)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
