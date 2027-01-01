.PHONY: test lint tier-a e2e-mac orion-check scenarios spec build

# The same version as openspec-version in .github/workflows/checks.yml.
# renovate: datasource=npm depName=@fission-ai/openspec
OPENSPEC_VERSION := 2.4.2
OPENSPEC := OPENSPEC_TELEMETRY=0 DO_NOT_TRACK=1 npx --yes @fission-ai/openspec@$(OPENSPEC_VERSION)

# Unit and engine acceptance tests (no server needed; Tier A tests skip).
test:
	cargo test --workspace

lint:
	cargo fmt --all -- --check
	cargo clippy --workspace --all-targets -- -D warnings
	python3 scripts/check-scenarios.py
	python3 scripts/check-version.py
	python3 -m unittest discover -s scripts/tests

# Tier A: real Vaultwarden in Docker + real bwx/rbw.
tier-a:
	scripts/tier-a.sh

# Tier B: real Orion on a Mac (see docs/mac-testing.md).
e2e-mac:
	scripts/e2e-mac.sh

# Answers the Orion Accessibility questions on a Mac, no build needed.
orion-check:
	scripts/orion-check.sh

scenarios:
	python3 scripts/check-scenarios.py

# The OpenSpec check that CI runs (needs Node.js 22.20 or later).
spec:
	$(OPENSPEC) validate --all --strict --no-interactive
	$(OPENSPEC) validate --archived --no-interactive

build:
	cargo build --release -p wardenfill
