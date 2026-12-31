# Design: add-orion-autofill-helper

## Context
- A Mac user with one self-hosted Bitwarden or Vaultwarden account.
- Primary browser: Orion (WebKit-based). Its AppleScript can read `URL` and `name` of `current tab of window 1`. It has no `do JavaScript`, so we can't fill the page from script the way Safari automation can. Third-party macOS AutoFill providers reportedly show nothing in Orion.
- The fill therefore has to happen at the OS level: read the focused field through Accessibility, type into it with synthesized key events.
- Facts about third-party tools below were checked on Dec 21, 2026 and must be re-verified in the spikes (task group 0) before building on them.

## Goals
1. One hotkey fills the right login in Orion in well under a second when the vault is unlocked.
2. Never type a secret into the wrong place: wrong site, wrong app, wrong field, or a field that lost focus mid-fill.
3. No vault secrets held by the helper longer than one fill; nothing secret on disk from the helper.
4. Acceptance tests that prove the above against a real vault server and real browsers.

## Non-goals
Passkeys, credential provider extension, editing items (saving a login and changing its password came later, with the change `save-logins`), item types other than logins (credit cards came later, with the change `fill-credit-cards`), other OSes (see proposal).

## Architecture

```
┌────────────────────────── wardenfill.app (Rust) ──────────────────────────┐
│                                                                          │
│  Hotkey ─► Context ──► Matcher ──► Picker UI ──► Fill engine ──► Typer    │
│            (browser     (Bitwarden   (AppKit       (focus guard,   (CGEvent │
│             adapters,    URI rules,   NSPanel)      step plan)      unicode │
│             AX + AS)     phishing)                                  keys)   │
│                ▲             ▲                          │                  │
│                │             │ item metadata            │ secret for one   │
│                │             │ (names, usernames, URIs) │ item, zeroized   │
│                │        ┌────┴──────────────────────────┴───┐              │
│                │        │ Vault adapter (subprocess: bwx)   │              │
│                │        └────────────────┬──────────────────┘              │
└────────────────┼─────────────────────────┼─────────────────────────────────┘
                 │ Accessibility +         │ exec, JSON (--raw)
                 │ Apple Events            ▼
              Orion / Safari /       bwx CLI ──► bwx-agent (keys in memory,
              Chrome                              Touch ID, lock timeout)
                                                     │ HTTPS
                                                     ▼
                                               Vaultwarden server
```

## Decisions

### D1. Language: Rust (recommended over Go)
- **The vault layer is Rust.** `rbw`/`bwx-cli` are Rust. If we ever move from subprocess to in-process (D2), it's the same language and crates.
- **Secrets hygiene.** Rust lets us hold secrets in `zeroize`/`secrecy` types and wipe them deterministically. Go's garbage collector can copy and keep strings, so wiping a password in Go is best effort at most.
- **macOS APIs.** The core of this tool is Accessibility (`AXUIElement`), CoreGraphics key events and an AppKit panel. Rust has maintained bindings (`objc2`, `objc2-app-kit`, `core-graphics`, `accessibility-sys`). Go would need cgo for all of it, which removes most of Go's advantages (easy cross-compiling, simple builds).
- **What Go would bring:** faster iteration and a larger pool of contributors who know it. Go has no maintained Bitwarden client of rbw's quality, so it would also shell out to `bwx` or to the official `bw` CLI (Node, noticeably slower per call).
- **Not chosen but noted:** Swift is the most natural language for AppKit and Accessibility. If the Rust picker UI turns out painful, a thin Swift UI shell over a Rust core is the fallback (open question Q7).

