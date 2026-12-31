#!/usr/bin/env python3
"""Local login, sign-up and payment pages for the real-browser (Tier B) tests.

By default it serves on http://localhost:8765 (loopback http is allowed by the
helper, so no certificate is needed). With --https it serves the same pages
over TLS on the hosts in site.json, port 8766, with a certificate authority
(CA) made for this run. Both listen on loopback only.

Every form submission is recorded and can be read back from /submissions as
JSON (POST /reset empties it); the test runner uses that as the oracle.

Pages:
  /simple          username + password, username focused on load
  /simple-pw       same form, password focused on load
  /react           inputs whose value only counts if it arrived as typed
                   input events (like framework-controlled inputs)
  /twostep         username only; then /twostep/password
  /iframe-same     the simple form inside a same-origin iframe
  /iframe-cross    the simple form inside an iframe from another host: 127.0.0.1, or the
                   "frame" host of site.json with --https
  /focus-steal     password focused; after 3 typed characters a script moves
                   focus to a search box, and the page reports what it got
  /otp             one-time code field (checked against the fixture secret)

Pages for saving a login. ?focus=NAME chooses the field with the focus, by its
name in SAVE_FIELDS; without it, it is the first one, on /signup-steal the
password:
  /signup          username, new password, repeat password
  /change-password current, new and repeat password
  /signup-cross    the sign-up form (/signup-frame) in an iframe from the frame
                   host
  /signup-steal    the sign-up form and a search box; after 3 characters of the
                   password a script moves the focus there, and the page reports
                   what it got

Payment pages, for invented cards only. ?focus=NAME chooses the field with the
focus, by its name in CARD_FIELDS; without it, it is the first one:
  /pay             number, name, expiry, security code and ZIP on the page
  /pay-split       month and year as two fields, the year with four digits
  /pay-select      month and year as dropdowns
  /pay-frames      name and ZIP on the page; number, expiry and code in a frame
                   each, from the frame host
  /pay-one-frame   all fields in one frame from the frame host
  /pay-format      the number field puts in spaces while you type
  /pay-auto        a field that is full moves the focus to the next one
  /pay-auto-frames the same, with one frame per field
  /pay-shipping    after the code, a shipping address with a ZIP of its own
  /pay-otp         a one-time code field right after the expiry
  /pay-email       an e-mail field right after the expiry

A payment page never submits and never navigates. 1.5 s after the last input
it sends a copy of its form to /submit/<page> and stays where it is; the last
copy counts. Each frame does that for its own fields, to its own host. A copy
also has "tabs" and "returns": how often those keys were pressed there.

Usage: server.py [port]
       server.py --https [--port N] [--info FILE]

--info writes a JSON file once the site serves: the port, the base URL of the
"login", "frame" and "lookalike" hosts, and the path of the CA's certificate
("ca"). The hosts don't resolve by themselves; a client has to be pointed to
127.0.0.1. When the site stops, that file and the certificates are deleted.
"""

import argparse
import base64
import contextlib
import errno
import hashlib
import hmac
import json
import os
import shutil
import signal
import socket
import ssl
import struct
import sys
import tempfile
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

TOTP_SECRET = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
SUBMISSIONS = []
# How long a client may take for the TLS handshake.
HANDSHAKE_SECONDS = 10

STYLE = "<style>body{font:16px -apple-system,sans-serif;margin:3em}input{display:block;margin:.5em 0;font-size:16px;padding:4px}</style>"


