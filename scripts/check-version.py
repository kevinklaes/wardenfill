#!/usr/bin/env python3
"""VERSION, [workspace.package] version in Cargo.toml and every wardenfill
crate's entry in Cargo.lock must hold the same version. Every crate must take
its version from the workspace.

Usage: check-version.py [ROOT]   (default: this repository)

Standard library only, and no tomllib: macOS ships Python 3.9."""

import pathlib
import re
import sys


def section(text, name):
    """The lines of the first [name] table of a TOML file."""
    lines = []
    inside = False
    for line in text.splitlines():
        if re.match(r"\s*\[", line):
            if inside:
                break
            inside = re.match(r"\s*\[" + re.escape(name) + r"\]\s*(#.*)?$", line) is not None
        elif inside:
            lines.append(line)
    return "\n".join(lines)


def value(table, key):
    """The value of `key = "..."` in a table, or None."""
    m = re.search(r'^\s*' + re.escape(key) + r'\s*=\s*"([^"]*)"', table, re.M)
    return m.group(1) if m else None


def locked_versions(text):
    """Versions of the workspace's own packages (no `source`), by name."""
    found = {}
    for block in text.split("[[package]]")[1:]:
        if value(block, "source") is None:
            found[value(block, "name")] = value(block, "version")
    return found


def check(root):
    """Returns the places as (place, version) and the problems."""
    errors = []
    version = (root / "VERSION").read_text().strip()
    places = [("VERSION", version)]
    if not re.fullmatch(r"(0|[1-9]\d*)(\.(0|[1-9]\d*)){2}", version):
        errors.append(f"VERSION is '{version}', not a plain X.Y.Z")

    workspace = section((root / "Cargo.toml").read_text(), "workspace.package")
    places.append(("Cargo.toml [workspace.package]", value(workspace, "version")))

    locked = locked_versions((root / "Cargo.lock").read_text())
    manifests = sorted(root.glob("crates/*/Cargo.toml"))
    if not manifests:
        errors.append("no crates found under crates/")
    for manifest in manifests:
        where = manifest.relative_to(root)
        package = section(manifest.read_text(), "package")
        if not re.search(r"^\s*version\.workspace\s*=\s*true\b", package, re.M):
            errors.append(f"{where} doesn't use version.workspace = true")
        name = value(package, "name")
        if name in locked:
            places.append((f"Cargo.lock {name}", locked[name]))
        else:
            errors.append(f"{name} ({where}) is missing from Cargo.lock")

    for place, found in places[1:]:
        if found != version:
            errors.append(f"{place} is {found}, but VERSION is {version}")
    return places, errors


def main(argv):
    root = pathlib.Path(argv[1]) if len(argv) > 1 else pathlib.Path(__file__).resolve().parent.parent
    places, errors = check(root)
    for place, found in places:
        print(f"{place}: {found}")
    for error in errors:
        print(f"error: {error}")
    if not errors:
        print("All versions agree.")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
