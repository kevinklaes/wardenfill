"""Tests for scripts/reap-orphans.py, run as a program."""

import pathlib
import subprocess
import sys
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent.parent / "reap-orphans.py"

# Starts a daemon the way rbw does (its parent exits first), then waits for the
# daemon's process to be gone. A zombie still counts as there.
STOP_DAEMON = """
import os, subprocess, sys, time
pid = int(subprocess.run(
    ["sh", "-c", "sleep 0.5 >/dev/null 2>&1 & echo $!"],
    stdout=subprocess.PIPE, text=True, check=True).stdout)
deadline = time.monotonic() + 10
while time.monotonic() < deadline:
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        sys.exit(0)
    time.sleep(0.01)
sys.exit("the daemon is still there")
"""


@unittest.skipUnless(sys.platform == "linux", "uses a Linux system call")
class ReapOrphans(unittest.TestCase):
    def run_script(self, *command):
        return subprocess.run(
            [sys.executable, str(SCRIPT), *command],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=30,
        )

    def test_a_stopped_daemon_goes_away(self):
        r = self.run_script(sys.executable, "-c", STOP_DAEMON)
        self.assertEqual(r.returncode, 0, r.stdout)

    def test_exit_status_is_the_commands(self):
        self.assertEqual(self.run_script("sh", "-c", "exit 7").returncode, 7)
        self.assertEqual(self.run_script("sh", "-c", "kill -TERM $$").returncode, 143)


if __name__ == "__main__":
    unittest.main()