def totp(t):
    key = base64.b32decode(TOTP_SECRET)
    h = hmac.new(key, struct.pack(">Q", int(t) // 30), hashlib.sha1).digest()
    o = h[19] & 15
    return "%06d" % ((struct.unpack(">I", h[o:o + 4])[0] & 0x7FFFFFFF) % 1000000)


def form(case, fields, focus, extra=""):
    inputs = ""
    for name, typ in fields:
        af = " autofocus" if name == focus else ""
        ac = ' autocomplete="one-time-code"' if name == "code" else ""
        label = "Verification code" if name == "code" else name
        inputs += f'<input name="{name}" type="{typ}" placeholder="{label}" aria-label="{label}"{af}{ac}>'
    return f"""<!doctype html><title>{case}</title>{STYLE}
<h1>{case}</h1>
<form id="f" method="post" action="/submit/{case}">{inputs}<button>Sign in</button></form>{extra}"""


REACT = """<!doctype html><title>react</title>""" + STYLE + """
<h1>react</h1>
<form id="f" method="post" action="/submit/react">
<input id="u" name="username" placeholder="username" autofocus>
<input id="p" name="password" type="password" placeholder="password">
<input type="hidden" name="via_events" id="ve">
<button>Sign in</button></form>
<script>
// Like a controlled input: only values that arrived through input events
// count. A value set without events would be replaced on submit.
const state = {username: "", password: ""};
for (const el of [u, p]) el.addEventListener("input", e => state[e.target.name] = e.target.value);
f.addEventListener("submit", () => {
  ve.value = (u.value === state.username && p.value === state.password) ? "yes" : "no";
  u.value = state.username; p.value = state.password;
});
</script>"""

# Needs the form as f, the password field as p and the search box as s.
STEAL_SCRIPT = """<script>
let stolen = false;
p.addEventListener("input", () => {
  if (!stolen && p.value.length >= 3) {
    stolen = true; s.focus();
    setTimeout(() => f.submit(), 2500);
  }
});
</script>"""

FOCUS_STEAL = """<!doctype html><title>focus-steal</title>""" + STYLE + """
<h1>focus-steal</h1>
<form id="f" method="post" action="/submit/focus-steal">
<input name="password" id="p" type="password" placeholder="password" autofocus>
<input name="search" id="s" placeholder="search">
</form>
""" + STEAL_SCRIPT


def iframe(case, src):
    return f"""<!doctype html><title>{case}</title>{STYLE}<h1>{case}</h1>
<iframe src="{src}" width="500" height="300" style="border:1px solid #888"></iframe>"""


# Name: label, type, autocomplete value.
SAVE_FIELDS = {
    "username": ("Username", "text", "username"),
    "password": ("Password", "password", "new-password"),
    "current": ("Current password", "password", "current-password"),
    "new": ("New password", "password", "new-password"),
    "repeat": ("Repeat password", "password", "new-password"),
    "search": ("Search", "text", "off"),
}
# Path: the fields in order, the one with the focus, the button.
SAVE_PAGES = {
    "/signup": (["username", "password", "repeat"], "username", "Sign up"),
    "/change-password": (["current", "new", "repeat"], "current", "Change password"),
    "/signup-frame": (["username", "password", "repeat"], "username", "Sign up"),
    "/signup-steal": (["username", "password", "repeat", "search"], "password", "Sign up"),
}


def save_page(path, focus):
    names, first, button = SAVE_PAGES[path]
    if focus not in names:
        focus = first
    case = path[1:]
    body = ""
    for name in names:
        label, typ, autocomplete = SAVE_FIELDS[name]
        af = " autofocus" if name == focus else ""
        body += (f'<label for="{name}">{label}</label>'
                 f'<input id="{name}" name="{name}" type="{typ}" autocomplete="{autocomplete}"{af}>')
    extra = ""
    if path == "/signup-steal":
        extra = "<script>const {password: p, search: s} = f.elements;</script>" + STEAL_SCRIPT
    return f"""<!doctype html><title>{case}</title>{STYLE}
<h1>{case}</h1>
<form id="f" method="post" action="/submit/{case}">{body}<button>{button}</button></form>{extra}"""


# Name: label, placeholder, autocomplete value, other attributes. "month-list"
# and "year-list" are dropdowns.
CARD_FIELDS = {
    "number": ("Card number", "", "cc-number", 'inputmode="numeric"'),
    "name": ("Name on card", "", "cc-name", ""),
    "expiry": ("Expiry date", "MM / YY", "cc-exp", 'inputmode="numeric"'),
    "month": ("Expiry month", "MM", "cc-exp-month", 'inputmode="numeric"'),
    "year": ("Expiry year", "YYYY", "cc-exp-year", 'inputmode="numeric"'),
    "month-list": ("Expiry month", "", "cc-exp-month", ""),
    "year-list": ("Expiry year", "", "cc-exp-year", ""),
    "code": ("Security code", "CVC", "cc-csc", 'inputmode="numeric"'),
    "zip": ("ZIP code", "", "postal-code", ""),
    # In a group "Shipping address"; only the group says so.
    "zip-2": ("ZIP code", "", "postal-code", ""),
    "otp": ("One-time code", "", "one-time-code", 'inputmode="numeric"'),
    "email": ("Email", "", "email", 'type="email"'),
}
CHOICES = {"month-list": [f"{m:02}" for m in range(1, 13)], "year-list": [str(y) for y in range(2026, 2041)]}
# How many characters fill a field, on the pages that move on by themselves.
# A name is never full.
FULL = {"number": 16, "expiry": 5, "code": 3, "zip": 5}

ALL_FIELDS = ["number", "name", "expiry", "code", "zip"]
# The fields of each payment page in order. A list inside is one frame.
PAY_PAGES = {
    "pay": ALL_FIELDS,
    "pay-split": ["number", "name", "month", "year", "code", "zip"],
    "pay-select": ["number", "month-list", "year-list", "code"],
    "pay-frames": ["name", ["number"], ["expiry"], ["code"], "zip"],
    "pay-one-frame": [ALL_FIELDS],
    "pay-format": ["number", "expiry", "code"],
    "pay-auto": ["name", "number", "expiry", "code", "zip"],
    "pay-auto-frames": [["name"], ["number"], ["expiry"], ["code"], ["zip"]],
    "pay-shipping": ["number", "name", "expiry", "code", "zip-2"],
    "pay-otp": ["number", "expiry", "otp", "code"],
    "pay-email": ["number", "expiry", "email", "code"],
}

PAY_STYLE = "<style>select{display:block;margin:.5em 0;font-size:16px}iframe{display:block;border:0}</style>"
FRAME_STYLE = "<style>body{margin:0}</style>"

PAY_SCRIPT = r"""<script>
const form = document.querySelector("form");
const fields = [...form.querySelectorAll("input, select")];
const frameList = [...document.querySelectorAll("iframe")];
const keys = {Tab: 0, Enter: 0};
let timer;

function copyLater() {
  clearTimeout(timer);
  timer = setTimeout(() => {
    const copy = new URLSearchParams(new FormData(form));
    copy.set("tabs", keys.Tab);
    copy.set("returns", keys.Enter);
    fetch(form.getAttribute("action"), {method: "POST", body: copy});
  }, 1500);
}

function moveOn(field) {
  const next = fields[fields.indexOf(field) + 1];
  if (next) next.focus();
  else if (parent !== window) parent.postMessage("next", "*");
}

form.addEventListener("submit", e => e.preventDefault());
addEventListener("keydown", e => {
  if (!Object.hasOwn(keys, e.key)) return;
  keys[e.key] += 1;
  copyLater();
}, true);
for (const field of fields) field.addEventListener("input", () => {
  if (field.dataset.format) field.value = field.value.replace(/\D/g, "").replace(/(\d{4})(?=\d)/g, "$1 ");
  copyLater();
  if (field.dataset.full && field.value.length >= Number(field.dataset.full)) moveOn(field);
});

// A frame that is full tells the page, and the page gives the focus to the
// next frame. The messages have no values in them.
addEventListener("message", e => {
  if (parent !== window && e.source === parent) return fields[0].focus();
  const from = frameList.findIndex(f => f.contentWindow === e.source);
  const next = frameList[from + 1];
  if (from < 0 || !next) return;
  next.contentWindow.focus();
  next.contentWindow.postMessage("focus", new URL(next.src).origin);
});

const first = document.querySelector("[autofocus]");
if (first) first.focus();
</script>"""


def card_field(case, name, focus):
    label, placeholder, autocomplete, attrs = CARD_FIELDS[name]
    # The browser's own suggestions stay away, except on the plain page, which
    # shows what a browser passes on of these values.
    if case != "pay" and name != "otp":
        autocomplete = "off"
    attrs = f'id="{name}" name="{name}" autocomplete="{autocomplete}" {attrs}'
    if name == focus:
        attrs += " autofocus"
    if case.startswith("pay-auto") and name in FULL:
        attrs += f' data-full="{FULL[name]}"'
    if case == "pay-format" and name == "number":
        attrs += ' data-format="yes"'
    if name in CHOICES:
        options = "".join(f"<option>{c}</option>" for c in CHOICES[name])
        control = f'<select {attrs}><option value="">Choose</option>{options}</select>'
    else:
        control = f'<input placeholder="{placeholder}" {attrs}>'
    field = f'<label for="{name}">{label}</label>{control}'
    if name == "zip-2":
        return f'<div role="group" aria-label="Shipping address"><h2>Shipping address</h2>{field}</div>'
    return field


def pay_frame_path(case, names):
    return f"/{case}/{names[0] if len(names) == 1 else 'fields'}"


def pay_page(case, focus, frame_url):
    """A payment page; `frame_url` gives the address of a path on the frame host."""
    names = [n for part in PAY_PAGES[case] for n in (part if isinstance(part, list) else [part])]
    if focus not in names:
        focus = names[0]
    body = ""
    for part in PAY_PAGES[case]:
        if isinstance(part, list):
            src = frame_url(pay_frame_path(case, part)) + (f"?focus={focus}" if focus in part else "")
            body += f'<iframe src="{src}" width="500" height="{80 * len(part)}"></iframe>'
        else:
            body += card_field(case, part, focus)
    return f"""<!doctype html><title>{case}</title>{STYLE}{PAY_STYLE}<h1>{case}</h1>
<form method="post" action="/submit/{case}">{body}<button>Pay</button></form>{PAY_SCRIPT}"""


def pay_frame(case, names, focus):
    """What is inside a frame of a payment page."""
    body = "".join(card_field(case, n, focus) for n in names)
    return f"""<!doctype html><title>{case} frame</title>{STYLE}{PAY_STYLE}{FRAME_STYLE}
<form method="post" action="/submit/{case}">{body}</form>{PAY_SCRIPT}"""


def pay_pages(focus, frame_url):
    """Path: page, for every payment page and the pages inside their frames."""
    pages = {}
    for case, parts in PAY_PAGES.items():
        pages[f"/{case}"] = lambda case=case: pay_page(case, focus, frame_url)
        for names in parts:
            if isinstance(names, list):
                pages[pay_frame_path(case, names)] = lambda case=case, names=names: pay_frame(case, names, focus)
    return pages


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def send(self, body, status=200, ctype="text/html; charset=utf-8", headers=None):
        b = body.encode()
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(b)))
        self.send_header("Cache-Control", "no-store")
        for k, v in (headers or {}).items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(b)

    def host(self):
        """The host the request is for, without the port."""
        try:
            return urllib.parse.urlsplit("//" + self.headers.get("Host", "")).hostname or ""
        except ValueError:
            return ""

    def refused(self):
        """Answers a request for a host that this site doesn't serve."""
        if self.server.hosts is None or self.host() in self.server.hosts:
            return False
        # Closing with an unread body would reset the connection.
        self.rfile.read(int(self.headers.get("Content-Length") or 0))
        self.send("this site doesn't serve that host", 421, "text/plain")
        return True

    def do_GET(self):
        if self.refused():
            return
        url = urllib.parse.urlparse(self.path)
        path = url.path
        focus = urllib.parse.parse_qs(url.query).get("focus", [""])[0]
        pages = {
            "/simple": lambda: form("simple", [("username", "text"), ("password", "password")], "username"),
            "/simple-pw": lambda: form("simple-pw", [("username", "text"), ("password", "password")], "password"),
            "/frame": lambda: form("frame", [("username", "text"), ("password", "password")], "username",
                                   "<script>document.querySelector('input').focus()</script>"),
            "/react": lambda: REACT,
            "/twostep": lambda: form("twostep", [("username", "text")], "username"),
            "/twostep/password": lambda: form("twostep-password", [("password", "password")], "password"),
            "/iframe-same": lambda: iframe("iframe-same", "/frame"),
            "/iframe-cross": lambda: iframe("iframe-cross", self.server.frame_url("/frame")),
            "/focus-steal": lambda: FOCUS_STEAL,
            "/otp": lambda: form("otp", [("code", "text")], "code"),
            **{p: lambda p=p: save_page(p, focus) for p in SAVE_PAGES},
            "/signup-cross": lambda: iframe("signup-cross", self.server.frame_url("/signup-frame")),
            **pay_pages(focus, self.server.frame_url),
        }
        if path == "/submissions":
            return self.send(json.dumps(SUBMISSIONS), ctype="application/json")
        if path == "/":
            links = "".join(f'<li><a href="{p}">{p}</a></li>' for p in pages)
            return self.send(f"<!doctype html>{STYLE}<h1>wardenfill fixture site</h1><ul>{links}</ul>")
        if path in pages:
            return self.send(pages[path]())
        self.send("not found", 404, "text/plain")

    def do_POST(self):
        if self.refused():
            return
        path = urllib.parse.urlparse(self.path).path
        if path == "/reset":
            SUBMISSIONS.clear()
            return self.send("ok", ctype="text/plain")
        if not path.startswith("/submit/"):
            return self.send("not found", 404, "text/plain")
        case = path[len("/submit/"):]
        n = int(self.headers.get("Content-Length") or 0)
        values = {k: v[0] for k, v in urllib.parse.parse_qs(self.rfile.read(n).decode(), keep_blank_values=True).items()}
        entry = {"case": case, "values": values, "at": time.time(),
                 "host": self.host(), "scheme": self.server.scheme}
        if case == "otp":
            now = time.time()
            entry["code_valid"] = values.get("code") in {totp(now - 30), totp(now), totp(now + 30)}
        SUBMISSIONS.append(entry)
        if case == "twostep":
            return self.send("", 303, headers={"Location": "/twostep/password"})
        self.send(f"<!doctype html>{STYLE}<h1>Received {case}</h1>")


