"""Applies the custom manager in renovate.json to the real files: Renovate must
find every version that carries a `# renovate:` comment."""

import json
import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent


def found():
    """(file, name of the variable, datasource, depName, version) of each match."""
    config = json.loads((ROOT / "renovate.json").read_text())
    (manager,) = config["customManagers"]
    # "/.../" marks a regular expression in managerFilePatterns.
    patterns = [re.compile(p[1:-1]) for p in manager["managerFilePatterns"]]
    # Python writes a named group as (?P<name>...).
    expressions = [re.compile(m.replace("(?<", "(?P<")) for m in manager["matchStrings"]]
    candidates = [ROOT / "Makefile", *(ROOT / ".github/workflows").iterdir(), *(ROOT / "scripts").iterdir()]
    results = []
    for path in candidates:
        name = path.relative_to(ROOT).as_posix()
        if not path.is_file() or not any(p.search(name) for p in patterns):
            continue
        for expression in expressions:
            for m in expression.finditer(path.read_text()):
                variable = re.match(r"[ \t]*([A-Za-z_-]+)", m.group(0).split("\n")[1]).group(1)
                results.append((name, variable, m["datasource"], m["depName"], m["currentValue"]))
    return sorted(results)


class RenovateManager(unittest.TestCase):
    def test_finds_the_eight_versions(self):
        expected = [
            (".github/workflows/checks.yml", "openspec-version", "npm", "@fission-ai/openspec"),
            (".github/workflows/ci.yml", "BWX_VERSION", "crate", "bwx-cli"),
            (".github/workflows/ci.yml", "RBW_VERSION", "crate", "rbw"),
            (".github/workflows/mac-browsers.yml", "BWX_VERSION", "crate", "bwx-cli"),
            (".github/workflows/mac-browsers.yml", "VW_VERSION", "docker", "vaultwarden/server"),
            ("Makefile", "OPENSPEC_VERSION", "npm", "@fission-ai/openspec"),
            ("scripts/rust-version.sh", "RUST_VERSION", "github-releases", "rust-lang/rust"),
            ("scripts/tier-a.sh", "VW_VERSION", "docker", "vaultwarden/server"),
        ]
        self.assertEqual([r[:4] for r in found()], expected)

    def test_one_version_per_package(self):
        versions = {}
        for _, _, _, package, version in found():
            versions.setdefault(package, set()).add(version)
        service = re.search(r"image: vaultwarden/server:(\S+)", (ROOT / ".github/workflows/ci.yml").read_text())
        versions["vaultwarden/server"].add(service.group(1))
        self.assertEqual({p: v for p, v in versions.items() if len(v) > 1}, {})

    def test_workflows_install_the_one_rust_version(self):
        toolchains = []
        readers = 0
        for path in (ROOT / ".github/workflows").glob("*.yml"):
            # One piece per step: the text from one "- " at step level to the next.
            for step in re.split(r"^ {6}- ", path.read_text(), flags=re.M)[1:]:
                if "dtolnay/rust-toolchain@" in step:
                    toolchains += re.findall(r"^ +toolchain: (.+)$", step, re.M) or [path.name + ": none"]
                if re.search(r'^ +run: scripts/rust-version\.sh >>"\$GITHUB_OUTPUT"$', step, re.M):
                    readers += 1
        self.assertEqual(toolchains, ["${{ steps.rust.outputs.version }}"] * 7)
        self.assertEqual(readers, 7)


if __name__ == "__main__":
    unittest.main()
