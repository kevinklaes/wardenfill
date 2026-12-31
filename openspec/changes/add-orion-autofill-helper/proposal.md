# Proposal: add-orion-autofill-helper

## Why
The Bitwarden Firefox and Chrome extensions work badly in Orion: they lag, show the wrong logins and freeze. Bitwarden has no official way to fill on macOS outside the browser extension. Desktop auto-type and registering as a macOS password provider are both still open requests on Bitwarden's forum (staff said in Oct 2025 the desktop app has no autofill; a Feb–Jun 2026 thread on the provider request has no shipped version).

Orion also gives a native route little to work with: its own help page covers only its built-in password manager and the 1Password extension, a user on Orion's feedback board reports that third-party macOS AutoFill providers show nothing in Orion, and Orion's AppleScript support has no `do JavaScript`.

1Password solves the same problem with Universal Autofill: a global hotkey that recognizes the site and fills the login in any browser. Nothing equivalent exists for Bitwarden on macOS:
- `rbw` and its macOS fork `bwx-cli` are solid Rust vault clients (agent, Touch ID, TOTP, URL lookup) but do not fill anything.
- Raycast's Bitwarden extension works with self-hosted servers but only searches and copies or pastes; it doesn't match the current site.
- `bitwarden-autotype` does auto-type for Bitwarden, but on Windows only (AutoHotkey).
- Keyguard (third-party Bitwarden client) lists autofill among its features, but I couldn't confirm that it fills browser logins on macOS or works with Vaultwarden.

So the missing piece is the glue: read which site the focused browser tab is on, find the matching logins, and fill the chosen one safely.

## What Changes
Add a new macOS menu bar helper, `wardenfill`, that:
- **Vault access:** uses `bwx-cli` against the user's self-hosted Bitwarden or Vaultwarden server, with Touch ID unlock and the vault kept in `bwx`'s agent, not in the helper.
- **Browser context:** reads the URL of the page that holds the focused field in Orion, cross-checked two ways (Accessibility tree and AppleScript), and refuses to fill when it can't read or trust it.
- **URL matching:** matches logins using Bitwarden's own URI match rules (base domain, host, starts with, exact, regex, never), with phishing checks on top.
- **Credential fill:** on a global hotkey, shows a small native picker and fills username, password, or both into the focused fields by synthesizing keystrokes, re-checking focus before each step.
- **TOTP:** fills or copies the login's one-time code for the follow-up page.
- **Menu bar app:** lock state, settings, permission onboarding, launch at login.

Orion is the first target. Safari and Chromium browsers (Chrome, Brave, Arc, Edge) follow in the same release through the same adapter shape. Firefox and native apps come later.

## Out of scope (this change)
- Passkeys.
- A macOS AutoFill Credential Provider extension (Swift). Orion appears not to call providers, so it wouldn't help the main use case. Revisit if Orion adds support or Bitwarden ships its own.
- Editing items. Saving logins, with a new password for a saved one and password generation, came later, with the change `save-logins`; for anything else in an item, use the web vault.
- Filling identities or custom fields. Credit cards came later, with the change `fill-credit-cards`; of a card's custom fields it uses only the ZIP.
- Windows and Linux.

## Impact
- New code only. No change to the user's server or vault.
- Needs on the user's Mac: Accessibility permission (to read the focused field and type), Automation permission for each browser (to read the tab URL), and `bwx-cli` installed and logged in to their server.
- Signing: macOS ties Accessibility permission to the app's code signature, so a stable signature matters even for personal use. A Developer ID certificate from the maintainer's Apple developer account is the clean path for release builds; people building from source can sign with their own certificate.

## Sources checked (Dec 21, 2026)
- bwx-cli: https://docs.rs/crate/bwx-cli/2.3.0 and its CHANGELOG
- rbw: https://github.com/doy/rbw
- Orion AppleScript URL/title: https://forum.keyboardmaestro.com/t/orion-web-browser-getting-url-or-title-via-applescript/31908
- Orion AppleScript, no `do JavaScript`: https://orionfeedback.org/d/2262-applescript-control-like-safari-and-chrome/12
- Orion password management: https://help.kagi.com/orion/features/password-management.html
- Orion and system password providers: https://orionfeedback.org/d/8590-passwords-app-integration/25
- 1Password Universal Autofill in Orion: https://www.1password.community/discussions/1password/support-for-orion-browser/75299/replies/75535
- Bitwarden desktop autofill status: https://community.bitwarden.com/t/autofill-with-macos-26-tahoe/89661
- Bitwarden macOS provider request: https://community.bitwarden.com/t/register-as-macos-password-and-passkey-provider/93723
- Bitwarden URI match detection: https://bitwarden.com/help/uri-match-detection/
- bitwarden-autotype (Windows): https://github.com/anonymous1184/bitwarden-autotype
