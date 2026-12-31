# Project context: wardenfill

## Purpose
A macOS menu bar helper that fills logins from a self-hosted Bitwarden/Vaultwarden vault into the Orion browser (and later other browsers) without running the Bitwarden browser extension. Modeled on 1Password's Universal Autofill: press a hotkey in a login field, pick the matching login, and the helper fills it.

Motivation: the Bitwarden Firefox and Chrome extensions lag, show the wrong data and freeze in Orion (Kagi).

## Users
People on macOS who use the Orion browser with a self-hosted Bitwarden or Vaultwarden server. v1 supports one vault account per Mac user. The project is meant to be publishable as open source.

## Tech stack (proposed, see design.md D1)
- Rust (stable), single binary inside a signed `.app` bundle.
- macOS APIs through the `objc2` family of crates (AppKit, Accessibility, CoreGraphics events).
- Vault layer: `bwx-cli` (macOS-focused fork of `rbw`), invoked as a pinned subprocess.
- Test server: Vaultwarden in Docker, seeded with fixture items.
- Test site: a small local HTTPS fixture site with login form variants.

## Conventions
- Specs live in OpenSpec (`openspec/specs`, changes in `openspec/changes`).
- Every `#### Scenario` in a spec maps to at least one acceptance test, named by the scenario's ID (e.g. `FILL-007`). Unit tests are welcome but never the only coverage for a scenario.
- Acceptance tests come in two tiers:
  - **Tier A (any OS, CI):** vault layer and URL matching against a real Vaultwarden container.
  - **Tier B (macOS, real browser):** the whole hotkey → pick → fill path against the fixture site in real Orion, Safari and Chrome. The oracle is what the fixture server receives, not what the helper thinks it did.
- Secrets are never logged, never written to disk by the helper, and are zeroized after use.
- Fail closed: when the helper is unsure about the site, the field or the focus, it fills nothing and says why.
