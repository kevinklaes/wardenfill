"""Tests for scripts/release-decision.py and scripts/check-version.py, each
run as a program, in temporary folders and git repositories."""

import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
MAIN = "refs/heads/main"


class TempDirTest(unittest.TestCase):
    def setUp(self):
        self.dir = pathlib.Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.dir)

    def script(self, name, *args, env=None):
        return subprocess.run(
            [sys.executable, str(ROOT / "scripts" / name), *args],
            cwd=self.dir, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
        )


class ReleaseDecision(TempDirTest):
    def setUp(self):
        super().setUp()
        self.git("init", "-q")

    def git(self, *args):
        # The developer's own git settings (signing, hooks) stay out of it.
        env = dict(os.environ, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
        return subprocess.run(
            ["git", "-c", "user.name=Test", "-c", "user.email=test@example.com", *args],
            cwd=self.dir, env=env, check=True, stdout=subprocess.PIPE, text=True,
        ).stdout.strip()

    def commit(self, version):
        """Commits with this VERSION (None: without the file); returns the SHA."""
        path = self.dir / "VERSION"
        if version is not None:
            path.write_text(version + "\n")
        elif path.exists():
            path.unlink()
        self.git("add", "-A")
        self.git("commit", "-q", "--allow-empty", "-m", "test")
        return self.git("rev-parse", "HEAD")

    def decide(self, event, ref, before, sha):
        output = self.dir.parent / (self.dir.name + ".output")
        output.write_text("")
        self.addCleanup(lambda: output.exists() and output.unlink())
        result = self.script(
            "release-decision.py", event, ref, before, sha,
            env=dict(os.environ, GITHUB_OUTPUT=str(output)),
        )
        return result.returncode, result.stdout, output.read_text()

    def assert_error(self, result, text):
        code, log, output = result
        self.assertEqual(code, 1, log)
        self.assertIn(text, log)
        self.assertEqual(output, "", "an error must not write an output")

    def push(self, old, new):
        before = self.commit(old)
        return self.decide("push", MAIN, before, self.commit(new))

    def test_manual_run_on_main_releases(self):
        sha = self.commit("0.1.0")
        code, log, output = self.decide("workflow_dispatch", MAIN, "", sha)
        self.assertEqual(code, 0, log)
        self.assertEqual(output, "release=true\nversion=0.1.0\n")

    def test_manual_run_on_another_ref_is_an_error(self):
        sha = self.commit("0.1.0")
        for ref in ("refs/heads/build/x", "refs/tags/v0.1.0", "main"):
            with self.subTest(ref=ref):
                self.assert_error(self.decide("workflow_dispatch", ref, "", sha), "only from main")

    def test_push_that_introduces_version_does_not_release(self):
        code, log, output = self.push(None, "0.1.0")
        self.assertEqual(code, 0, log)
        self.assertIn("VERSION is new in this push; start this workflow by hand on main to release it", log)
        self.assertEqual(output, "release=false\nversion=0.1.0\n")

    def test_push_with_version_unchanged_does_not_release(self):
        code, log, output = self.push("0.1.0", "0.1.0")
        self.assertEqual(code, 0, log)
        self.assertEqual(output, "release=false\nversion=0.1.0\n")

    def test_push_that_raises_version_releases(self):
        # 0.10.0 after 0.9.0: the parts are numbers, not text.
        for old, new in (("0.1.0", "0.2.0"), ("0.9.0", "0.10.0"), ("0.9.9", "1.0.0")):
            with self.subTest(old=old, new=new):
                code, log, output = self.push(old, new)
                self.assertEqual(code, 0, log)
                self.assertEqual(output, f"release=true\nversion={new}\n")

    def test_push_of_several_commits_compares_with_the_commit_before_the_push(self):
        before = self.commit("0.1.0")
        self.commit("0.2.0")
        code, log, output = self.decide("push", MAIN, before, self.commit("0.2.0"))
        self.assertEqual(code, 0, log)
        self.assertEqual(output, "release=true\nversion=0.2.0\n")

    def test_push_that_lowers_version_is_an_error(self):
        self.assert_error(self.push("0.2.0", "0.1.9"), "goes down from 0.2.0 to 0.1.9")

    def test_version_that_is_not_x_y_z_is_an_error(self):
        for bad in ("v0.2.0", "0.2", "0.2.0-rc1", "0.02.0", ""):
            with self.subTest(version=bad):
                self.assert_error(self.push("0.1.0", bad), "not a plain X.Y.Z")
        self.assert_error(self.push("one", "0.2.0"), "VERSION in the previous commit")

    def test_unknown_previous_commit_is_an_error(self):
        sha = self.commit("0.2.0")
        for before in ("0" * 40, "1" * 40, "", "HEAD"):
            with self.subTest(before=before):
                self.assert_error(self.decide("push", MAIN, before, sha), "is unknown")

    def test_missing_version_and_other_events_are_errors(self):
        self.assert_error(self.push("0.1.0", None), "no VERSION file")
        self.assert_error(self.decide("schedule", MAIN, "", self.commit("0.1.0")), "unexpected event")


class CheckVersion(TempDirTest):
    """Runs on a copy of this repository's own version files."""

    def setUp(self):
        super().setUp()
        for path in [ROOT / "VERSION", ROOT / "Cargo.toml", ROOT / "Cargo.lock", *ROOT.glob("crates/*/Cargo.toml")]:
            target = self.dir / path.relative_to(ROOT)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(path, target)
        self.version = (ROOT / "VERSION").read_text().strip()

    def change(self, name, old, new):
        path = self.dir / name
        text = path.read_text()
        self.assertIn(old, text)
        path.write_text(text.replace(old, new, 1))

    def check(self):
        result = self.script("check-version.py", str(self.dir))
        return result.returncode, result.stdout

    def assert_fails(self, *texts):
        code, log = self.check()
        self.assertEqual(code, 1, log)
        for text in texts:
            self.assertIn(text, log)

    def test_all_agree(self):
        code, log = self.check()
        self.assertEqual(code, 0, log)
        self.assertEqual(len(re.findall(r"^Cargo\.lock wardenfill", log, re.M)), 5, log)

    def test_version_file_changed_alone(self):
        (self.dir / "VERSION").write_text("9.9.9\n")
        self.assert_fails(f"Cargo.toml [workspace.package] is {self.version}, but VERSION is 9.9.9")

    def test_cargo_toml_changed_alone(self):
        self.change("Cargo.toml", f'version = "{self.version}"', 'version = "9.9.9"')
        self.assert_fails(f"Cargo.toml [workspace.package] is 9.9.9, but VERSION is {self.version}")

    def test_each_cargo_lock_entry_changed_alone(self):
        original = (self.dir / "Cargo.lock").read_text()
        for name in ("wardenfill", "wardenfill-core", "wardenfill-e2e", "wardenfill-macos", "wardenfill-vault"):
            with self.subTest(crate=name):
                (self.dir / "Cargo.lock").write_text(original)
                self.change(
                    "Cargo.lock",
                    f'name = "{name}"\nversion = "{self.version}"',
                    f'name = "{name}"\nversion = "9.9.9"',
                )
                self.assert_fails(f"Cargo.lock {name} is 9.9.9, but VERSION is {self.version}")

    def test_crate_with_its_own_version(self):
        self.change("crates/core/Cargo.toml", "version.workspace = true", f'version = "{self.version}"')
        self.assert_fails("crates/core/Cargo.toml doesn't use version.workspace = true")

    def test_crate_missing_from_the_lock_file(self):
        self.change("Cargo.lock", 'name = "wardenfill-vault"\nversion', 'name = "other"\nversion')
        self.assert_fails("wardenfill-vault (crates/vault/Cargo.toml) is missing from Cargo.lock")


if __name__ == "__main__":
    unittest.main()
