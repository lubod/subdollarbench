"""Allowlist egress proxy (stdlib only): HTTP GET + CONNECT tunneling.
Usage: python3 egress_proxy.py <port>
Env ALLOWLIST (comma hosts); the default is the .47 model API only
(R81 F2: no registries, no GitHub).
NO_PROXY semantics: client-side (agent env); this proxy 403s anything off-list.
"""
import http.client
import ipaddress
import json
import os
import re
import select
import socket
import sys
import threading
import urllib.parse
import uuid
import zlib

PORT = int(__import__("sys").argv[1]) if len(__import__("sys").argv) > 1 else 3128
# R141 M2: a blank entry is not a host. "" used to match every name that ends
# in a dot, so an empty ALLOWLIST opened the filter instead of closing it.
ALLOW = {
    a.strip().lower()
    for a in os.environ
    .get("ALLOWLIST", "openrouter.ai,api.openrouter.ai")
    .split(",")
    if a.strip()
}
# R85 F1: the run's billing proxy lives in this sidecar. The agent's
# baseURL is http://egress-proxy:<port>/api/v1; a request on that path
# (origin-form or absolute-form) is forwarded to the upstream over TLS
# and one {id, model, cost, status} line is written to BILL_LOG. Only
# the runner's sidecar sets BILL_LOG; the egress-only sidecar keeps the
# plain allowlist proxy behaviour.
BILL_LOG = os.environ.get("BILL_LOG", "")
# R90 M4: one marker file per in-flight call beside the log. The runner
# waits for this directory to empty before it reads the bill; a marker
# that survives a sidecar crash names the call whose record was lost.
BILL_OPEN = (BILL_LOG + ".open") if BILL_LOG else ""
if BILL_OPEN:
    os.makedirs(BILL_OPEN, exist_ok=True)
BILL_UPSTREAM = os.environ.get("BILL_UPSTREAM", "https://openrouter.ai")
UP = urllib.parse.urlsplit(BILL_UPSTREAM)
# R108 S3: one lock for the bill append (threads share this process).
BILL_LOCK = threading.Lock()
# R108 S3: a test-only door for a loopback CONNECT tunnel. Production never
# sets it; without it a loopback/private address is refused.
TEST_LOOPBACK = os.environ.get("SDB_PROXY_TEST_LOOPBACK") == "1"
# R141 M1: the sidecar has 64 processes and 128 MB (src/sandbox/docker.rs).
# Each handler is one thread and a tunnel adds one; a connection past the
# limit waits in the listen queue instead of being dropped.
MAX_HANDLERS = 40
MAX_TUNNELS = 8
SLOTS = threading.BoundedSemaphore(MAX_HANDLERS)
TUNNELS = threading.BoundedSemaphore(MAX_TUNNELS)
# R141 M2: the largest turn on `.56` was 1.19 M tokens, about 6 MB of text.
MAX_BODY = 16 * 1024 * 1024
# Request bodies held at once, over all handlers.
BODY_BUDGET = 48 * 1024 * 1024
# What the bill reader keeps of one line, or of a body that is not a stream.
KEEP = 1024 * 1024
EDGE = 64 * 1024
# A relayed (not billed) answer that must be held whole.
MAX_RELAY = 8 * 1024 * 1024
# How long one end of a tunnel may stay open and silent after the other
# end closed.
HALF_CLOSE_SECS = 10


def note(text):
    """One line in the container's log. Never a header, a body or an
    exception's text: any of them may hold the key."""
    try:
        sys.stderr.write(text + "\n")
        sys.stderr.flush()
    except OSError:
        pass


class Budget:
    """R141 M1: a bound on the bytes of request bodies held at once."""

    def __init__(self, total):
        self.free = total
        self.cond = threading.Condition()

    def take(self, n, timeout):
        with self.cond:
            if not self.cond.wait_for(lambda: self.free >= n, timeout):
                return False
            self.free -= n
            return True

    def give(self, n):
        with self.cond:
            self.free += n
            self.cond.notify_all()


BODIES = Budget(BODY_BUDGET)


