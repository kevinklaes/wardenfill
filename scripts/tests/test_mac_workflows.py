"""Checks of the Mac workflows that can be read from the files: which runner and
trigger they use, what the small job must not do on a shared Mac, the clean-up
steps, and the version of upload-artifact.

They are read as text, because a YAML package isn't there on every machine.
Comments are removed first, so a check never matches one.
"""

import json
import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github/workflows"
# v3.2.2. From v4 on, the action refuses every server but GitHub.
UPLOAD = "c6a366c94c3e0affe28c06c8df20a878f24da3cf"
MAC, DESKTOP = "WARDENFILL_MAC_RUNNER", "WARDENFILL_MAC_DESKTOP_RUNNER"


def workflow(name):
    """The file without its comments."""
    return re.sub(r"(?m)(^|[ \t])#.*$", "", (WORKFLOWS / name).read_text())


def job(text, name):
    """One job: from its line to the next one at the same depth."""
    return re.search(rf"(?ms)^  {re.escape(name)}:\n(.*?)(?=^  \S|\Z)", text).group(1)


def job_names(text):
    return re.findall(r"(?m)^  ([\w-]+):$", text.split("\njobs:\n")[1])


def steps(job_text):
    return re.split(r"(?m)^      - ", job_text.split("    steps:\n")[1])[1:]


def triggers(text):
    block = re.search(r"(?m)^on:(.*\n(?:[ \t]+.*\n|\n)*)", text).group(1)
    return re.findall(r"(?m)^  (\w+):", block) or block.split()


class SmallJob(unittest.TestCase):
    CI = workflow("ci.yml")
    JOB = job(CI, "macos")

    def test_runs_on_its_own_variable_for_pull_requests_and_main(self):
        self.assertEqual(triggers(self.CI), ["push", "pull_request"])
        self.assertIn(f"    if: ${{{{ vars.{MAC} != '' }}}}\n", self.JOB)
        self.assertIn(f"    runs-on: ${{{{ fromJSON(vars.{MAC} ||", self.JOB)
        self.assertNotIn(DESKTOP, self.CI)

    def test_is_short(self):
        self.assertLessEqual(int(re.search(r"(?m)^    timeout-minutes: (\d+)$", self.JOB).group(1)), 30)

    def test_leaves_the_runner_as_it_is(self):
        for word in ("rust-toolchain", "rust-cache", "actions/cache", "docker", "brew", "sudo", "rustup",
                     "CARGO_BUILD_JOBS"):
            with self.subTest(word):
                self.assertNotIn(word.lower(), self.JOB.lower())

    def test_cargo_keeps_to_the_lock_file(self):
        commands = re.findall(r"cargo (?:clippy|test|build) .*", self.JOB)
        builds = [c for c in commands if "--version" not in c]
        self.assertEqual([c.split()[1] for c in builds], ["clippy", "test", "build"])
        for command in builds:
            self.assertIn(" --locked", command)

    def test_builds_in_the_folder_that_stays(self):
        # The runner sets it: only a script sees it, not an expression.
        self.assertIn('if [ -z "${CI_TARGET_CACHE:-}" ]', self.JOB)
        self.assertIn('echo "CARGO_TARGET_DIR=$CI_TARGET_CACHE"', self.JOB)
        self.assertNotIn("env.CI_TARGET_CACHE", self.CI)
        self.assertNotIn("target/release", self.JOB)

    def test_says_that_the_pasteboard_check_did_not_run(self):
        self.assertNotIn("--test pasteboard", self.CI)
        self.assertRegex(self.JOB, r'echo "The pasteboard check was not run: .*no login session')

    def test_stops_what_is_left_at_the_very_end(self):
        last = steps(self.JOB)[-1]
        self.assertIn("if: always()\n", last)
        self.assertIn('run: python3 scripts/stop-leftovers.py "$PWD" "$RUNNER_TEMP"', last)
        # The script looks there, so temporary files have to be there too.
        self.assertIn('echo "TMPDIR=$RUNNER_TEMP"', self.JOB)

    def test_lint_says_when_it_was_skipped(self):
        lint = job(self.CI, "lint")
        self.assertIn(f"if: ${{{{ vars.{MAC} == '' }}}}", lint)
        self.assertIn("Mac code not checked: $message", lint)
        self.assertNotIn("mac-browsers", lint)


