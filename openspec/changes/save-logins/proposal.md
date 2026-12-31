# Proposal: save-logins

## Why
wardenfill fills logins and cards, but saved nothing. After a sign-up or a password change, the login had to be entered in the vault by hand.

## What Changes
- **"Save a login..."** in the menu, and `wardenfill save` in a terminal, save the login of the page in front. Nothing offers to save by itself, and the fill hotkey does what it did.
- **Two ways:** wardenfill generates a password, saves it and types it into the page; or the user types the password into wardenfill's own window. The page's password field is never read, and no keystrokes are recorded.
- **New or update:** if a login with this username is already saved for the site, its password is changed; the old one stays in the entry's history. If not, a new login is saved.
- **A confirm before every change** names the site and the username, with Cancel as the default.
- **An entry that the vault client is known to damage isn't edited.** A new login is saved next to it instead, and the confirm says why. A passkey and the entry's "autofill on page load" setting can't be seen beforehand, so the confirm of every update warns that it would remove them.
- **The vault decides what is reported:** "Saved" or "Updated" appears only after the entry was read back.

## Out of scope
- An offer to save after a sign-in, reading a page's password field, recording keys, and a browser extension.
- Saving from native apps, and from web pages shown inside them.
- Passkeys, one-time-code secrets, cards, identities, folders, notes and organization vaults for new logins.
- Changing anything of an entry except its password, and deleting or merging entries.
- Fixing the vault clients, or talking to the server without them.
- A keyboard shortcut of its own.

## Impact
- No new setting and no new file. Going back to the version before is enough to undo the change; logins saved until then stay in the vault as normal entries.
- Entries saved with Bitwarden's own apps can have an encryption key of their own. Those aren't edited, so for them an update becomes a new login next to the old one. How often that happens depends on the apps in use.
- The username, the entry's name and the site's address are arguments of the vault client for a moment, so other programs on the same Mac can see them. Passwords and notes never are.
- No browser has run this yet. The open tasks need a Mac with a desktop.