class Server(ThreadingHTTPServer):
    scheme = "http"
    # The hosts it answers for; None is any.
    hosts = None

    def frame_url(self, path):
        return f"http://127.0.0.1:{self.server_address[1]}{path}"


class Server6(Server):
    address_family = socket.AF_INET6


class TLSServer(Server):
    scheme = "https"
    # A second site on the same port must fail, not share it.
    allow_reuse_port = False
    # Set once the certificates exist, before the first connection is accepted.
    context = None
    frame_host = None

    def frame_url(self, path):
        return f"https://{self.frame_host}:{self.server_address[1]}{path}"

    def process_request_thread(self, request, client_address):
        # The handshake is done here, in the connection's own thread, so that a
        # client that says nothing can't keep others waiting.
        try:
            request.settimeout(HANDSHAKE_SECONDS)
            # This takes the socket over: from here on, close the wrapped one.
            request = self.context.wrap_socket(request, server_side=True, do_handshake_on_connect=False)
            request.do_handshake()
            request.settimeout(None)
        except OSError:  # includes every TLS error
            return self.shutdown_request(request)
        super().process_request_thread(request, client_address)


class TLSServer6(TLSServer):
    address_family = socket.AF_INET6


def serve_http(port):
    # Loopback only, on both IPv4 and IPv6 ("localhost" can resolve to either).
    servers = [Server(("127.0.0.1", port), Handler)]
    try:
        servers.append(Server6(("::1", port), Handler))
    except OSError:
        pass
    for s in servers[1:]:
        threading.Thread(target=s.serve_forever, daemon=True).start()
    print(f"fixture site on http://localhost:{port}", flush=True)
    servers[0].serve_forever()