class BillReader:
    """R141 M1: reads one response's {id, model, cost} as it streams past.

    It holds one line at a time (or a body that is not a stream, up to KEEP),
    so the size of an answer does not decide the sidecar's memory. The values
    are the ones the whole-body parse gave: the first id, the first model and
    the last `usage.cost`.
    """

    def __init__(self, encoding=""):
        # R108 S3: a gzip response's usage is inside the compressed bytes;
        # the client still receives the compressed body.
        self.unzip = (zlib.decompressobj(31)
                      if "gzip" in (encoding or "").lower() else None)
        self.id = None
        self.model = None
        self.cost = None
        self.line = bytearray()   # the current line, up to KEEP bytes
        self.line_tail = bytearray()  # its last bytes, once it is longer
        self.other = bytearray()  # lines that are not `data:`, up to KEEP
        self.other_tail = bytearray()
        self.stream = False

    def feed(self, chunk):
        if self.unzip is None:
            self._bytes(chunk)
            return
        try:
            # At most 64 KB at a time: a small answer can unpack to a big one.
            data = self.unzip.decompress(chunk, 65536)
            while data:
                self._bytes(data)
                data = self.unzip.decompress(self.unzip.unconsumed_tail, 65536)
        except zlib.error:
            self.unzip = None

    @staticmethod
    def _add(head, tail, data):
        room = KEEP - len(head)
        if room > 0:
            head += data[:room]
            data = data[room:]
        if data:
            tail += data
            if len(tail) > EDGE:
                del tail[:-EDGE]

    def _bytes(self, data):
        start = 0
        while True:
            end = data.find(b"\n", start)
            if end < 0:
                self._add(self.line, self.line_tail, data[start:])
                return
            self._add(self.line, self.line_tail, data[start:end])
            self._end_line()
            start = end + 1

    def _end_line(self):
        line, tail = self.line, self.line_tail
        self.line, self.line_tail = bytearray(), bytearray()
        if line.startswith(b"data: "):
            # Only a line that can still change the record is parsed.
            if tail:
                self._scan(line, tail)
            elif (not self.id or not self.model
                    or b'"usage"' in line):
                try:
                    self._value(json.loads(line[6:].strip()))
                except (ValueError, RecursionError):
                    pass
        elif not self.stream and (line or tail):
            self._add(self.other, self.other_tail, line)
            self._add(self.other, self.other_tail, tail or b"\n")

    def _value(self, v):
        if not isinstance(v, dict):
            return
        self.stream = True
        self.id = self.id or v.get("id")
        self.model = self.model or v.get("model")
        usage = v.get("usage")
        if isinstance(usage, dict) and isinstance(
                usage.get("cost"), (int, float)):
            self.cost = usage["cost"]

    def _scan(self, head, tail):
        """A value too long to hold: its first fields and its `usage`. Quotes
        inside a JSON string are escaped, so text cannot pass for a field."""
        if len(tail) < EDGE:
            # Nothing was dropped between the two: `usage` may sit on the cut.
            tail = head[-EDGE:] + tail
        head = bytes(head[:EDGE])
        for name in ("id", "model"):
            m = re.search(rb'"%s"\s*:\s*"([^"\\]+)"' % name.encode(), head)
            if m and not getattr(self, name):
                setattr(self, name, m.group(1).decode("utf-8", "replace"))
        usage = tail.rfind(b'"usage"')
        if usage >= 0:
            m = re.search(rb'"cost"\s*:\s*([0-9][0-9.eE+-]*)',
                          bytes(tail[usage:]))
            if m:
                try:
                    self.cost = float(m.group(1))
                except ValueError:
                    pass

    def record(self, status, request_model):
        if self.line or self.line_tail:
            self._end_line()
        if not self.stream and self.other:
            if self.other_tail:
                self._scan(self.other, self.other_tail)
            else:
                try:
                    self._value(json.loads(self.other))
                except (ValueError, RecursionError):
                    pass
        return {"id": self.id, "model": self.model or request_model,
                "cost": self.cost, "status": status}


def billing_path(target):
    """The /api/v1 path (and query) of an origin- or absolute-form request."""
    if target.startswith("http://") or target.startswith("https://"):
        u = urllib.parse.urlsplit(target)
        return u.path + (("?" + u.query) if u.query else "")
    return target


