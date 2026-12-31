# Design: add-more-browsers-and-apps

## D1. Targets
The frontmost app's bundle ID picks a target (case-insensitive):
- **Browser:** name, bundle IDs, and the AppleScript that returns the front tab's URL, or none. Safari and Orion: `URL of current tab of front window`. Chromium family (Chrome, Chromium, Brave, Edge, Arc, Vivaldi): `URL of active tab of front window`. Opera, DuckDuckGo and the Firefox family have none that works.
- **App:** name, bundle IDs, website domains. The page context URL is `macapp://<bundle id, lowercase>`.

`disabled_apps` wins over the built-in lists; `extra_apps` adds apps. Anything else is unsupported, as before.

## D2. Browser context without AppleScript
For a browser without a tab-URL script, the Accessibility URL of the web area around the focused field is used alone. It comes from the browser's own accessibility tree for the exact document holding the field, so it is not weaker than AppleScript (which reports the tab, not the frame). Frame and https checks run as before. There is no extra confirm; if the URL can't be read, nothing is filled.

## D3. Native apps
- The context for a native field is `macapp://<bundle id>`. The URL-matching rules gain one case: when the page scheme is `macapp`, only app URIs match (base domain/host/exact compare the bundle ID; starts with compares a dot-separated prefix; regex runs on the `macapp://` string; never never matches). Web URIs never match apps and app URIs never match web pages.
- When no login is saved for the app, logins for the app's website domains are offered as suggestions (not preselected) and need a confirm naming the app.
- Some apps show a sign-in web page inside their window. When the focused field is inside web content (an `AXWebArea` with a URL), that URL is used, with the frame and https checks, and treated as single-source: a confirm is needed because no second source vouches for it.

## D4. Signer pinning
macOS tells us the bundle ID of the frontmost app, but anyone can ship an app with Slack's bundle ID. The code signature is what ties an app to its maker.
- On a fill, wardenfill runs `codesign --verify` on the app bundle, then reads `TeamIdentifier` from `codesign -dv` (or "Apple" for Apple's own apps). Results are cached per process ID.
- No valid signature, or an ad hoc one: refuse.
- First fill: confirm "First fill into X. It's signed by Y. Allow wardenfill to fill into X from now on?", then store `bundle id → team:ID` in `pins.json`.
- Later fills: the signer must match the pin, or the fill is refused, naming both signers and `pins.json`.
- `wardenfill allow <bundle id>` pins an installed app ahead of time (the Mac test runner uses it).

This applies to browsers too, since the same trick works against them.

## D5. Chromium and Electron accessibility
Chromium-based browsers and Electron apps build their accessibility tree only when an assistive app asks. wardenfill sets `AXManualAccessibility = true` on the app element once per process before reading focus. The attribute is ignored by apps that don't know it.

## D6. Choosing the apps
A quick list of common Mac apps that show a username/password sign-in (not a full survey): Slack, Discord, Microsoft Teams, Outlook, Office, OneDrive, Windows App, Zoom, Webex, Spotify, Steam, Battle.net, Epic Games, Dropbox, Notion, Figma, Linear, Obsidian, VS Code, GitHub Desktop, Docker Desktop, Postman, Adobe Creative Cloud, Telegram, WhatsApp, Tailscale, Cyberduck, Transmit, FileZilla, Thunderbird. Many hand sign-in to the default browser, where the browser path covers it; the app entry still helps their in-app fields and in-app web views.

## Testing
- Engine acceptance tests run every browser and several apps through the simulated platform (any OS).
- Tier A seeds `macapp://` and `iosapp://` items into a real Vaultwarden and fills a simulated app through real bwx and rbw, so the URIs and match rules survive the server and clients.
- Tier B: `WARDENFILL_E2E_BROWSER` picks the real browser for `scripts/e2e-mac.sh`. Native apps are checked by hand with `wardenfill probe` (see docs/mac-testing.md).
