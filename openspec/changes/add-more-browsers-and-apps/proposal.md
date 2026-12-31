# Proposal: add-more-browsers-and-apps

## Why
The first change targets Orion. People switch between browsers and also sign in to desktop apps (Slack, Zoom, Teams, Steam and the like) with the same vault. A fill hotkey that works in one browser only covers a small part of where logins are typed.

## What Changes
- **Browsers:** every major macOS browser is supported, identified by bundle ID: Orion, Safari, Chrome (and Beta, Dev, Canary), Chromium, Brave, Edge, Arc, Vivaldi, Opera, DuckDuckGo, Firefox (and Developer Edition, Nightly), Zen, LibreWolf and Floorp. Browsers with an AppleScript tab URL keep the two-source cross-check. Firefox-family browsers, Opera and DuckDuckGo have no usable AppleScript tab URL, so the Accessibility URL of the focused field's web area is the one source; all other checks (frames, https, focus guard, match rules) still apply.
- **Native apps:** about 30 common Mac apps with sign-in screens are supported (chat, meetings, office, storage, developer tools, games, file transfer). A native app has no page URL, so it is identified by its bundle ID, and logins match it through app URIs saved on the item: `macapp://<bundle id>`, or `iosapp://<bundle id>` (the form Bitwarden's mobile apps save). Logins saved for the app's website are offered as suggestions and need a confirm.
- **App signer check:** before the first fill into any browser or app, the user is asked to allow it, and wardenfill remembers who signed it (Apple team ID). A later fill into an app with the same bundle ID but another signer, or an unsigned or ad hoc signed app, is refused. This stops a look-alike app from collecting logins by reusing a known bundle ID.
- **Settings:** `disabled_apps` turns off a built-in browser or app; `extra_apps` adds an app by bundle ID with optional website domains.
- **Chromium and Electron:** wardenfill sets `AXManualAccessibility` once per process so these apps expose their accessibility tree.

## Out of scope (this change)
- Terminals, system password prompts (sudo, Keychain, macOS login), and other password managers. They are not in the app list, and `extra_apps` is the user's choice.
- Saving `macapp://` URIs from wardenfill. People add them in the Vaultwarden web vault or with `bwx add`/`bwx edit`.
- Apps that draw their own text fields without accessibility (some games and Java apps). They are not in the list.

## Impact
- Each browser needs Automation permission where it has an AppleScript tab URL. Native apps need nothing beyond Accessibility.
- `pins.json` in the config folder records allowed signers. Removing a line there makes wardenfill ask again.
- Updates the browser-context and url-matching specs; adds the native-apps spec.