### D2. Vault layer: `bwx-cli` as a pinned subprocess
- `bwx-cli` is a fork of `rbw` with first-class macOS support: Touch ID unlock, optional Touch ID gate on reads, native password and 2FA dialogs, LaunchAgent setup, Homebrew builds signed and notarized. Self-hosted servers such as Vaultwarden are configured with `base_url`.
- **Why a subprocess, not the agent socket:**
  - The agent wire format changed in 2.2.0 (line-delimited JSON to length-prefixed MessagePack) and again gained messages in 2.3.0. The CLI's `--raw` JSON output is the more stable interface.
  - Since 2.2.1, an agent signed with an Apple Team ID only accepts clients signed by the same team. Our app would be signed with our own team, Homebrew's `bwx` with its maintainer's, so talking to the socket directly would be refused. Running the `bwx` binary sidesteps this.
- **Calls we use:**
  - `bwx unlocked` / `bwx unlock` — state and unlock (Touch ID or native password dialog).
  - `bwx list --raw` (or `search --raw`) — item metadata including URIs (URIs added to `--raw` list output in rbw 1.15). Used to build the in-memory match index.
  - `bwx get --raw <uuid>` — the chosen item's secret, only at fill time.
  - `bwx code <uuid>` — TOTP.
  - `bwx lock`, `bwx sync`.
- **Pinning:** the helper checks `bwx --version` at start and refuses to run on an untested major/minor version, with a clear message.
- **Risk:** `bwx-cli` is young (renamed from its rbw base in April 2026, latest 2.3.0 from Apr 27, 2026) and looks like a single-maintainer project. Mitigation: the vault adapter is one Rust trait with two implementations planned — `BwxCli` (v1) and `RbwCli` (fallback, plain rbw with pinentry-mac, no Touch ID). Both run the same Tier A acceptance suite.
- **Gap to check in spike 0.4:** whether `--raw` exposes each URI's match type (base domain/host/…). If not, either upstream a small patch or fall back to the account's default match rule with a visible warning.

### D3. Where the decrypted vault lives
- Vault keys live only in `bwx-agent` memory, governed by its lock timeout and Touch ID settings. `bwx` keeps its local copy of the vault encrypted on disk, so fills work offline after a sync.
- The helper keeps an **in-memory metadata index**: item id, name, username, URIs with match types, folder, has-TOTP flag. No passwords, notes or TOTP secrets.
  - Built on unlock, refreshed after `bwx sync` (default every 15 minutes while unlocked, and on demand from the menu).
  - Dropped on lock, sleep, screen lock, fast user switch and quit.
- A password or TOTP code is fetched only after the user picks an item, held in a zeroizing buffer, typed, and wiped. Target lifetime under 2 seconds.
- The helper writes no secret, username or URL to disk or logs. Logs record events and decisions with hosts hashed.

### D4. Unlock and session model
- Default: Touch ID unlock via `bwx` (`touchid_gate` set so every read needs the agent to be unlocked; per-fill Touch ID optional, see Q2).
- The helper locks the vault (`bwx lock`) on screen lock and on sleep by default, in addition to `bwx`'s own `lock_timeout` (default 1 hour).
- When the hotkey is pressed while locked, the helper starts the unlock, then continues the same fill once unlocked, re-reading the context (the user may have moved).

### D5. Reading the browser context
Two independent sources, compared:
1. **Accessibility (primary):** get the system-wide focused element; walk up to the nearest `AXWebArea`; read its `AXURL`. This ties the URL to the document that actually contains the focused field, including iframes.
2. **AppleScript (cross-check):** `URL of current tab of window 1` in Orion (`active tab` in Chromium, `current tab` in Safari).

Rules:
- The frontmost app's bundle ID must be a supported browser; otherwise no fill (native apps are a later change).
- If AX gives no URL, fall back to AppleScript only when the focused element is inside the front window's web area; mark the context "single-source" and require an extra confirm in the picker (Q4 asks whether to refuse instead).
- If the two sources disagree on host, no fill.
- If the focused field's web area has a different host than the top-level tab (cross-origin iframe), no fill by default; the picker shows why.
- Only `https`. `http` allowed only for `localhost`, loopback and hosts on an explicit allowlist (for example LAN services).
- Whether Orion exposes `AXURL` on its web areas the way Safari does is unverified; spike 0.1 settles it. If it doesn't, AppleScript becomes primary and the iframe check becomes a best-effort heuristic.

