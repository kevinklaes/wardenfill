# Proposal: add-mac-ci-and-login-item

## Why
Most of the Mac test round can run without a person: GitHub's macOS machines have a logged-in desktop, Safari, Chrome and Firefox, and allow Accessibility. Checks that only a person could run were piling up for the maintainer. Start at login also needs an app bundle.

## What Changes
- **macOS CI (Tier B on GitHub):** a workflow builds Vaultwarden and bwx on a macOS machine and runs `scripts/e2e-mac.sh` in Safari, Chrome and Firefox: simple, password-only, React, two-step, focus-steal, one-time code and screen-lock cases. It also runs `wardenfill hotkey-check` to switch the hotkey and press both with real key events, and builds the app bundle and turns start at login on and off.
- **Screen lock:** a new runner case starts the menu bar app, posts the screen-lock notice and checks that bwx is locked.
- **App bundle:** `scripts/bundle-app.sh` builds `wardenfill.app` (menu bar only, hardened runtime, Apple Events entitlement, usage text), signed ad hoc or with a Developer ID.
- **Start at login:** a menu checkbox and `wardenfill login-item status|on|off`, through macOS's login item service, available when running from the bundle.

- **More of the round without a person:** the picker panel is driven with real key presses (`WARDENFILL_TEST_KEYS`), the frame cases click into the frame through Accessibility (`wardenfill click-frame-field`), the speed case checks FILL-002 from the fill's own timings, and the layouts case switches to German and to a Japanese input method (`wardenfill input-source`).
- **Self-hosted runners:** each workflow can run on the maintainer's own runners (docs/self-hosted-runners.md), with a preflight that sets off the macOS permission prompts once.

## Still manual
- Touch ID (needs a finger), native apps such as Slack (need a signed-in account), sleep (would stop the machine), and signing with a Developer ID (needs the maintainer's account).
