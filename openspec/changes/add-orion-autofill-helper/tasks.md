# Tasks: add-orion-autofill-helper

Each group ends when its listed scenarios pass as acceptance tests. Rough sizes assume one developer.

## Progress
- Since the first slice: picker panel, settings window, Touch ID unlock, more browsers and apps, start at login, Mac checks on CI or self-hosted runners. See the later changes in openspec/changes.

### First build slice
- Built: workspace, vault adapter (bwx and rbw), metadata index, URL matching, browser-context rules, fill engine with focus guard, TOTP after fill and on OTP fields, Orion adapter (Accessibility + AppleScript), Unicode typer, concealed clipboard, AppleScript picker, menu bar app with hotkey, lock on sleep/screen lock, periodic sync.
- Tested: engine acceptance tests on any OS with a simulated Orion; Tier A against a real Vaultwarden with real bwx and rbw (Linux CI); macOS build and clipboard check on a macOS CI runner; Tier B runner and Orion check script ready for a developer's Mac.
- Partly done (not ticked): 2.2 lock/sleep hooks are in the app but only the engine side is tested; 4.x Orion adapter written, waiting for real-Orion results; 5.2 picker is a stopgap dialog; 5.5 copy actions exist in the engine, not in the dialog yet; 6.1 OTP field detection by label only; 7.1 menu bar without settings window, onboarding or launch at login.

## 0. Spikes (about 1 week; each answers a design risk before we build on it)
- [x] 0.1 Orion context: does Orion expose `AXURL` on the `AXWebArea` containing a focused field, including inside iframes? Does `URL of current tab of window 1` stay correct with several windows and tabs? (D5, Q4)
- [x] 0.2 Typing: post Unicode key events into an Orion password field, including while Orion holds secure input; measure characters per second; check a React-controlled form accepts them. (D7) (fills typed into Orion on a developer's Mac; `wardenfill type-test`)
- [x] 0.3 Field detection: confirm Orion reports `AXSecureTextField` for password inputs and that the next field after Tab can be identified. (D7)
- [x] 0.4 Vault layer: install `bwx-cli` against a Vaultwarden container; confirm `list --raw` / `search --raw` output includes URIs and their match types, and whether equivalent domains are exposed; confirm Touch ID unlock and `bwx code`. Covers Q9 (LAN-only and self-signed or private-CA servers). (D2, D6)
- [x] 0.5 Picker UI: a non-activating `NSPanel` from Rust via objc2 that takes keyboard input and returns focus to the field on close. (Q7) (built in add-native-picker)
- [x] 0.6 Write up spike results and update design.md before group 1. (results are in the Progress notes and the later changes)

## 1. Foundation (about 1 week)
- [x] 1.1 Rust workspace: `core` (matching, focus guard, fill plan; no macOS deps), `vault` (adapter trait, `BwxCli`, `RbwCli`), `macos` (AX, events, AppleScript, UI), `app` (menu bar binary), `e2e` (test harness).
- [x] 1.2 Vaultwarden Docker fixture with a seeding script (accounts, logins for every match type, TOTP items, regex and never items).
- [x] 1.3 Fixture HTTPS site on `*.wardenfill.test` with a local CA: simple login, two-step, React inputs, same-origin iframe, cross-origin iframe, OTP page, lookalike host, focus-stealing page. Server records what it receives. (tested on Linux; no browser has used it yet)
- [x] 1.4 CI: lint, unit tests, Tier A acceptance on Linux. `make e2e-mac` target for Tier B.
- [x] 1.5 Scenario-ID traceability check: CI fails if a spec scenario ID has no test.

## 2. Vault access (about 1 week)
- [x] 2.1 `BwxCli` adapter: version check, unlocked/unlock/lock/sync, list metadata, get one secret, code.
- [x] 2.2 In-memory metadata index with zeroizing secret buffers; lock/sleep/screen-lock hooks.
- [x] 2.3 `RbwCli` fallback adapter passing the same suite.
- [x] Acceptance: VAULT-001…031. (Tier A, real Vaultwarden)

## 3. URL matching (about 1 week)
- [x] 3.1 URL parsing, IDNA, bundled Public Suffix List.
- [x] 3.2 Match types and ordering; recent-use store (no secrets, hosts hashed).
- [x] 3.3 Phishing corpus as a data-driven acceptance table.
- [x] Acceptance: MATCH-001…030.

## 4. Browser context, Orion first (about 1 week)
- [x] 4.1 Browser adapter trait; Orion adapter (AX + AppleScript cross-check).
- [x] 4.2 Frame-origin check, https rule, allowlist.
- [ ] Acceptance (Tier B, Orion): CTX-001…030. (scripts/e2e-mac.sh; Orion run by hand, a full run on a Mac runner still to come)

## 5. Fill engine and picker (about 2 weeks)
- [x] 5.1 Global hotkey registration.
- [x] 5.2 Picker panel: list, search, preselect, confirm for non-matching and single-source sites. (add-native-picker)
- [x] 5.3 Fill plan (password-only, username-Tab-password, two-step memory).
- [x] 5.4 Focus guard and chunked typer.
- [x] 5.5 Copy and paste actions with concealed clipboard and clearing.
- [ ] Acceptance (Tier B, Orion): FILL-001…040, MATCH-030. (scripts/e2e-mac.sh; a full run on a Mac runner still to come)

## 6. TOTP (2–3 days)
- [x] 6.1 Post-fill clipboard code; OTP-field detection; period-edge wait.
- [x] Acceptance: TOTP-001…012.

## 7. Menu bar app (3–4 days)
- [x] 7.1 Status icon and menu, settings window, permission onboarding, launch at login. (settings window in add-native-picker, launch at login in add-mac-ci-and-login-item)
- [ ] Acceptance: APP-001…030. (APP-001 and APP-030 still need the running app on a Mac)

## 8. More browsers (about 1 week)
- [x] 8.1 Safari, Chrome, Brave, Arc, Edge adapters. (plus Firefox, Vivaldi and others in add-more-browsers-and-apps)
- [ ] 8.2 Run the full Tier B suite in each. (in mac-browsers.yml for Safari, Chrome and Firefox; first green run still to come)

## 9. Packaging (needs the maintainer's Apple developer account)
- [ ] 9.1 The maintainer creates a Developer ID Application certificate in their Apple developer account and makes it available to the release build machine.
- [ ] 9.2 Signed, hardened-runtime build; stable bundle ID so Accessibility permission survives updates. (scripts/bundle-app.sh signs with CODESIGN_IDENTITY; needs 9.1)
- [ ] 9.3 Optional notarization if the tool is ever shared.

## Later (separate changes)
- Firefox (AX-only URL reading).
- Native apps via `app://<bundle-id>` URIs.
- Credential provider extension (Swift) if Orion supports providers or Bitwarden doesn't ship its own.
- Passkeys.

Estimated total for groups 0–8: about 9–10 developer weeks.