### D6. URL matching
- Implemented in the helper (not by `bwx get <url>`), so the rules are ours, specified and tested.
- Follows Bitwarden's documented semantics: base domain (default), host (incl. port), starts with, exact, regular expression (case-insensitive), never.
- Base domain uses the Public Suffix List (bundled, updated with releases), so `foo.co.uk` and `bar.co.uk` don't match each other.
- Hosts are compared after IDNA normalization; a host that contains mixed-script or confusable punycode is shown in punycode in the picker.
- Userinfo (`https://bank.com@evil.io`) is never part of the host; the URL parser handles it and the matcher only sees `evil.io`.
- Equivalent domains (Bitwarden "domain rules") are honored only if the vault layer exposes them (spike 0.4). Until then, not used; the picker's search covers the gap.
- Results ordered: exact > host > base domain > starts with > regex, then most recently used.

### D7. Filling
**Method: synthesized keystrokes** (`CGEventKeyboardSetUnicodeString` per character, posted to the HID event tap). Chosen because it works in every browser and fires the same input events as a human typing, so React/Vue-controlled fields accept it.

Alternatives considered:
- *Setting `AXValue` on the field:* instant, but WebKit doesn't reliably fire `input` events for scripted value changes, so many modern login forms ignore it. Kept as an opt-in per-site fallback (Q5).
- *Clipboard paste:* works where typing is blocked, but exposes the password to clipboard managers. Offered only as an explicit picker action, using the concealed pasteboard type and clearing after 15 seconds.
- *Page JavaScript:* not available in Orion.

Fill plan for a login:
1. Focused field is a password field (`AXSecureTextField` subrole) → type password only.
2. Focused field is a text field → type username, then `Tab`, then check the newly focused element is a secure field in the same web area, then type password. If the next field isn't a password field (two-step login), stop after the username and leave the password for the next hotkey press.
3. Never press Enter by default (Q3 asks about auto-submit).

