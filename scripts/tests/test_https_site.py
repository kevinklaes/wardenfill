"""Tests for the HTTPS mode of e2e/fixture-site/server.py, run as a program.

The hosts don't resolve: the client connects to 127.0.0.1 and sends the real
host name in TLS and HTTP. Nothing here touches a keychain. A missing openssl
fails these tests; none of them may be skipped.

No spec scenario ids in the names: these tests prove the site, not a fill.
"""

import html.parser
import http.client
import json
import os
import pathlib
import shutil
import signal
import socket
import ssl
import stat
import subprocess
import sys
import tempfile
import time
import unittest
import urllib.parse
from unittest import mock

FOLDER = pathlib.Path(__file__).resolve().parents[2] / "e2e" / "fixture-site"
sys.path.insert(0, str(FOLDER))

import certs  # noqa: E402
import server  # noqa: E402

LOGIN, FRAME, LOOKALIKE = certs.HOSTS
PAGES = {"/simple", "/simple-pw", "/frame", "/react", "/twostep", "/twostep/password",
         "/iframe-same", "/iframe-cross", "/focus-steal", "/otp",
         "/signup", "/change-password", "/signup-cross", "/signup-frame", "/signup-steal",
         "/pay", "/pay-split", "/pay-select", "/pay-format", "/pay-auto", "/pay-shipping", "/pay-otp", "/pay-email",
         "/pay-frames", "/pay-frames/number", "/pay-frames/expiry", "/pay-frames/code",
         "/pay-one-frame", "/pay-one-frame/fields",
         "/pay-auto-frames", "/pay-auto-frames/name", "/pay-auto-frames/number", "/pay-auto-frames/expiry",
         "/pay-auto-frames/code", "/pay-auto-frames/zip"}

# Makes the server's IPv6 listener fail with this error, whatever the machine has.
NO_IPV6 = """
def bind(self): raise OSError(errno.{error}, "simulated")
server.TLSServer6.server_bind = bind"""


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def wait_for(what, condition, seconds=20):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = condition()
        if value:
            return value
        time.sleep(0.02)
    raise AssertionError(f"timed out waiting for {what}")


class Site:
    """The server in its own process, with a TMPDIR of its own."""

    def __init__(self, https=True, port=0, patch="", path=None, ignore_int=False):
        self.root = pathlib.Path(tempfile.mkdtemp(prefix="test-https-site."))
        self.tmp, self.info_file, self.log = (self.root / n for n in ("tmp", "info.json", "log"))
        self.tmp.mkdir()
        self.port = port
        args = ["--https", "--port", str(port), "--info", str(self.info_file)] if https else [str(port)]
        # The real program, with something in it replaced first if asked.
        program = (f"import errno, sys; sys.path.insert(0, {str(FOLDER)!r}); import server\n"
                   f"{patch}\nserver.main(sys.argv[1:])")
        command = [sys.executable, *(["-c", program] if patch else [str(FOLDER / "server.py")]), *args]
        env = dict(os.environ, TMPDIR=str(self.tmp))
        if path is not None:
            env["PATH"] = str(path)

        def like_a_background_job():
            signal.signal(signal.SIGINT, signal.SIG_IGN)

        with open(self.log, "wb") as log:
            self.process = subprocess.Popen(
                command, env=env, stdin=subprocess.DEVNULL, stdout=log, stderr=log,
                preexec_fn=like_a_background_job if ignore_int else None)

    def ready(self):
        """Waits until the HTTPS site serves."""
        def there():
            if self.process.poll() is not None:
                raise AssertionError(f"the site ended: {self.output()}")
            return self.info_file.exists()
        wait_for("the site", there)
        self.info = json.loads(self.info_file.read_text())
        self.port = self.info["port"]
        self.ca = pathlib.Path(self.info["ca"])
        return self

    def output(self):
        return self.log.read_text()

    def left(self):
        """What is in TMPDIR now."""
        return sorted(str(p.relative_to(self.tmp)) for p in self.tmp.rglob("*"))

    def stop(self, signum):
        self.process.send_signal(signum)
        return self.process.wait(20)

    def discard(self):
        if self.process.poll() is None:
            self.process.kill()
        self.process.wait()
        shutil.rmtree(self.root)

    def request(self, path, host=LOGIN, data=None, context=None, header=None):
        """One request over TLS. Returns (status, headers, body)."""
        context = context or ssl.create_default_context(cafile=str(self.ca))
        body = None if data is None else urllib.parse.urlencode(data)
        with socket.create_connection(("127.0.0.1", self.port), 5) as raw:
            with context.wrap_socket(raw, server_hostname=host) as tls:
                c = http.client.HTTPConnection(host, self.port)
                c.sock = tls
                headers = {"Content-Type": "application/x-www-form-urlencoded"} if body else {}
                if header:
                    headers["Host"] = header
                c.request("GET" if data is None else "POST", path, body, headers)
                r = c.getresponse()
                return r.status, r.headers, r.read().decode()

    def submissions(self):
        return json.loads(self.request("/submissions")[2])


