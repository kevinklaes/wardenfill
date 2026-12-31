# Proposal: add-native-picker

## Why
The first version picks a login with an AppleScript `choose from list` dialog. It takes focus away from the browser, can't search, and offers only Fill. The settings were a JSON file opened in a text editor.

## What Changes
- **Picker panel:** a floating, non-activating panel near the top of the screen. The browser stays the active app, so its field keeps focus. It shows the site, any warnings (not encrypted, site not confirmed), a search box, up to 8 rows (name, and username or "not saved for this site"), and the keys that work now.
  - Type to search every login in the vault by name or username; logins not saved for the page still need the confirm from MATCH-030.
  - ↑/↓ choose, Return fills, a click fills that row, Escape or a click elsewhere closes it, and it closes by itself after 2 minutes.
  - ⌘1 copies the username, ⌘2 copies the password (both concealed and cleared after 15 s), ⌘3 fills the one-time code.
- **Settings window:** fill hotkey, vault client path, sync interval, http allowlist, auto-submit sites, apps to leave alone, lock on sleep, copy the code after fill, and the choice of the old dialog. Values are checked on Save; problems are listed by field and nothing is written until all are valid. A new hotkey is registered before saving; if macOS refuses it, the old one keeps working.
- The confirms ("isn't saved for this site", first fill into an app) are a native alert with Cancel as the default.
- `picker = "dialog"` in settings keeps the old AppleScript dialog.

## Not in this change
- Placing the panel next to the focused field (it opens near the top of the screen, like Spotlight).
- Paste-the-password and per-site fill method (credential-fill D7); the settings window doesn't have them yet.
- A key-recording control for the hotkey; it's typed as text (`cmd+shift+L`).

## Impact
- Every fill looks different, so the Mac test round covers it with the other open items.
- The picker request carries the names and usernames of all logins for search; still no secrets.