class DesktopChecks(unittest.TestCase):
    BROWSERS = workflow("mac-browsers.yml")
    PREFLIGHT = workflow("runner-preflight.yml")

    def test_start_by_hand_only(self):
        self.assertEqual(triggers(self.BROWSERS), ["workflow_dispatch"])
        self.assertEqual(triggers(self.PREFLIGHT), ["workflow_dispatch"])

    def test_never_on_the_small_runner(self):
        for name in ("mac-browsers.yml", "runner-preflight.yml"):
            with self.subTest(name):
                self.assertNotIn(MAC, (WORKFLOWS / name).read_text())
        for text, names in ((self.BROWSERS, ["browsers", "app-bundle"]), (self.PREFLIGHT, ["preflight"])):
            self.assertEqual(job_names(text), ["configured", *names])
            for name in names:
                with self.subTest(name):
                    self.assertIn(f"    runs-on: ${{{{ fromJSON(vars.{DESKTOP} ||", job(text, name))
                    self.assertRegex(job(text, name), r"(?m)^    needs: .*\bconfigured\b")

    def test_a_missing_runner_is_an_error(self):
        for text in (self.BROWSERS, self.PREFLIGHT):
            configured = job(text, "configured")
            self.assertIn(f"${{{{ vars.{DESKTOP} }}}}", configured)
            self.assertRegex(configured, rf"::error::{DESKTOP} is not set.*\n +exit 1\n")

    def test_take_turns(self):
        self.assertIn("concurrency:\n  group: mac-browsers\n  cancel-in-progress: false\n", self.BROWSERS)
        self.assertIn("max-parallel: 1\n", self.BROWSERS)
        self.assertIn("    needs: [configured, browsers]\n", job(self.BROWSERS, "app-bundle"))

    def test_have_the_pasteboard_check(self):
        self.assertIn("run: cargo test -p wardenfill-macos --test pasteboard -- --include-ignored",
                      job(self.BROWSERS, "app-bundle"))

    def test_clean_up_always(self):
        leftovers = 'scripts/stop-leftovers.py "$PWD" "$RUNNER_TEMP"'
        expected = {
            "browsers": ['pkill -xi -U "$(id -u)" "$BROWSER"', "bwx stop-agent",
                         'kill "$(cat "$RUNNER_TEMP/vw.pid")"', "scripts/ci-mac-ca.sh remove", leftovers],
            "app-bundle": ['"$BIN" login-item off || failed=1', leftovers],
        }
        for name, commands in expected.items():
            always = [s for s in steps(job(self.BROWSERS, name)) if "        if: always()\n" in s]
            for command in commands:
                with self.subTest(job=name, command=command):
                    self.assertEqual(len([s for s in always if command in s]), 1)

    def test_only_a_browser_that_the_job_opened_is_closed(self):
        texts = steps(job(self.BROWSERS, "browsers"))
        note = next(i for i, s in enumerate(texts) if '>"$RUNNER_TEMP/browser-was-open"' in s)
        opened = next(i for i, s in enumerate(texts) if "open -a " in s)
        self.assertLess(note, opened)
        close = next(s for s in texts if "pkill" in s)
        self.assertLess(close.index("!= no ]"), close.index("pkill"))


class Upload(unittest.TestCase):
    def test_every_use_is_the_version_that_works_here(self):
        uses = [(p.name, version) for p in sorted(WORKFLOWS.iterdir())
                for version in re.findall(r"actions/upload-artifact@([^\s']+)", p.read_text())]
        self.assertEqual({version for _, version in uses}, {UPLOAD})
        self.assertEqual({name for name, _ in uses}, {"actions.lock", "ci.yml", "mac-browsers.yml"})

    def test_renovate_does_not_leave_it(self):
        rules = json.loads((ROOT / "renovate.json").read_text())["packageRules"]
        limits = [r["allowedVersions"] for r in rules
                  if "actions/upload-artifact" in r["matchPackageNames"] and "allowedVersions" in r]
        self.assertEqual(limits, ["<4"])


if __name__ == "__main__":
    unittest.main()