class Links(html.parser.HTMLParser):
    """Collects every link, frame source and form target of a page."""

    def __init__(self, page):
        super().__init__()
        self.found = []
        self.feed(page)

    def handle_starttag(self, tag, attrs):
        self.found += [v for k, v in attrs if k in ("href", "src", "action")]


class SiteTest(unittest.TestCase):
    def start(self, **options):
        site = Site(**options)
        self.addCleanup(site.discard)
        return site

    def folder(self):
        path = tempfile.mkdtemp(prefix="test-https-site.")
        self.addCleanup(shutil.rmtree, path)
        return pathlib.Path(path)

    def fake_openssl(self, script):
        """A PATH whose only program is an openssl that runs `script`."""
        folder = self.folder()
        program = folder / "openssl"
        program.write_text(f"#!/bin/sh\n{script}\n")
        program.chmod(0o755)
        return folder


class SharedSite(SiteTest):
    """Tests that can use one running site."""

    @classmethod
    def setUpClass(cls):
        cls.site = Site()
        cls.addClassCleanup(cls.site.discard)
        cls.site.ready()

    def setUp(self):
        self.assertEqual(self.site.request("/reset", data={})[0], 200)


class Tls(SharedSite):
    def test_client_that_trusts_the_ca_gets_the_page(self):
        status, _, body = self.site.request("/simple")
        self.assertEqual(status, 200)
        self.assertIn("<h1>simple</h1>", body)

    def test_default_trust_fails_the_handshake(self):
        with self.assertRaises(ssl.SSLCertVerificationError):
            self.site.request("/submit/simple", data={"username": "x"}, context=ssl.create_default_context())
        self.assertEqual(self.site.submissions(), [])

    def test_unnamed_host_fails_the_handshake(self):
        for host in ("other.wardenfill.test", "wardenfill.test", "localhost", "127.0.0.1"):
            with self.subTest(host), self.assertRaises(ssl.SSLCertVerificationError):
                self.site.request("/submit/simple", host=host, data={"username": "x"})
        self.assertEqual(self.site.submissions(), [])

    def test_plain_http_gets_no_page(self):
        with socket.create_connection(("127.0.0.1", self.site.port), 5) as s:
            s.sendall(f"GET /simple HTTP/1.1\r\nHost: {LOGIN}\r\n\r\n".encode())
            answer = b""
            try:
                while True:
                    part = s.recv(4096)
                    if not part:
                        break
                    answer += part
            except ConnectionResetError:
                pass
        self.assertNotIn(b"HTTP/", answer)
        self.assertNotIn(b"<", answer)

    def test_stuck_client_does_not_block_the_next_one(self):
        with socket.create_connection(("127.0.0.1", self.site.port), 5):
            # The request gives up after 5 s, the handshake limit is 10 s.
            self.assertEqual(self.site.request("/simple")[0], 200)

    def test_stuck_client_is_dropped_quietly(self):
        site = self.start(patch="server.HANDSHAKE_SECONDS = 0.2").ready()
        with socket.create_connection(("127.0.0.1", site.port), 5) as s:
            self.assertEqual(s.recv(1), b"")
        self.assertNotIn("Traceback", site.output())