**Focus guard**, checked before typing and between chunks (every 8 characters and before `Tab`):
- Same frontmost app (bundle ID + PID), same window, same focused element (or the expected next field), same web area URL host.
- Any mismatch → stop at once, type nothing more, show "Fill stopped: focus changed". Characters already typed stay (we can't take them back), so chunks are small and the guard runs often.
- The picker panel is non-activating, so dismissing it returns focus to the same field.

**Secure Event Input:** another app holding secure input (some terminals, password prompts) blocks reading keys, not posting them, but we verify in spike 0.2 that posting works into Orion's password fields while Orion holds secure input.

### D8. TOTP
- If the filled login has TOTP, after the fill the helper puts the current code on the clipboard (concealed type, cleared after 30 s) and shows a small notification, matching the Bitwarden extension's default.
- Pressing the hotkey on a one-time-code field fills the code directly. "One-time-code field" is detected by AX: a text field whose title, placeholder or label mentions code/OTP/2FA/verification, or simply the picker's "Fill code" action for the last-filled login within 2 minutes.

### D9. Other browsers
Same adapter trait (`bundle id`, `read_url_applescript`, quirks):
- v1: Orion, Safari, Chrome, Brave, Arc, Edge (all expose the tab URL to AppleScript).
- Later: Firefox (no AppleScript tab URL; AX only), native apps via `app://<bundle-id>`-style URIs stored on items.

### D10. Credential provider extension and passkeys
- A macOS AutoFill Credential Provider extension (Swift, `ASCredentialProviderViewController`) would put our logins in the system AutoFill menu of Safari and apps that use it. Orion reportedly doesn't pass service identifiers to providers, so it wouldn't help in Orion today. It would also need a sandboxed app extension and a shared store of item metadata. Deferred; revisit if Orion adds support or Bitwarden ships its own provider (a "MacOsNativeCredentialSync" feature flag was spotted in April 2026, unconfirmed).
- Passkeys need either a provider extension or a browser extension; out of scope.

### D11. Packaging and permissions
- `wardenfill.app`, menu bar only (`LSUIElement`), launch at login via `SMAppService`.
- Permissions: Accessibility (required), Automation per browser (prompted on first use), Notifications (optional).
- Signing: Developer ID Application certificate from the maintainer's Apple developer account for release builds; hardened runtime; notarization if it's ever shared. Without a stable signature, macOS drops the Accessibility grant after each rebuild. Dev builds can use a self-signed local certificate as a stopgap.
- Install of `bwx-cli` via Homebrew, plus `bwx setup-macos` for its LaunchAgents. The helper's onboarding checks for it but doesn't install it.

## Testing approach
The project relies on acceptance and end-to-end tests, not unit tests alone. Every spec scenario has an ID and at least one acceptance test.

**Tier A — vault and matching (Linux or macOS, runs in CI):**
- Vaultwarden in Docker with a seeded test account: logins with each URI match type, multiple matches on one site, TOTP items, items with individual item keys, a regex item, a "never" item.
- Tests drive the real `bwx` binary against it (with a test profile, password unlock in place of Touch ID) through the helper's vault adapter.
- Matching acceptance corpus: a table of (page URL, expected item ids) including phishing lookalikes: `bank.com.evil.io`, `evil.io/?bank.com`, `https://bank.com@evil.io`, punycode homographs, `http://` downgrade, IP addresses, ports, public-suffix edge cases (`github.io` subdomains).
- Lock and sync behavior: lock → index cleared → hotkey asks to unlock.

**Tier B — real browser end to end (macOS only):**
- A fixture HTTPS site on `*.wardenfill.test` (local CA trusted on the test Mac) with pages: simple login, two-step username-then-password, React-controlled inputs, login inside a same-origin iframe, login inside a cross-origin iframe, OTP page, a lookalike host, a page that steals focus 300 ms after load.
- The test runner opens the page in Orion (then Safari, Chrome) via AppleScript, focuses the field via AX, triggers the fill through the helper's test entry point (same code path as the hotkey after the key event), picks the item, and submits.
- **Oracle:** the fixture server's record of what it received. Positive tests assert the right username/password arrived; negative tests assert nothing was typed (field values empty, nothing received).
- One smoke test sends the real global hotkey via `CGEvent` to cover hotkey registration.
- Needs a Mac with Accessibility and Automation granted to the test runner. GitHub-hosted macOS runners can't grant those reliably, so Tier B runs on a developer's Mac (`make e2e-mac`) or a self-hosted runner (Q8).

**Unit tests:** where they help (URL parsing, PSL, focus guard state machine), not as a substitute for the above.

## Risks
| Risk | Mitigation |
|---|---|
| Orion doesn't expose `AXURL` on web areas | Spike 0.1; fall back to AppleScript primary + weaker iframe check |
| Orion's AppleScript breaks in an update (it's evolving) | AX primary; Tier B runs on each Orion update; clear error |
| Keystroke typing too slow for long passwords | Measure in spike 0.2; per-char delay tunable; AXValue fallback per site |
| Keyboard layout or IME interferes | Unicode-string events bypass layout; test with a non-US layout and an IME active |
| `bwx-cli` abandoned or breaking | Version pin; `RbwCli` fallback adapter |
| Typing into the wrong window | Focus guard every 8 chars; small chunks; Tier B focus-steal test |
| Accessibility grant lost on rebuild | Stable signing identity (D11) |

## Migration
None; new tool. Users can keep the Bitwarden extension in other browsers and remove it from Orion once they're happy.

