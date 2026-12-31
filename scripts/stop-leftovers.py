#!/usr/bin/env python3
"""stop-leftovers.py FOLDER...: ends the processes that a CI job left running.

A Mac runner removes a job's folder, but not the processes that the job started.
Each job has a folder of its own, so a process belongs to this job if it works in
one of the FOLDERs or if its program lies there. That also finds processes that
were detached from the job.

It doesn't find a process that moved to another folder and whose program is
outside the FOLDERs too. The browsers and the vault client's agent are like that;
mac-browsers.yml has steps of their own for them.

It works in a CI job only and only on this user's processes. It never ends itself
or a process that it was started by. Exits with 0 when nothing is left, also if
it had to stop something, and with 1 if something is still there or if it can't
tell.

WARDENFILL_LEFTOVERS_SECONDS: how long to wait for processes that are just
ending, then after TERM and again after KILL (5).

Python 3.9 and the standard library only: that is what macOS brings.
"""

import os
import pwd
import signal
import subprocess
import sys
import time


def fail(message):
    print(f"::error::stop-leftovers.py: {message}")
    sys.exit(1)


def check_ci():
    env = os.environ
    if not (env.get("CI") == "true" and env.get("GITHUB_ACTIONS") == "true" and env.get("GITHUB_RUN_ID")
            and os.path.isdir(env.get("RUNNER_TEMP", ""))):
        fail("this works in a CI job only, and this isn't one. Nothing was ended.")


def inside(path, folder):
    return path == folder or path.startswith(folder.rstrip("/") + "/")


def checked(folder):
    """The real path of a folder, if it can be a job's own."""
    if not folder:
        fail("a folder is empty. Nothing was ended.")
    path = os.path.realpath(folder)
    if not os.path.isdir(path):
        fail(f"{folder} is not a folder. Nothing was ended.")
    # Whoever holds one of these holds much more than one job.
    shared = ["/tmp", os.path.expanduser("~"), pwd.getpwuid(os.getuid()).pw_dir]
    if path == "/" or any(inside(os.path.realpath(s), path) for s in shared):
        fail(f"{folder} is not a folder of one job. Nothing was ended.")
    return path


def processes():
    """{pid: (parent, working folder, program)} of this user, without lsof itself."""
    command = ["lsof", "-w", "-n", "-P", "-a", "-u", str(os.getuid()), "-d", "cwd,txt", "-FpRn"]
    try:
        # Its status is 1 for harmless reasons too, so it isn't looked at.
        output = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                timeout=60).stdout.decode(errors="replace")
    except (OSError, subprocess.TimeoutExpired) as e:
        fail(f"lsof doesn't work here, so nobody knows what is left: {e}")
    found, pid, kind = {}, None, None
    for line in output.splitlines():
        field, value = line[:1], line[1:]
        if field == "p":
            pid, kind = int(value), None
            found[pid] = [None, None, None]
        elif pid is None:
            continue
        elif field == "R":
            found[pid][0] = int(value)
        elif field == "f":
            kind = value
        elif field == "n" and kind == "cwd":
            found[pid][1] = value
        elif field == "n" and kind == "txt" and found[pid][2] is None:
            # The first one is the program; libraries and data files follow.
            found[pid][2] = value
    # If this process isn't there as it is, others are missing too.
    me = found.get(os.getpid())
    if me is None or me[0] != os.getppid() or me[1] != os.path.realpath(os.getcwd()):
        fail("lsof doesn't list this script correctly, so nobody knows what is left.")
    return {pid: tuple(p) for pid, p in found.items() if p[0] != os.getpid()}


def leftovers(folders):
    """{pid: program} of the job's processes that still run."""
    found = processes()
    ours, pid = set(), os.getpid()
    while pid is not None and pid not in ours:
        ours.add(pid)
        pid = found.get(pid, (None,))[0]
    # The parent is ours even if lsof can't list it.
    ours.add(os.getppid())
    return {pid: program or "unknown program" for pid, (_, cwd, program) in found.items()
            if pid not in ours and any(inside(path, f) for path in (cwd, program) if path for f in folders)}


def wait_until_gone(folders, seconds):
    deadline = time.monotonic() + seconds
    while True:
        left = leftovers(folders)
        if not left or time.monotonic() >= deadline:
            return left
        time.sleep(0.2)


def send(signum, pids):
    for pid in pids:
        try:
            os.kill(pid, signum)
        except ProcessLookupError:
            pass
        except PermissionError as e:
            print(f"PID {pid}: {e}", flush=True)


def main(arguments):
    check_ci()
    if not arguments:
        fail("usage: stop-leftovers.py FOLDER...")
    folders = [checked(a) for a in arguments]
    seconds = float(os.environ.get("WARDENFILL_LEFTOVERS_SECONDS", "5"))

    left = wait_until_gone(folders, seconds)
    # Without arguments: they could hold something secret.
    for pid, program in sorted(left.items()):
        print(f"::warning::Still running at the end of the job, so it is stopped now: PID {pid}, {program}", flush=True)
    for signum in (signal.SIGTERM, signal.SIGKILL):
        if left:
            send(signum, left)
            left = wait_until_gone(folders, seconds)
    if left:
        fail("still running: " + ", ".join(f"PID {pid}, {program}" for pid, program in sorted(left.items())))
    print("No process of this job is left.")


if __name__ == "__main__":
    main(sys.argv[1:])