class Listeners(SiteTest):
    def test_loopback_only(self):
        servers = server.bind_https(0)
        for s in servers:
            self.addCleanup(s.server_close)
        addresses = [s.socket.getsockname()[:2] for s in servers]
        port = addresses[0][1]
        self.assertIn(addresses, [[("127.0.0.1", port)], [("127.0.0.1", port), ("::1", port)]])

    def test_serves_without_an_ipv6_loopback(self):
        for error in ("EADDRNOTAVAIL", "EAFNOSUPPORT"):
            with self.subTest(error):
                site = self.start(patch=NO_IPV6.format(error=error)).ready()
                self.assertEqual(site.request("/simple")[0], 200)

    def test_busy_ipv6_port_is_an_error(self):
        site = self.start(patch=NO_IPV6.format(error="EADDRINUSE"))
        self.assertEqual(site.process.wait(20), 1)
        self.assertIn("can't listen on port", site.output())
        self.assertEqual(site.left(), [])


class Pages(SharedSite):
    def check_links(self, body, page_url):
        self.assertNotIn("http://", body)
        for link in Links(body).found:
            url = urllib.parse.urlsplit(urllib.parse.urljoin(page_url, link))
            self.assertEqual(url.scheme, "https", link)
            self.assertIn(url.hostname, certs.HOSTS, link)
            self.assertEqual(url.port, self.site.port, link)

    def test_info_names_the_hosts(self):
        port = self.site.port
        self.assertEqual({k: v for k, v in self.site.info.items() if k != "ca"}, {
            "port": port, "login": f"https://{LOGIN}:{port}",
            "frame": f"https://{FRAME}:{port}", "lookalike": f"https://{LOOKALIKE}:{port}"})

    def test_every_page_stays_on_https(self):
        index = self.site.request("/")[2]
        self.assertEqual(set(Links(index).found), PAGES)
        for path in sorted(PAGES | {"/"}):
            host = FRAME if path == "/frame" else LOGIN
            with self.subTest(path):
                status, _, body = self.site.request(path, host=host)
                self.assertEqual(status, 200)
                self.check_links(body, f"https://{host}:{self.site.port}{path}")

    def test_every_form_is_answered_over_https(self):
        for path in sorted(PAGES):
            for target in Links(self.site.request(path)[2]).found:
                if target.startswith("/submit/"):
                    with self.subTest(target):
                        status, _, body = self.site.request(target, data={"password": "x"})
                        self.assertIn(status, (200, 303))
                        self.check_links(body, f"https://{LOGIN}:{self.site.port}{target}")

    def test_cross_origin_frame_is_on_another_host(self):
        page = f"https://{LOGIN}:{self.site.port}/iframe-cross"
        self.assertEqual(Links(self.site.request("/iframe-cross")[2]).found,
                         [f"https://{FRAME}:{self.site.port}/frame"])
        self.assertNotEqual(FRAME, LOGIN)
        same = Links(self.site.request("/iframe-same")[2]).found
        self.assertEqual([urllib.parse.urljoin(page, u) for u in same],
                         [f"https://{LOGIN}:{self.site.port}/frame"])

    def test_two_step_redirect_stays_on_the_host(self):
        status, headers, _ = self.site.request("/submit/twostep", data={"username": "x"})
        self.assertEqual(status, 303)
        base = f"https://{LOGIN}:{self.site.port}"
        self.assertEqual(urllib.parse.urljoin(base + "/submit/twostep", headers["Location"]),
                         base + "/twostep/password")
        self.assertEqual(self.site.request(headers["Location"])[0], 200)

    def test_lookalike_serves_the_simple_page(self):
        self.assertIn(LOGIN, LOOKALIKE)
        self.assertFalse(LOOKALIKE.endswith(".wardenfill.test"))
        self.assertEqual(self.site.request("/simple", host=LOOKALIKE)[::2], self.site.request("/simple")[::2])


