"""Tests for the HTTPS mode of scripts/e2e-mac.sh and for scripts/ci-mac-ca.sh.

Both run for real, on a copy of the scripts and the test site, but PATH holds
only stand-ins and a few plain tools. So `security` here never is the real one,
and no keychain is touched, on whatever machine this runs. HOME and TMPDIR are
folders of the test.

No spec scenario ids in the names: no browser and no fill is involved.
"""

import contextlib
import json
import os
import pathlib
import re
import shlex
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
SITE = json.loads((ROOT / "e2e/fixture-site/site.json").read_text())
HOSTS = [SITE["login"], SITE["frame"], SITE["lookalike"]]
CA_NAME = SITE["ca_name"]

# The real programs that the scripts and the site may use.
TOOLS = ["awk", "cat", "chmod", "cp", "curl", "dirname", "grep", "mkdir", "mktemp",
         "rm", "sed", "sh", "tail", "tee"]
STAND_INS = ["bwx", "cargo", "docker", "dscacheutil", "open", "openssl", "osascript", "security"]

# One program plays every stand-in; its first argument says which. It notes each
# call in calls.jsonl. FAKE is JSON that says what should go wrong.
STAND_IN = r'''
import hashlib, http.client, json, os, pathlib, socket, ssl, sys, time, urllib.parse

name, args = sys.argv[1], sys.argv[2:]
state = pathlib.Path(os.environ["FAKE_STATE"])
fake = json.loads(os.environ["FAKE"])
with open(state / "calls.jsonl", "a") as f:
    f.write(json.dumps([name, *args]) + "\n")


def wait_for_test(what):
    """Tells the test that this point is reached, and waits for its go."""
    (state / what).touch()
    while not (state / (what + ".go")).exists():
        time.sleep(0.02)


def security():
    keychain = state / "keychain.json"
    certs = json.loads(keychain.read_text())
    command, mode = args[0], fake.get(args[0])
    if command == "find-certificate":
        for c in certs:
            if args[args.index("-c") + 1] in c["name"]:
                print("SHA-256 hash: " + c["sha256"])
                print("SHA-1 hash: " + c["sha256"][:40])
                print('keychain: "/a/login.keychain-db"\n    "labl"<blob>="' + c["name"] + '"')
    elif command == "delete-certificate":
        if mode == "wait":
            wait_for_test("deleting")
        if mode == "fail":
            return 1
        keychain.write_text(json.dumps([c for c in certs if c["sha256"] != args[args.index("-Z") + 1]]))
    elif command == "add-trusted-cert":
        der = ssl.PEM_cert_to_DER_cert(pathlib.Path(args[-1]).read_text())
        # In the keychain even if trust is refused: the worst case to clean up.
        certs.append({"name": fake["ca_name"], "sha256": hashlib.sha256(der).hexdigest().upper()})
        keychain.write_text(json.dumps(certs))
        if mode == "hang":
            time.sleep(60)
        if mode == "fail":
            return 1
    elif command == "verify-cert":
        return 1 if mode == "fail" else 0
    else:
        return 2


def dscacheutil():
    host = args[args.index("name") + 1]
    for address in fake.get("hosts", {}).get(host, ["127.0.0.1", "::1"]):
        print(f"name: {host}\n{'ipv6' if ':' in address else 'ip'}_address: {address}\n")


def submit(page):
    """Sends the page's form with the picked login, as a browser would."""
    user, password = {"Local fixture site": ("local-user", "wfsecret-local"),
                      "HTTPS test site": ("https-user", "wfsecret-https")}[os.environ["WARDENFILL_TEST_PICK"]]
    body = urllib.parse.urlencode({"username": user, "password": password})
    c = http.client.HTTPConnection(page.hostname, page.port)
    c.sock = socket.create_connection(("127.0.0.1", page.port), 5)
    if page.scheme == "https":
        info = json.loads((pathlib.Path(os.environ["WARDENFILL_CONFIG_DIR"]).parent / "site-info.json").read_text())
        c.sock = ssl.create_default_context(cafile=info["ca"]).wrap_socket(c.sock, server_hostname=page.hostname)
    c.request("POST", "/submit/simple", body, {"Content-Type": "application/x-www-form-urlencoded"})
    assert c.getresponse().status == 200


def wardenfill():
    if args[0] != "fill":
        return 0
    page = urllib.parse.urlsplit((state / "page").read_text())
    if fake.get("fill") == "wait":
        wait_for_test("filling")
    # What the real one does on this page: message and whether a form arrives.
    if page.path == "/iframe-cross":
        frame = "127.0.0.1" if page.scheme == "http" else fake["frame"]
        message, sent = (f'Refused("The login field belongs to {frame}, embedded in {page.hostname}. Filling into '
                         """another site's frame is off, so nothing was filled.")"""), False
    elif page.hostname == fake["lookalike"]:
        message, sent = "Cancelled", False
    else:
        message, sent = 'Filled { id: "x" }', True
    message, sent = fake.get("says", message), fake.get("submits", sent)
    if sent:
        submit(page)
    print(message, flush=True)
    print("Waiting for any copied code to be cleared from the clipboard...", file=sys.stderr)


if name == "security":
    sys.exit(security())
elif name == "dscacheutil":
    dscacheutil()
elif name == "wardenfill":
    sys.exit(wardenfill())
elif name == "openssl":
    os.execv(fake["openssl"], ["openssl", *args])
elif name == "open":
    (state / "page").write_text(args[-1])
elif name == "osascript":
    print("com.example.browser")
elif name == "wf-seed":
    print('{"email": "someone@example.test"}')
elif name == "bwx":
    sys.exit(1 if args[0] == fake.get("bwx") else 0)
'''


