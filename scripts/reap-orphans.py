#!/usr/bin/env python3
"""reap-orphans.py COMMAND...: runs COMMAND and reaps the background processes
it leaves behind. Exits with COMMAND's status. Linux only.

In a CI job container, process 1 is `tail -f /dev/null`, which reaps nothing,
so a daemon that exits stays a zombie. `rbw stop-agent` and `rbw config set`
wait, without a limit, until their agent's process is gone, and a zombie never
is. This makes orphans children of this script instead of process 1.
"""

import ctypes
import os
import signal
import sys

PR_SET_CHILD_SUBREAPER = 36


def main(command):
    if not command:
        sys.exit("usage: reap-orphans.py COMMAND...")
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.prctl(PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) != 0:
        sys.exit(f"reap-orphans.py: prctl: {os.strerror(ctypes.get_errno())}")
    # Python ignores SIGPIPE; the command shouldn't inherit that.
    child = os.posix_spawnp(command[0], command, os.environ, setsigdef=[signal.SIGPIPE])
    while True:
        pid, status = os.wait()
        if pid == child:
            code = os.waitstatus_to_exitcode(status)
            return code if code >= 0 else 128 - code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