class Record(SharedSite):
    def test_submission_has_host_and_scheme(self):
        before = time.time()
        for host in certs.HOSTS:
            self.site.request("/submit/simple", host=host, data={"username": "u", "password": "p"})
        entries = self.site.submissions()
        for entry in entries:
            self.assertTrue(before <= entry.pop("at") <= time.time())
        self.assertEqual(entries, [
            {"case": "simple", "values": {"username": "u", "password": "p"}, "host": h, "scheme": "https"}
            for h in certs.HOSTS])

    def test_reset_empties_the_record(self):
        self.site.request("/submit/simple", data={"username": "u"})
        self.assertEqual(len(self.site.submissions()), 1)
        self.assertEqual(self.site.request("/reset", data={})[0], 200)
        self.assertEqual(self.site.submissions(), [])

    def test_one_time_code_is_checked(self):
        for code in (server.totp(time.time()), "no code"):
            self.site.request("/submit/otp", data={"code": code})
        self.assertEqual([e["code_valid"] for e in self.site.submissions()], [True, False])

    def test_unknown_host_is_refused(self):
        self.site.request("/submit/simple", data={"username": "kept"})
        for header in ("other.example", f"other.example:{self.site.port}", "localhost", "[broken"):
            with self.subTest(header):
                self.assertEqual(self.site.request("/simple", header=header)[0], 421)
                self.assertEqual(self.site.request("/submissions", header=header)[0], 421)
                self.assertEqual(self.site.request("/submit/simple", data={"a": "b"}, header=header)[0], 421)
                self.assertEqual(self.site.request("/reset", data={}, header=header)[0], 421)
        self.assertEqual([e["values"] for e in self.site.submissions()], [{"username": "kept"}])


class Ca(SharedSite):
    def openssl(self, *args):
        return subprocess.run(["openssl", *map(str, args)], check=True,
                              stdout=subprocess.PIPE, universal_newlines=True).stdout

    def handshake(self, folder, host):
        """A TLS handshake in memory with the certificate in `folder`."""
        server_context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        server_context.load_cert_chain(folder / "site.crt", folder / "site.key")
        client_context = ssl.create_default_context(cafile=str(folder / "ca.crt"))
        a, b = ssl.MemoryBIO(), ssl.MemoryBIO()
        ends = [client_context.wrap_bio(a, b, server_hostname=host),
                server_context.wrap_bio(b, a, server_side=True)]
        for _ in range(10):
            for end in list(ends):
                try:
                    end.do_handshake()
                    ends.remove(end)
                except ssl.SSLWantReadError:
                    pass
            if not ends:
                return
        self.fail("the handshake didn't finish")

    def test_files_are_private(self):
        folder = self.site.ca.parent
        self.assertEqual(stat.S_IMODE(folder.stat().st_mode), 0o700)
        for f in folder.iterdir():
            self.assertEqual(stat.S_IMODE(f.stat().st_mode), 0o600, f.name)

    def test_no_ca_key_while_serving(self):
        folder = self.site.ca.parent.name
        self.assertEqual(self.site.left(), [folder, *(f"{folder}/{n}" for n in ("ca.crt", "site.crt", "site.key"))])

    def test_valid_for_at_most_two_days(self):
        for name in ("ca.crt", "site.crt"):
            dates = self.openssl("x509", "-in", self.site.ca.parent / name, "-noout", "-dates")
            start, end = (ssl.cert_time_to_seconds(line.split("=")[1]) for line in dates.splitlines())
            self.assertLessEqual(end - start, 2 * 86400, name)
            self.assertTrue(start <= time.time() < end, name)

    def test_ca_is_limited_to_the_test_domains(self):
        text = self.openssl("x509", "-in", self.site.ca, "-noout", "-text")
        self.assertIn("X509v3 Name Constraints: critical", text)
        permitted, excluded = text.split("Permitted:")[1].split("Excluded:")
        self.assertEqual([w for w in permitted.split() if w.startswith("DNS:")],
                         ["DNS:" + d for d in certs.SITE["domains"]])
        self.assertIn("IP:0.0.0.0/0.0.0.0", excluded)
        self.assertIn("IP:0:0:0:0:0:0:0:0/0:0:0:0:0:0:0:0", excluded)

    def test_certificate_for_another_domain_is_rejected(self):
        folder = self.folder()
        certs.new_ca(folder)
        # The same steps with a permitted name work, so only the name is wrong.
        certs.sign(folder, [LOGIN])
        self.handshake(folder, LOGIN)
        certs.sign(folder, ["bank.com"])
        with self.assertRaises(ssl.SSLCertVerificationError) as caught:
            self.handshake(folder, "bank.com")
        self.assertIn("permitted subtree violation", caught.exception.verify_message)

    def test_each_run_has_its_own_ca(self):
        other = self.start().ready()
        self.assertNotEqual(other.ca.read_bytes(), self.site.ca.read_bytes())
        with self.assertRaises(ssl.SSLCertVerificationError):
            other.request("/simple", context=ssl.create_default_context(cafile=str(self.site.ca)))