## Decided (Dec 21, 2026)
| # | Question | Decision |
|---|---|---|
| Q1 | Which hotkey? | ⌘⇧L, the Bitwarden extension's autofill shortcut. Changeable in settings. |
| Q2 | Touch ID on every fill, or only on unlock? | Only on unlock; vault locks on sleep, screen lock and after 1 hour. |
| Q3 | Auto-submit after filling? | Off; opt-in per site. |
| Q4 | When only AppleScript can read the URL, confirm or refuse? | Require an extra confirm in the picker. Revisit after spike 0.1. |
| Q5 | Allow the instant AXValue fill method? | Off; opt-in per site for slow-typing cases. |
| Q6 | Copy the TOTP code to the clipboard after a fill? | On, cleared after 30 s. |
| Q7 | All-Rust UI, or a thin Swift UI shell over a Rust core? | All Rust via objc2; revisit only if spike 0.5 shows the picker is painful. |
| Q8 | Where do the real-browser (Tier B) tests run? | On a developer's Mac via `make e2e-mac`; a self-hosted runner later if wanted. |
| Q10 | Repo and name | `wardenfill`. |

## Still open
| # | Question | Working assumption |
|---|---|---|
| Q9 | Which server setups to support: LAN-only servers, self-signed or private-CA certificates? | Support all three through `bwx`'s own server settings; the test fixture uses a private CA. Confirm in spike 0.4. |

## Spike results (first build slice)
**0.4 Vault layer (done, Linux, Vaultwarden 1.38.0, bwx-cli 2.3.1 and rbw 1.15.0):**
- Both clients log in, unlock, sync, list, get and produce TOTP codes against Vaultwarden over plain http and through a proxy. Server unreachable: `list`, `get` and `code` keep working from the local copy; `sync` fails.
- `list --raw` returns URIs as plain strings, **without match types**. `get --raw <id>` returns them with match types, but also returns the password. So the helper can't know match types without fetching secrets. Decision: the index treats every URI as base domain for the picker list (`match_types_known = false`), and the engine checks the picked item's real match types from `get --raw` before typing. A login whose real rule doesn't match (host with another port, exact, never, ...) is treated as non-matching and needs the "isn't saved for <host>" confirmation. Effect: the picker can list a few extra candidates, but nothing is typed under a rule that doesn't match without a confirm. A small upstream change (match types in `list --raw`) would make the list exact; the adapter already reads them if present.
- `list --raw` has no TOTP flag either; whether an item has TOTP is learned from `get --raw` at fill time.
- Vaultwarden 1.38 requires the `Bitwarden-Client-Version` header; both clients send it.
- Equivalent domains: not exposed by either client; not used (as planned).
- Touch ID and LAN/self-signed servers (Q9) are configured in `bwx` itself; not exercised here.

**0.1, 0.3 Orion context and field detection (done, on a Mac with Orion, Dec 21, 2026):**
- Orion exposes `AXURL` on its `AXWebArea`s, and a field inside an iframe sits in its own nested web area with the frame's URL. `wardenfill probe` on the cross-origin fixture page read `http://127.0.0.1:8765/frame` (frame) and `http://localhost:8765/iframe-cross` (page), and the decision was "would not fill" with both hosts named. So D5 works as designed in Orion: Accessibility is the primary source and the iframe check is exact, not a heuristic.
- Password fields are `AXTextField` with subrole `AXSecureTextField`.
- AppleScript `URL of current tab of window 1` works (about 150 ms per call).
- The system-wide `AXFocusedUIElement` query returned nothing for Orion; asking Orion's application element works. The adapter asks the app first.
- System Events (used by the no-build check script) lists `AXURL` but can't read its value; native reads work.

**0.2 Typing:** `wardenfill type-test` measures speed and accuracy on a Mac; the Tier B `react` case checks framework-controlled inputs. Pending results.

**0.5 Picker panel:** not started. The first slice uses an AppleScript `choose from list` dialog; the engine gives focus back to the browser and re-checks the focused element before typing.