def parse_host_port(value, default):
    """R108 S3: one host/port parse for the allowlist, the connect and the
    443 rule. Handles a bracketed IPv6 literal."""
    value = (value or "").strip()
    if value.startswith("["):
        end = value.find("]")
        if end > 0:
            host = value[1:end]
            rest = value[end + 1:]
            if rest.startswith(":"):
                try:
                    return host, int(rest[1:])
                except ValueError:
                    return host, default
            return host, default
    if value.count(":") == 1:
        host, port = value.rsplit(":", 1)
        try:
            return host, int(port)
        except ValueError:
            return value, default
    return value, default


def allowed(host, port):
    # R108 S3: the allowlist is host names on 443 only. A non-443 target
    # is refused before any DNS lookup. The test-only loopback door exists
    # solely for the tunnel-timeout fixture's ephemeral port.
    h = (host or "").lower()
    loopback_test = TEST_LOOPBACK and h in ("127.0.0.1", "localhost", "::1")
    if port != 443 and not loopback_test:
        return False
    return any(h == a or h.endswith("." + a) for a in ALLOW)


def public_ips(host):
    """R108 S3: resolve an allowlisted host to its public addresses. A DNS
    answer in a private, loopback, link-local (metadata), reserved,
    multicast or unspecified range is refused; the connection uses the
    checked addresses, so a rebinding answer cannot swap them."""
    try:
        infos = socket.getaddrinfo(host, None, type=socket.SOCK_STREAM)
    except OSError:
        return []
    ips = []
    for info in infos:
        ip = info[4][0]
        try:
            a = ipaddress.ip_address(ip)
        except ValueError:
            return []
        if not (TEST_LOOPBACK and a.is_loopback) and (
                a.is_private or a.is_loopback or a.is_link_local
                or a.is_reserved or a.is_multicast or a.is_unspecified):
            return []
        if ip not in ips:
            ips.append(ip)
    return ips


def connect_any(ips, port):
    """R141 M2: the first address that answers. A host without an IPv6 route
    used to fail on the IPv6 address and never try the IPv4 one."""
    last = OSError("no address")
    for ip in ips[:4]:
        try:
            return socket.create_connection((ip, port), timeout=15)
        except OSError as exc:
            last = exc
    raise last


def refuse(client, status, text):
    """A short answer to a request that is not forwarded."""
    client.sendall(("HTTP/1.1 %s\r\nContent-Type: text/plain\r\n"
                    "Content-Length: %d\r\nConnection: close\r\n\r\n%s"
                    % (status, len(text), text)).encode("latin1"))


class BadBody(Exception):
    """A request body that is malformed, cut short or too large."""


def read_exact(client, buf, need):
    while len(buf) < need:
        chunk = client.recv(65536)
        if not chunk:
            raise BadBody("400 Bad Request")
        buf += chunk


def read_chunked(client, raw):
    # R108 S3: a chunked request body is read and de-chunked before it is
    # forwarded (and before the request model is read).
    raw = bytearray(raw)
    body = bytearray()
    while True:
        while b"\r\n" not in raw:
            if len(raw) > 4096:
                raise BadBody("400 Bad Request")
            read_exact(client, raw, len(raw) + 1)
        line, _, raw = raw.partition(b"\r\n")
        size = chunk_size(line)
        if size is None:
            raise BadBody("400 Bad Request")
        if len(body) + size > MAX_BODY:
            raise BadBody("413 Content Too Large")
        if size == 0:
            return body
        read_exact(client, raw, size + 2)
        body += raw[:size]
        del raw[:size + 2]


def chunk_size(line):
    """R141 M2: a chunk's size, or None. `int` alone also takes a sign, and
    a negative size sent the reader backwards through its buffer."""
    text = bytes(line).split(b";")[0].strip()
    if not re.fullmatch(rb"[0-9a-fA-F]{1,16}", text):
        return None
    return int(text, 16)


