"""Tests for scripts/stop-leftovers.py, run as a program on processes that the
tests start themselves.

`lsof` is a stand-in, except in RealLsof: the Linux runner may not have one. It
lists the script, itself and the processes of the test, never anything else, so
the script can't end another process on whatever machine this runs.
"""

import contextlib
import json
import os
import pathlib
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent.parent / "stop-leftovers.py"

# Lists what the real one would: processes that still run, with their parent,
# working folder and program. FAKE holds [pid, parent, folder, program] of each.
STAND_IN = r'''
import json, os, pathlib, sys

fake = json.loads(pathlib.Path(os.environ["FAKE"]).read_text())
script = os.getppid()
rows = [[os.getpid(), script, os.getcwd(), "/usr/sbin/lsof"]]
if fake["lists_script"]:
    rows.append([script, fake["test"], os.getcwd(), sys.executable])
for pid, parent, folder, program in rows + fake["processes"]:
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        continue
    except PermissionError:
        pass  # someone else's, but it runs
    print(f"p{pid}\nR{parent}\nfcwd\nn{folder}\nftxt\nn{program}\nftxt\nn/usr/lib/dyld")
sys.exit(1)  # as the real one does when it has something to complain about
'''

SLEEP = "import time; print('ready', flush=True); time.sleep(60)"
DEAF = "import signal; signal.signal(signal.SIGTERM, signal.SIG_IGN); " + SLEEP


class LeftoversTest(unittest.TestCase):
    def setUp(self):
        self.folder = pathlib.Path(tempfile.mkdtemp(prefix="test-leftovers.")).resolve()
        self.addCleanup(shutil.rmtree, self.folder, ignore_errors=True)
        self.job, self.temp, self.other, self.home, self.bin = (
            self.folder / n for n in ("job", "temp", "other", "home", "bin"))
        for f in (self.job, self.temp, self.other, self.home, self.bin):
            f.mkdir()
        self.processes, self.lists_script = [], True
        # Nothing is inherited: these tests run in a CI job too.
        self.ci = {"CI": "true", "GITHUB_ACTIONS": "true", "GITHUB_RUN_ID": "1", "RUNNER_TEMP": str(self.temp)}
        self.env = {"PATH": str(self.bin), "HOME": str(self.home), "FAKE": str(self.folder / "fake.json"),
                    "WARDENFILL_LEFTOVERS_SECONDS": "1"}

    def stand_in(self):
        code = self.folder / "lsof.py"
        code.write_text(STAND_IN)
        lsof = self.bin / "lsof"
        lsof.write_text(f"#!/bin/sh\nexec {shlex.quote(sys.executable)} {shlex.quote(str(code))}\n")
        lsof.chmod(0o755)

    def start(self, folder, code=SLEEP, program="/usr/bin/something"):
        """Starts a process in a folder; a thread reaps it, so it is gone when it ends."""
        process = subprocess.Popen([sys.executable, "-c", code, "secret-argument"], cwd=folder,
                                   stdout=subprocess.PIPE, text=True)
        self.assertEqual(process.stdout.readline(), "ready\n")
        process.stdout.close()
        reaper = threading.Thread(target=process.wait)
        reaper.start()

        def end():
            if process.returncode is None:
                process.kill()
            reaper.join()
        self.addCleanup(end)
        self.processes.append([process.pid, os.getpid(), str(folder), program])
        return process

    def run_script(self, *folders, env=None):
        (self.folder / "fake.json").write_text(json.dumps(
            {"lists_script": self.lists_script, "test": os.getpid(), "processes": self.processes}))
        r = subprocess.run([sys.executable, str(SCRIPT), *map(str, folders)], cwd=self.job, text=True,
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60,
                           env={**self.env, **(self.ci if env is None else env)})
        return r.returncode, r.stdout

    def assertRuns(self, process):
        time.sleep(0.2)  # time for a signal to work
        self.assertIsNone(process.returncode)


