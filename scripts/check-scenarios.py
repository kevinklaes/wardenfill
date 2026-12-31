#!/usr/bin/env python3
"""Every spec scenario ID needs a test whose name starts with it (e.g.
VAULT-010 -> fn vault_010_...), or a line in e2e/pending-scenarios.txt that
says why it isn't covered yet. A pending entry that has a test fails too, so
the list stays honest."""

import pathlib
import re
import sys

root = pathlib.Path(__file__).resolve().parent.parent
specs = sorted(root.glob("openspec/changes/*/specs/*/spec.md")) + sorted(root.glob("openspec/specs/*/spec.md"))
ids = []
for s in specs:
    ids += re.findall(r"^#### Scenario: ([A-Z]+-\d+)", s.read_text(), re.M)

sources = "\n".join(p.read_text() for p in root.glob("crates/**/*.rs"))
tested = {i for i in ids if re.search(r"fn " + i.lower().replace("-", "_") + r"_", sources)}
# Tier B cases in the Mac runner name their scenario IDs too.
mac = (root / "scripts/e2e-mac.sh").read_text()
tier_b = {i for i in ids if re.search(r'check "[^"]*\b' + i + r'\b', mac)}

pending = {}
for line in (root / "e2e/pending-scenarios.txt").read_text().splitlines():
    line = line.strip()
    if line and not line.startswith("#"):
        sid, _, why = line.partition(" ")
        pending[sid] = why.strip()

errors = []
for i in ids:
    if i in tested and i in pending:
        errors.append(f"{i} has a test but is still listed as pending")
    elif i not in tested and i not in pending and i not in tier_b:
        errors.append(f"{i} has no test and isn't listed as pending")
for p in pending:
    if p not in ids:
        errors.append(f"{p} is listed as pending but isn't in any spec")

print(f"{len(ids)} scenarios: {len(tested)} with automated tests, {len(tier_b)} in the Mac runner, {len(pending)} pending")
for e in errors:
    print("ERROR:", e)
sys.exit(1 if errors else 0)