class Cleanup(SiteTest):
    def test_nothing_is_left_after_a_signal(self):
        for signum in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
            with self.subTest(signum.name):
                # A shell starts background jobs with INT ignored.
                site = self.start(ignore_int=True).ready()
                self.assertNotEqual(site.left(), [])
                self.assertEqual(site.stop(signum), 128 + signum)
                self.assertEqual(site.left(), [])
                self.assertFalse(site.info_file.exists())

    def test_nothing_is_left_after_a_signal_while_making_the_ca(self):
        started = self.folder() / "started"
        path = self.fake_openssl(f": >'{started}'; exec /bin/sleep 30")
        site = self.start(path=path)
        wait_for("openssl", started.exists)
        self.assertNotEqual(site.left(), [])
        self.assertEqual(site.stop(signal.SIGTERM), 143)
        self.assertEqual(site.left(), [])

    def test_nothing_is_left_when_openssl_fails(self):
        site = self.start(path=self.fake_openssl("echo no luck; exit 3"))
        self.assertEqual(site.process.wait(20), 1)
        self.assertIn("no luck", site.output())
        self.assertEqual(site.left(), [])
        self.assertFalse(site.info_file.exists())

    def test_missing_openssl_is_named(self):
        site = self.start(path=self.folder())
        self.assertEqual(site.process.wait(20), 1)
        self.assertIn("needs the `openssl` command", site.output())
        self.assertEqual(site.left(), [])

    def test_busy_port_fails_before_a_ca_exists(self):
        called = self.folder() / "called"
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            s.listen()
            site = self.start(port=s.getsockname()[1], path=self.fake_openssl(f": >'{called}'; exit 1"))
            self.assertEqual(site.process.wait(20), 1)
        self.assertIn("can't listen on port", site.output())
        self.assertFalse(called.exists())
        self.assertEqual(site.left(), [])

    def test_no_ca_key_is_left_after_kill_9(self):
        site = self.start().ready()
        site.stop(signal.SIGKILL)
        self.assertEqual([pathlib.PurePath(f).name for f in site.left()[1:]], ["ca.crt", "site.crt", "site.key"])


class HttpMode(SiteTest):
    def test_pages_without_https(self):
        port = free_port()
        site = self.start(https=False, port=port)

        def get(path, data=None):
            c = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
            try:
                c.request("GET" if data is None else "POST", path, data, {"Host": f"localhost:{port}"})
                r = c.getresponse()
                return r.status, r.read().decode()
            finally:
                c.close()

        def up():
            try:
                return get("/")
            except ConnectionRefusedError:
                return None

        wait_for("the http site", up)
        for path in sorted(PAGES):
            self.assertEqual(get(path)[0], 200, path)
        self.assertIn(f'src="http://127.0.0.1:{port}/frame"', get("/iframe-cross")[1])
        get("/submit/simple", "username=u&password=p")
        entry = json.loads(get("/submissions")[1])[0]
        self.assertEqual((entry["case"], entry["values"]), ("simple", {"username": "u", "password": "p"}))
        self.assertEqual((entry["host"], entry["scheme"]), ("localhost", "http"))
        self.assertEqual(site.left(), [])
        self.assertIn(f"fixture site on http://localhost:{port}", site.output())

    def test_http_on_8765_is_the_default(self):
        with mock.patch.object(server, "serve_http") as http_site, mock.patch.object(server, "serve_https") as tls:
            server.main([])
        http_site.assert_called_once_with(8765)
        tls.assert_not_called()


if __name__ == "__main__":
    unittest.main()