def handle_billing(client, head, method, path):
    # `head` may already hold the first body bytes (the recv read past
    # the blank line); split them out before reading the rest.
    parts = head.split(b"\r\n\r\n", 1)
    head = parts[0] + b"\r\n\r\n"
    body = parts[1] if len(parts) > 1 else b""
    lines = parts[0].decode("latin1").split("\r\n")
    headers = {}
    for ln in lines[1:]:
        if not ln:
            break
        k, _, v = ln.partition(":")
        headers[k.strip().lower()] = v.strip()
    chunked = "chunked" in headers.get("transfer-encoding", "").lower()
    clen = 0
    if not chunked:
        try:
            clen = max(0, int(headers.get("content-length") or 0))
        except ValueError:
            clen = 0
    if clen > MAX_BODY:
        note("refused: a request body of %d bytes" % clen)
        refuse(client, "413 Content Too Large", "request body too large")
        return
    held = MAX_BODY if chunked else clen
    if not BODIES.take(held, 60):
        note("refused: no room for a request body")
        refuse(client, "503 Service Unavailable", "proxy busy")
        return
    try:
        if chunked:
            body = read_chunked(client, body)
            # Its size is known now; the rest of the room is free again.
            BODIES.give(held - len(body))
            held = len(body)
        else:
            body = bytearray(body)
            read_exact(client, body, clen)
        forward_billed(client, method, path, headers, body)
    except BadBody as exc:
        note("refused: %s" % exc)
        refuse(client, str(exc), "bad request body")
    finally:
        BODIES.give(held)


def request_model_of(method, body):
    """The request's model, for an answer that names none."""
    if method != "POST" or not body:
        return None
    try:
        return json.loads(body.decode("utf-8", "replace")).get("model")
    except Exception:
        return None


def forward_billed(client, method, path, headers, body):
    marker = ""
    if BILL_OPEN:
        marker = os.path.join(BILL_OPEN, "%d-%s" % (os.getpid(), uuid.uuid4().hex))
        try:
            with open(marker, "w") as mf:
                mf.write("%s %s\n" % (method, path))
        except OSError:
            marker = ""
    fwd = {k: headers[k] for k in ("authorization", "content-type", "accept")
           if k in headers}
    fwd_path = (UP.path.rstrip("/") + path) if UP.path else path
    if UP.scheme == "https":
        conn = http.client.HTTPSConnection(
            UP.hostname, UP.port or 443, timeout=180)
    else:
        conn = http.client.HTTPConnection(
            UP.hostname, UP.port or 80, timeout=180)
    bill = BillReader()
    status = 502
    headers_sent = False
    client_ok = True

    def send_client(data):
        nonlocal client_ok
        if not client_ok:
            return
        try:
            client.sendall(data)
        except OSError:
            # R87 F1: a client that hangs up mid-stream must not stop the
            # upstream read; the bill is still owed.
            client_ok = False

    try:
        conn.request(method, fwd_path, body, fwd)
        resp = conn.getresponse()
        status = resp.status
        reason = resp.reason or "OK"
        ctype = resp.getheader("Content-Type") or "application/json"
        cenc = resp.getheader("Content-Encoding")
        bill = BillReader(cenc)
        # R87 F1: forward the status line and headers at once, then each
        # body chunk as it arrives (SSE or chunked or close-delimited),
        # never buffering the whole answer.
        head = "HTTP/1.1 %d %s\r\nContent-Type: %s\r\n" % (
            status, reason, ctype)
        if cenc:
            head += "Content-Encoding: %s\r\n" % cenc
        head += "Connection: close\r\n\r\n"
        send_client(head.encode("latin1"))
        headers_sent = True
        while True:
            try:
                # `read1` returns as soon as some bytes are available; a
                # plain `read(n)` would wait for n bytes (or EOF) and
                # buffer the stream again.
                chunk = resp.read1(65536)
            except Exception:
                # The 180 s socket timeout is a per-read guard; a timeout
                # ends the stream (the log keeps what arrived).
                break
            if not chunk:
                break
            bill.feed(chunk)
            send_client(chunk)
    except Exception as exc:
        if not headers_sent:
            status = 502
            send_client(
                ("HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/plain\r\n"
                 "Connection: close\r\n\r\n").encode("latin1")
                + ("billing proxy error: %s" % exc).encode())
        note("upstream: %s after the headers: %s"
             % (type(exc).__name__, headers_sent))
    finally:
        conn.close()
    if method == "POST":
        record = bill.record(status, None)
        if not record["model"]:
            record["model"] = request_model_of(method, body)
        # R108 S3: handler threads share the log; one lock per append.
        with BILL_LOCK:
            try:
                with open(BILL_LOG, "a") as f:
                    f.write(json.dumps(record) + "\n")
            except OSError as exc:
                note("the bill was not written: errno %s" % exc.errno)
    if marker:
        try:
            os.remove(marker)
        except OSError:
            pass


