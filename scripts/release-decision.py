#!/usr/bin/env python3
"""Decides whether a run of the Release workflow releases VERSION.

Usage: release-decision.py EVENT REF BEFORE SHA

  EVENT   push or workflow_dispatch
  REF     the full ref, e.g. refs/heads/main
  BEFORE  the commit main was at before a push (empty for a manual run)
  SHA     the commit of this run

A manual run on main releases. A push releases only when it raises a VERSION
that was already there. Prints the reason, and writes release=true|false and
version=X.Y.Z to $GITHUB_OUTPUT. Anything unexpected is an error (exit 1), and
then nothing is written, so nothing is released.

Run it in the repository, with the history. Standard library only (Python 3.9)."""

import os
import re
import subprocess
import sys

MAIN = "refs/heads/main"


class DecisionError(Exception):
    pass


def git(*args):
    return subprocess.run(["git", *args], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)


def is_commit(sha):
    return re.fullmatch(r"[0-9a-f]{40,64}", sha) is not None and git("cat-file", "-e", sha + "^{commit}").returncode == 0


def version_at(sha):
    """The text of VERSION in a commit, or None when the file isn't there."""
    if not git("ls-tree", "--name-only", sha, "--", "VERSION").stdout.strip():
        return None
    shown = git("show", sha + ":VERSION")
    if shown.returncode != 0:
        raise DecisionError(f"can't read VERSION in {sha}")
    return shown.stdout.strip()


def parse(version, where):
    if not re.fullmatch(r"(0|[1-9]\d*)(\.(0|[1-9]\d*)){2}", version):
        raise DecisionError(f"VERSION in {where} is '{version}', not a plain X.Y.Z")
    return tuple(int(part) for part in version.split("."))


def decide(event, ref, before, sha):
    """Returns (release, version, reason) or raises DecisionError."""
    if ref != MAIN:
        raise DecisionError(f"releases are made only from main, not from {ref}")
    if not is_commit(sha):
        raise DecisionError(f"the commit of this run ('{sha}') is not in this checkout")
    version = version_at(sha)
    if version is None:
        raise DecisionError("there is no VERSION file")
    new = parse(version, "this commit")

    if event == "workflow_dispatch":
        return True, version, f"started by hand on main: release {version}"
    if event != "push":
        raise DecisionError(f"unexpected event '{event}'")

    if not is_commit(before):
        raise DecisionError(f"the commit before this push ('{before}') is unknown, so a change of VERSION can't be seen")
    previous = version_at(before)
    if previous is None:
        return False, version, (
            "VERSION is new in this push; start this workflow by hand on main to release it"
        )
    old = parse(previous, "the previous commit")
    if new < old:
        raise DecisionError(f"VERSION goes down from {previous} to {version}")
    if new == old:
        return False, version, f"VERSION is still {version}: nothing to release"
    return True, version, f"VERSION rises from {previous} to {version}: release {version}"


def main(argv):
    if len(argv) != 5:
        print("usage: release-decision.py EVENT REF BEFORE SHA", file=sys.stderr)
        return 2
    try:
        release, version, reason = decide(*argv[1:])
    except DecisionError as error:
        print(f"::error title=Nothing is released::{error}")
        return 1
    print(reason)
    output = os.environ.get("GITHUB_OUTPUT")
    if output:
        with open(output, "a") as f:
            f.write(f"release={'true' if release else 'false'}\nversion={version}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