def bind_https(port):
    """Listens on 127.0.0.1 and, if this machine has it, on ::1."""
    servers = [TLSServer(("127.0.0.1", port), Handler)]
    try:
        servers.append(TLSServer6(("::1", servers[0].server_address[1]), Handler))
    except OSError as e:
        if e.errno not in (errno.EADDRNOTAVAIL, errno.EAFNOSUPPORT):
            servers[0].server_close()
            raise
    return servers


STOP_SIGNALS = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)


def ignore_stop_signals():
    for s in STOP_SIGNALS:
        signal.signal(s, signal.SIG_IGN)


def stop(signum, frame):
    ignore_stop_signals()  # a second one must not interrupt the cleanup
    sys.exit(128 + signum)


def serve_https(port, info):
    import certs  # only here: the http site needs none of it

    if port is None:
        port = certs.SITE["port"]
    # First, so that a busy port fails before a CA exists.
    try:
        servers = bind_https(port)
    except OSError as e:
        sys.exit(f"server.py: can't listen on port {port}: {e}")
    port = servers[0].server_address[1]

    # Always set them: a shell starts background jobs with INT ignored.
    for s in STOP_SIGNALS:
        signal.signal(s, stop)
    folder = None
    written = []
    try:
        # A signal that arrives between making the folder and knowing its name waits.
        signal.pthread_sigmask(signal.SIG_BLOCK, STOP_SIGNALS)
        folder = tempfile.mkdtemp(prefix="wardenfill-site.")
        signal.pthread_sigmask(signal.SIG_UNBLOCK, STOP_SIGNALS)

        certs.make_site_cert(folder)
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(os.path.join(folder, "site.crt"), os.path.join(folder, "site.key"))
        for s in servers:
            s.context, s.hosts, s.frame_host = context, certs.HOSTS, certs.SITE["frame"]
            threading.Thread(target=s.serve_forever, daemon=True).start()

        urls = {k: f"https://{certs.SITE[k]}:{port}" for k in ("login", "frame", "lookalike")}
        if info:
            # Renamed into place, so that a reader never sees half a file.
            written.append(info + ".part")
            with open(written[0], "w") as f:
                json.dump({"port": port, **urls, "ca": os.path.join(folder, "ca.crt")}, f, indent=2)
            written.append(info)
            os.replace(written[0], info)
        print(f"fixture site on {urls['login']}", flush=True)
        threading.Event().wait()
    except (certs.CertError, OSError) as e:
        sys.exit(f"server.py: {e}")
    finally:
        ignore_stop_signals()
        if folder:
            shutil.rmtree(folder)
        for f in written:
            with contextlib.suppress(OSError):
                os.unlink(f)


def parse_args(argv):
    parser = argparse.ArgumentParser(description="Local login pages for the real-browser tests.", allow_abbrev=False)
    parser.add_argument("http_port", metavar="port", nargs="?", type=int, help="port for http (default 8765)")
    parser.add_argument("--https", action="store_true", help="serve over TLS on the hosts in site.json")
    parser.add_argument("--port", type=int, help="port for --https (default: site.json; 0 picks a free one)")
    parser.add_argument("--info", metavar="FILE", help="with --https: write the site's URLs and CA path here")
    args = parser.parse_args(argv)
    if args.https and args.http_port is not None:
        parser.error("with --https, give the port as --port N")
    if not args.https and (args.port is not None or args.info is not None):
        parser.error("--port and --info need --https")
    return args


def main(argv):
    args = parse_args(argv)
    if not args.https:
        return serve_http(8765 if args.http_port is None else args.http_port)
    serve_https(args.port, args.info)


if __name__ == "__main__":
    main(sys.argv[1:])