def pipe(a, b, ended):
    """Copy a to b until a ends, then end b's input. Once the other direction
    has ended too, HALF_CLOSE_SECS of silence end this one, or a peer that
    never closes would hold the tunnel for good. While both are open there is
    no idle limit."""
    quiet = 0
    try:
        while quiet < HALF_CLOSE_SECS:
            if not select.select([a], [], [], 1)[0]:
                quiet = quiet + 1 if ended.is_set() else 0
                continue
            quiet = 0
            d = a.recv(65536)
            if not d:
                break
            b.sendall(d)
    except (OSError, ValueError):
        pass
    finally:
        ended.set()
        for s in (a, b):
            try:
                s.shutdown(socket.SHUT_WR)
            except OSError:
                pass


def tunnel(client, ips, port):
    if not TUNNELS.acquire(blocking=False):
        note("refused: %d tunnels are open" % MAX_TUNNELS)
        refuse(client, "503 Service Unavailable", "too many tunnels")
        return
    upstream = None
    try:
        upstream = connect_any(ips, port)
        # R108 S3: the 60 s header-read guard must not time out an idle
        # tunnel. `pipe` reads only what is ready, so this limit is for a
        # peer that takes nothing.
        client.settimeout(60)
        upstream.settimeout(60)
        ended = threading.Event()
        client.sendall(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        back = threading.Thread(
            target=pipe, args=(upstream, client, ended), daemon=True)
        back.start()
        pipe(client, upstream, ended)
        back.join()
    finally:
        # R141 M2: also when the client is gone before the 200 is sent.
        if upstream is not None:
            upstream.close()
        TUNNELS.release()


def handle(client):
    try:
        # R93 G4: a client that connects and sends nothing must not pin a
        # handler thread forever.
        client.settimeout(60)
        head = b""
        while b"\r\n\r\n" not in head:
            chunk = client.recv(4096)
            if not chunk:
                client.close()
                return
            head += chunk
        lines = head.decode("latin1").split("\r\n")
        method, target = lines[0].split()[:2]
        host = ""
        for ln in lines[1:]:
            if ln.lower().startswith("host:"):
                host = ln[5:].strip()
                break
        # R108 S3: one host/port parse; the billing host is the sidecar's
        # own name on its port, the egress rule is 443 only.
        if method.upper() == "CONNECT":
            up_host, up_port = parse_host_port(target, 443)
            host = target
        else:
            up_host, up_port = parse_host_port(host, 443)
            if target.startswith("http://") or target.startswith("https://"):
                u = urllib.parse.urlsplit(target)
                up_host, up_port = parse_host_port(u.netloc, 443)
        # R85 F1: the billing path, before the allowlist (the sidecar's
        # own host is not on it).
        if BILL_LOG and host.split(":")[0] in (
                "egress-proxy", "localhost", "127.0.0.1"):
            path = billing_path(target)
            if path.startswith("/api/v1/"):
                handle_billing(client, head, method, path)
                return
        if not up_host or not allowed(up_host, up_port):
            client.sendall(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 9\r\n\r\nFORBIDDEN")
            client.close()
            return
        ips = public_ips(up_host)
        if not ips:
            client.sendall(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 9\r\n\r\nFORBIDDEN")
            client.close()
            return
        if method.upper() == "CONNECT":
            tunnel(client, ips, up_port)
        else:
            upstream = connect_any(ips, up_port)
            upstream.sendall(head)
            resp_head = b""
            upstream.settimeout(30)
            while b"\r\n\r\n" not in resp_head:
                try:
                    chunk = upstream.recv(65536)
                except OSError:
                    break
                if not chunk:
                    break
                resp_head += chunk
            # Split headers/body-so-far; honor framing so keep-alive
            # upstreams don't hang the relay.
            parts = resp_head.split(b"\r\n\r\n", 1)
            headers = parts[0].decode("latin1") if parts else ""
            buffered = parts[1] if len(parts) > 1 else b""
            body = buffered
            clen = None
            chunked = False
            for ln in headers.split("\r\n")[1:]:
                k, _, v = ln.partition(":")
                if k.strip().lower() == "content-length":
                    try:
                        clen = int(v.strip())
                    except ValueError:
                        clen = None
                if k.strip().lower() == "transfer-encoding" and "chunked" in v.lower():
                    chunked = True
            try:
                if chunked:
                    # Read the whole chunk stream, then de-chunk it. `body`
                    # was seeded with `buffered` above for the content-length
                    # and unframed paths; start clean here, or the buffered
                    # prefix is counted twice and the de-chunk pass below
                    # re-parses it as a size line.
                    body = b""
                    raw = buffered
                    while True:
                        while b"\r\n" not in raw:
                            chunk = upstream.recv(65536)
                            if not chunk:
                                break
                            raw += chunk
                        if not raw:
                            break
                        ln, _, rest = raw.partition(b"\r\n")
                        size = chunk_size(ln)
                        if size is None:
                            # R141 M2: not a chunk stream (any more).
                            break
                        need = len(ln) + 2 + size + 2
                        if len(body) + need > MAX_RELAY:
                            note("cut: a relayed answer over the limit")
                            break
                        while len(raw) < need:
                            chunk = upstream.recv(65536)
                            if not chunk:
                                break
                            raw += chunk
                        # Accumulate every frame. Assigning here overwrote the
                        # frames already collected, so only the last survived --
                        # and when the last frame is the terminal 0-chunk, the
                        # client got a 200 with an empty body.
                        body += raw[:need]
                        if size == 0:
                            break
                        raw = raw[need:]
                    # Re-emit de-chunked as content-length for simplicity.
                    payload = b""
                    raw = body
                    while raw:
                        ln, _, rest = raw.partition(b"\r\n")
                        size = chunk_size(ln)
                        if not size:
                            break
                        payload += rest[:size]
                        raw = rest[size + 2:]
                    hlines = [l for l in headers.split("\r\n") if not l.lower().startswith("transfer-encoding")]
                    hlines.append("Content-Length: %d" % len(payload))
                    resp = ("\r\n".join(hlines) + "\r\n\r\n").encode("latin1") + payload
                elif clen is not None:
                    need = min(clen, MAX_RELAY) - len(buffered)
                    while need > 0:
                        try:
                            chunk = upstream.recv(min(65536, need))
                        except OSError:
                            break
                        if not chunk:
                            break
                        body += chunk
                        need -= len(chunk)
                    resp = (headers + "\r\n\r\n").encode("latin1") + body
                else:
                    # No framing: read until close with a hard cap (agents
                    # fetch manifests, not streams).
                    while len(body) < MAX_RELAY:
                        try:
                            chunk = upstream.recv(65536)
                        except OSError:
                            break
                        if not chunk:
                            break
                        body += chunk
                    resp = (headers + "\r\n\r\n").encode("latin1") + body
            except OSError:
                resp = (headers + "\r\n\r\n").encode("latin1") + body
            try:
                client.sendall(resp)
            except OSError:
                pass
            upstream.close()
    except Exception as exc:
        note("handler: %s" % type(exc).__name__)
    finally:
        client.close()


def serve(client):
    try:
        handle(client)
    finally:
        SLOTS.release()


srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
srv.bind(("0.0.0.0", PORT))
srv.listen(256)
note("listening on %d" % PORT)
while True:
    # R93 G4: one bad connection (or a failed thread start) must not kill
    # the sidecar, or the run's bill and the whole session are lost.
    # R141 M1: a free handler first, then a connection for it.
    SLOTS.acquire()
    try:
        c, _ = srv.accept()
    except OSError:
        SLOTS.release()
        continue
    try:
        threading.Thread(target=serve, args=(c,), daemon=True).start()
    except Exception as exc:
        SLOTS.release()
        note("no handler thread: %s" % type(exc).__name__)
        try:
            c.close()
        except OSError:
            pass