def real(tool):
    path = shutil.which(tool)
    if path is None:
        raise AssertionError(f"these tests need `{tool}`, and it isn't on PATH")
    return path


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def program(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("#!/bin/sh\n" + text)
    path.chmod(0o755)


class MacTest(unittest.TestCase):
    def setUp(self):
        self.folder = pathlib.Path(tempfile.mkdtemp(prefix="test-mac-ca.")).resolve()
        self.addCleanup(shutil.rmtree, self.folder, ignore_errors=True)
        self.root, self.bin, self.state, self.tmp, self.home, self.runner_temp = (
            self.folder / n for n in ("repo", "bin", "state", "tmp", "home", "runner"))
        for f in (self.bin, self.state, self.tmp, self.home, self.runner_temp):
            f.mkdir()
        (self.state / "calls.jsonl").touch()
        self.keychain([])

        no_tests = shutil.ignore_patterns("tests", "__pycache__")
        shutil.copytree(ROOT / "scripts", self.root / "scripts", ignore=no_tests)
        shutil.copytree(ROOT / "e2e", self.root / "e2e", ignore=no_tests)
        # Free ports, so that nothing else on this machine is in the way.
        self.port = free_port()
        script = self.root / "scripts/e2e-mac.sh"
        self.assertEqual(script.read_text().count("\nPORT=8765\n"), 1)
        script.write_text(script.read_text().replace("\nPORT=8765\n", f"\nPORT={self.port}\n"))
        (self.root / "e2e/fixture-site/site.json").write_text(json.dumps({**SITE, "port": self.port}))

        for tool in TOOLS:
            (self.bin / tool).symlink_to(real(tool))
        python = shlex.quote(sys.executable)
        program(self.bin / "python3", f'exec {python} "$@"\n')
        # The pauses for a browser are not needed; the limits of with-timeout.sh are.
        program(self.bin / "sleep", f'case "$1" in [1-6]) set -- 0.05 ;; esac\nexec {real("sleep")} "$1"\n')
        stand_in = self.folder / "stand_in.py"
        stand_in.write_text(STAND_IN)
        for path in [*(self.bin / n for n in STAND_INS),
                     *(self.root / "target/release" / n for n in ("wardenfill", "wf-seed"))]:
            program(path, f'exec {python} {shlex.quote(str(stand_in))} {path.name} "$@"\n')

        self.fake = {"ca_name": CA_NAME, "frame": SITE["frame"], "lookalike": SITE["lookalike"],
                     "openssl": real("openssl")}
        # Nothing is inherited: these tests run in a CI job too.
        self.env = {"PATH": str(self.bin), "HOME": str(self.home), "TMPDIR": str(self.tmp),
                    "FAKE_STATE": str(self.state)}
        self.ci = {"CI": "true", "GITHUB_ACTIONS": "true", "GITHUB_RUN_ID": "1",
                   "RUNNER_TEMP": str(self.runner_temp)}
        self.https = {**self.ci, "WARDENFILL_E2E_HTTPS": "1", "WARDENFILL_E2E_VW_URL": "http://localhost:1"}
        self.assertEqual(shutil.which("security", path=self.env["PATH"]), str(self.bin / "security"))

    def keychain(self, names):
        (self.state / "keychain.json").write_text(
            json.dumps([{"name": n, "sha256": f"{i:064X}"} for i, n in enumerate(names, 1)]))

    def installed(self):
        return [c["name"] for c in json.loads((self.state / "keychain.json").read_text())]

    def start(self, script, *args, env):
        # A file, not a pipe: with-timeout.sh leaves a `sleep` that would keep a pipe open.
        self.log = self.folder / "log"

        def heed_int():
            # A shell can't trap a signal that was ignored when it started, and
            # these tests may run as a background job, which ignores INT.
            signal.signal(signal.SIGINT, signal.SIG_DFL)

        with open(self.log, "wb") as log:
            process = subprocess.Popen(
                [str(self.root / "scripts" / script), *args], cwd=self.folder, stdin=subprocess.DEVNULL,
                stdout=log, stderr=log, env={**self.env, **env, "FAKE": json.dumps(self.fake)},
                start_new_session=True, preexec_fn=heed_int)

        def end():
            with contextlib.suppress(ProcessLookupError, PermissionError):
                os.killpg(process.pid, signal.SIGKILL)
            process.wait()
        self.addCleanup(end)
        return process

    def run_script(self, script, *args, env):
        return self.start(script, *args, env=env).wait(60)

    def run_https(self, *cases, **env):
        return self.run_script("e2e-mac.sh", *(cases or ["simple"]), env={**self.https, **env})

    def reached(self, process, what):
        """Waits until a stand-in says that it is at this point."""
        deadline = time.monotonic() + 30
        while not (self.state / what).exists():
            self.assertIsNone(process.poll(), self.output())
            self.assertLess(time.monotonic(), deadline, self.output())
            time.sleep(0.02)

    def go(self, what):
        (self.state / (what + ".go")).touch()

    def output(self):
        return self.log.read_text()

    def calls(self, *names):
        calls = [json.loads(line) for line in (self.state / "calls.jsonl").read_text().splitlines()]
        return [c for c in calls if not names or c[0] in names]

    def security(self, command):
        return [c[2:] for c in self.calls("security") if c[1] == command]

    def assertStatus(self, expected, status):
        self.assertEqual(status, expected, self.output())

    def assertNothingMade(self):
        self.assertEqual(self.calls("security", "openssl"), [])
        self.assertEqual(os.listdir(self.tmp), [])

    def assertAllGone(self):
        """The CA was trusted, and neither it nor the run's folder is left."""
        self.assertEqual(len(self.security("add-trusted-cert")), 1, self.output())
        self.assertEqual(self.installed(), [])
        self.assertEqual(os.listdir(self.tmp), [])


class DefaultRun(MacTest):
    def test_no_ca_and_no_keychain_call(self):
        self.assertStatus(0, self.run_script("e2e-mac.sh", "simple", "iframe-cross", env={}))
        self.assertIn("PASS FILL-010", self.output())
        self.assertIn("PASS CTX-020", self.output())
        self.assertEqual((self.state / "page").read_text(), f"http://localhost:{self.port}/iframe-cross")
        self.assertNothingMade()

    def test_vaultwarden_container_is_removed(self):
        self.assertStatus(0, self.run_script("e2e-mac.sh", "simple", env={}))
        self.assertEqual([c[1] for c in self.calls("docker")], ["rm", "run", "rm"])

    def test_lookalike_case_is_refused(self):
        self.assertStatus(1, self.run_script("e2e-mac.sh", "simple", "lookalike", env={}))
        self.assertIn("lookalike needs HTTPS mode", self.output())
        self.assertEqual(self.calls(), [])


class OneConditionOnly(MacTest):
    COMMANDS = [["check"], ["hosts"], ["remove"], ["trust", "/nowhere"]]

    def test_switch_outside_a_ci_job(self):
        broken = [{k: v for k, v in self.https.items() if k != missing} for missing in self.ci]
        broken.append({**self.https, "RUNNER_TEMP": str(self.folder / "missing")})
        broken.append({"WARDENFILL_E2E_HTTPS": "1"})
        for env in broken:
            for command in [["e2e-mac.sh"], *(["ci-mac-ca.sh", *c] for c in self.COMMANDS)]:
                with self.subTest(command=command, env=sorted(env)):
                    self.assertStatus(1, self.run_script(*command, env=env))
                    self.assertIn("works in a CI job only", self.output())
                    self.assertEqual(self.calls(), [])
                    self.assertNothingMade()

    def test_ci_job_without_the_switch(self):
        for command in self.COMMANDS:
            for env in (self.ci, {**self.ci, "WARDENFILL_E2E_HTTPS": "0"}):
                with self.subTest(command=command, env=sorted(env)):
                    self.assertStatus(1, self.run_script("ci-mac-ca.sh", *command, env=env))
                    self.assertIn("HTTPS mode is off", self.output())
                    self.assertEqual(self.calls(), [])
        self.assertStatus(0, self.run_script("e2e-mac.sh", "simple", env=self.ci))
        self.assertNothingMade()


class Trust(MacTest):
    def test_only_for_this_user_and_tls(self):
        self.assertStatus(0, self.run_https())
        (args,) = self.security("add-trusted-cert")
        self.assertEqual(args[:-1], ["-r", "trustRoot", "-p", "ssl"])
        self.assertRegex(args[-1], "^" + re.escape(str(self.tmp)) + r"/wardenfill-e2e\..*/ca\.crt$")
        self.assertEqual([a[a.index("-n") + 1] for a in self.security("verify-cert")], HOSTS)

    def test_leftovers_are_removed_first(self):
        self.keychain([CA_NAME, "Another CA", CA_NAME])
        self.assertStatus(0, self.run_https())
        commands = [c[1] for c in self.calls("security")]
        self.assertEqual(commands[:4], ["find-certificate", *["delete-certificate"] * 2, "find-certificate"])
        self.assertEqual(self.security("delete-certificate")[:2],
                         [["-Z", f"{1:064X}", "-t"], ["-Z", f"{3:064X}", "-t"]])
        self.assertLess(commands.index("delete-certificate"), commands.index("add-trusted-cert"))
        self.assertEqual(self.installed(), ["Another CA"])


class Removal(MacTest):
    def test_after_a_green_run(self):
        self.assertStatus(0, self.run_https())
        self.assertIn("PASS FILL-010", self.output())
        self.assertAllGone()
        kept = [p.read_text() for p in (self.root / "e2e-artifacts").iterdir()]
        self.assertTrue(kept)
        self.assertNotRegex("".join(kept), "BEGIN .*(CERTIFICATE|KEY)")

    def test_after_a_failed_case(self):
        self.fake["submits"] = False
        self.assertStatus(1, self.run_https())
        self.assertIn("FAIL FILL-010", self.output())
        self.assertAllGone()

    def test_after_a_failed_login_to_the_vault(self):
        self.fake["bwx"] = "login"
        self.assertStatus(1, self.run_https())
        self.assertEqual(self.calls("open"), [])
        self.assertAllGone()

    def test_after_a_signal(self):
        self.fake["fill"] = "wait"
        for signum, status in ((signal.SIGTERM, 143), (signal.SIGINT, 130)):
            with self.subTest(signum):
                for f in ("filling", "filling.go"):
                    (self.state / f).unlink(missing_ok=True)
                (self.state / "calls.jsonl").write_text("")
                process = self.start("e2e-mac.sh", "simple", "password", env=self.https)
                self.reached(process, "filling")
                process.send_signal(signum)
                self.go("filling")
                self.assertStatus(status, process.wait(60))
                self.assertEqual(len(self.calls("open")), 1, "it went on with the next case")
                self.assertAllGone()

    def test_after_a_second_signal_during_the_cleanup(self):
        self.fake.update({"fill": "wait", "delete-certificate": "wait"})
        process = self.start("e2e-mac.sh", "simple", env=self.https)
        self.reached(process, "filling")
        process.send_signal(signal.SIGTERM)
        self.go("filling")
        self.reached(process, "deleting")
        process.send_signal(signal.SIGTERM)
        time.sleep(0.3)  # time for a wrong script to end here
        self.assertIsNone(process.poll(), self.output())
        self.go("deleting")
        self.assertStatus(143, process.wait(60))
        self.assertAllGone()

    def test_that_fails_makes_the_run_fail(self):
        self.fake["delete-certificate"] = "fail"
        self.assertStatus(1, self.run_https())
        self.assertIn("PASS FILL-010", self.output())
        self.assertIn("the test CA may still be trusted", self.output())
        self.assertEqual(os.listdir(self.tmp), [])

    def test_step_of_the_workflow(self):
        self.keychain([CA_NAME])
        self.assertStatus(0, self.run_script("ci-mac-ca.sh", "remove", env=self.https))
        self.assertEqual(self.installed(), [])
        self.assertStatus(0, self.run_script("ci-mac-ca.sh", "remove", env=self.https))


class ClearFailures(MacTest):
    def assertStopped(self, *messages, **env):
        self.assertStatus(1, self.run_https(**env))
        for message in messages:
            self.assertIn(message, self.output())
        self.assertEqual(self.calls("open"), [])

    def test_trust_refused(self):
        self.fake["add-trusted-cert"] = "fail"
        self.assertStopped("Trusting the test CA failed with status 1", "the test CA isn't trusted")
        self.assertAllGone()

    def test_trust_hangs(self):
        self.fake["add-trusted-cert"] = "hang"
        self.assertStopped("macOS probably asked for permission", WARDENFILL_E2E_TRUST_SECONDS="2.5")
        self.assertAllGone()

    def test_certificate_not_accepted(self):
        self.fake["verify-cert"] = "fail"
        self.assertStopped(f"macOS doesn't accept the test site's certificate for {SITE['login']}")
        self.assertAllGone()

    def test_host_does_not_resolve(self):
        for host in HOSTS:
            with self.subTest(host):
                self.fake["hosts"] = {host: []}
                self.assertStopped(f"{host} doesn't resolve")
                self.assertEqual(self.calls("openssl") + self.security("add-trusted-cert"), [])

    def test_host_is_not_loopback(self):
        self.fake["hosts"] = {SITE["frame"]: ["127.0.0.1", "192.0.2.7"]}
        self.assertStopped(f"{SITE['frame']} points to 192.0.2.7")
        self.assertEqual(self.calls("openssl") + self.security("add-trusted-cert"), [])

    def test_site_does_not_start(self):
        with socket.socket() as s:
            s.bind(("127.0.0.1", self.port))
            s.listen()
            self.assertStopped("The test site didn't start", f"can't listen on port {self.port}")
        self.assertEqual(self.security("add-trusted-cert"), [])
        self.assertEqual(os.listdir(self.tmp), [])


class LookalikeAndFrame(MacTest):
    OTHER_REFUSAL = 'Refused("The page address couldn\'t be read. Nothing was filled.")'

    def test_expected_output_passes(self):
        self.assertStatus(0, self.run_https("iframe-cross", "lookalike"))
        self.assertIn("PASS CTX-020", self.output())
        self.assertIn("PASS MATCH-010", self.output())
        self.assertEqual([c[-1] for c in self.calls("open")],
                         [f"https://{SITE['login']}:{self.port}/iframe-cross",
                          f"https://{SITE['lookalike']}:{self.port}/simple"])

    def test_submission_fails(self):
        self.fake["submits"] = True
        self.assertStatus(1, self.run_https("iframe-cross", "lookalike"))
        self.assertIn("FAIL CTX-020 (got: [{", self.output())
        self.assertIn("FAIL MATCH-010 (got: [{", self.output())

    def test_refusal_for_another_reason_fails(self):
        self.fake["says"] = self.OTHER_REFUSAL
        self.assertStatus(1, self.run_https("iframe-cross", "lookalike"))
        self.assertIn("FAIL CTX-020 (not refused because of the frame", self.output())
        self.assertIn("FAIL MATCH-010 (expected Cancelled", self.output())


class Static(unittest.TestCase):
    SCRIPTS = [ROOT / "scripts/ci-mac-ca.sh", ROOT / "scripts/e2e-mac.sh"]
    WORKFLOW = (ROOT / ".github/workflows/mac-browsers.yml").read_text()

    def test_shell_syntax(self):
        for script in self.SCRIPTS:
            r = subprocess.run(["sh", "-n", str(script)], capture_output=True, text=True)
            self.assertEqual((r.returncode, r.stderr), (0, ""), script)

    def test_nothing_forbidden(self):
        for text in [*(s.read_text() for s in self.SCRIPTS), self.WORKFLOW]:
            self.assertNotRegex(text, r"\bsudo\b|/etc/hosts|--insecure|\bcurl\b[^\n]* -\w*k")

    def test_workflow_always_removes_the_ca(self):
        steps = re.split(r"\n      - ", self.WORKFLOW.split("\n  app-bundle:")[0])
        names = [s.splitlines()[0] for s in steps]
        remove = names.index("name: Remove the test CA")
        self.assertEqual([line.strip() for line in steps[remove].splitlines()[1:]],
                         ["if: always()", "run: scripts/ci-mac-ca.sh remove"])
        self.assertLess(remove, names.index("name: Keep the logs"))

    def test_workflow_uploads_nothing_from_the_ca_folder(self):
        uploads = re.findall(r"upload-artifact@.*?path: \|\n(.*?)(?:\n\n|\Z)", self.WORKFLOW, re.S)
        self.assertEqual([u.split() for u in uploads],
                         [["e2e-artifacts/", "${{", "runner.temp", "}}/vw.log"]])
        self.assertEqual(self.WORKFLOW.count("upload-artifact@"), 1)


if __name__ == "__main__":
    unittest.main()