class WithStandIn(LeftoversTest):
    def setUp(self):
        super().setUp()
        self.stand_in()

    def test_nothing_left(self):
        self.assertEqual(self.run_script(self.job, self.temp), (0, "No process of this job is left.\n"))

    def test_leftover_is_named_and_ended(self):
        inside = self.job / "a" / "b"
        inside.mkdir(parents=True)
        process = self.start(inside, program="/opt/tool")
        status, output = self.run_script(self.job, self.temp)
        self.assertEqual(status, 0, output)
        self.assertRegex(output, rf"::warning::.*PID {process.pid}, /opt/tool\n")
        self.assertNotIn("secret-argument", output)
        self.assertIn("No process of this job is left.", output)
        self.assertEqual(process.returncode, -signal.SIGTERM)

    def test_found_by_its_program(self):
        process = self.start(self.other, program=str(self.temp / "tool"))
        self.assertEqual(self.run_script(self.job, self.temp)[0], 0)
        self.assertEqual(process.returncode, -signal.SIGTERM)

    def test_one_that_ignores_term(self):
        process = self.start(self.job, DEAF)
        status, output = self.run_script(self.job)
        self.assertEqual(status, 0, output)
        self.assertEqual(process.returncode, -signal.SIGKILL)

    def test_one_that_is_just_ending_gets_time(self):
        process = self.start(self.job, "import time; print('ready', flush=True); time.sleep(0.5)")
        self.env["WARDENFILL_LEFTOVERS_SECONDS"] = "20"
        self.assertEqual(self.run_script(self.job), (0, "No process of this job is left.\n"))
        self.assertEqual(process.returncode, 0)

    def test_outside_the_folders_stays(self):
        # Also a folder whose name only starts the same.
        neighbour = self.folder / "job-2"
        neighbour.mkdir()
        others = [self.start(self.other), self.start(neighbour), self.start(self.folder)]
        self.assertEqual(self.run_script(self.job, self.temp), (0, "No process of this job is left.\n"))
        for process in others:
            self.assertRuns(process)

    def test_a_link_to_the_folder_works(self):
        link = self.folder / "link"
        link.symlink_to(self.job)
        process = self.start(self.job)
        self.assertEqual(self.run_script(link)[0], 0)
        self.assertEqual(process.returncode, -signal.SIGTERM)

    def test_what_started_the_script_stays(self):
        # This test process plays the runner: it works in the job's folder too.
        self.processes.append([os.getpid(), os.getppid(), str(self.job), sys.executable])
        self.processes.append([os.getppid(), 1, str(self.job), "/runner"])
        self.assertEqual(self.run_script(self.job), (0, "No process of this job is left.\n"))

    def test_lsof_that_does_not_list_the_script(self):
        self.lists_script = False
        process = self.start(self.job)
        status, output = self.run_script(self.job)
        self.assertEqual(status, 1)
        self.assertIn("::error::", output)
        self.assertIn("nobody knows what is left", output)
        self.assertRuns(process)

    def test_no_lsof(self):
        (self.bin / "lsof").unlink()
        process = self.start(self.job)
        status, output = self.run_script(self.job)
        self.assertEqual(status, 1)
        self.assertIn("lsof doesn't work here", output)
        self.assertRuns(process)

    def test_outside_a_ci_job(self):
        process = self.start(self.job)
        broken = [{k: v for k, v in self.ci.items() if k != missing} for missing in self.ci]
        broken += [{**self.ci, "CI": "1"}, {**self.ci, "RUNNER_TEMP": str(self.folder / "missing")}, {}]
        for env in broken:
            with self.subTest(env=sorted(env.items())):
                status, output = self.run_script(self.job, env=env)
                self.assertEqual(status, 1)
                self.assertIn("works in a CI job only", output)
        self.assertRuns(process)

    def test_https_switch_is_not_needed(self):
        # The jobs macos and app-bundle don't set it.
        self.assertNotIn("WARDENFILL_E2E_HTTPS", {**self.env, **self.ci})
        self.assertEqual(self.run_script(self.job)[0], 0)

    def test_folders_that_are_not_a_jobs(self):
        process = self.start(self.job)
        for folder in ("", "/", "/tmp", self.home, self.folder, self.folder / "missing"):
            with self.subTest(folder):
                # A good folder beside it doesn't help.
                status, output = self.run_script(self.job, folder)
                self.assertEqual(status, 1, output)
                self.assertIn("Nothing was ended", output)
        self.assertEqual(self.run_script()[0], 1)
        self.assertRuns(process)


@unittest.skipUnless(sys.platform == "darwin" and shutil.which("lsof"), "needs macOS and its lsof")
class RealLsof(LeftoversTest):
    def test_detached_process_is_ended_and_another_stays(self):
        self.env["PATH"] = os.path.dirname(shutil.which("lsof"))
        # Its parent is gone and it has a session of its own, like a daemon.
        pid = int(subprocess.run(
            [sys.executable, "-c", "import subprocess, sys; print(subprocess.Popen(['/bin/sleep', '60'], "
             "start_new_session=True, stdout=subprocess.DEVNULL).pid)"],
            cwd=self.job, stdout=subprocess.PIPE, text=True, check=True).stdout)

        def end():
            with contextlib.suppress(ProcessLookupError):
                os.kill(pid, signal.SIGKILL)
        self.addCleanup(end)
        other = self.start(self.other)
        status, output = self.run_script(self.job, self.temp)
        self.assertEqual(status, 0, output)
        self.assertIn(f"PID {pid}, /bin/sleep\n", output)
        self.assertIn("No process of this job is left.", output)
        with self.assertRaises(ProcessLookupError):
            os.kill(pid, 0)
        self.assertRuns(other)


if __name__ == "__main__":
    unittest.main()
