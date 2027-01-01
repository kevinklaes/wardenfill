# Trying wardenfill on a Mac

Everything below runs from a terminal in a clone of this repository. The
order goes from "no build, no vault" to the full menu bar app.

## 0. What you need

- macOS with Orion installed.
- `bwx-cli` 2.3.x, logged in to your Bitwarden or Vaultwarden server.
  It isn't in Homebrew's main list; install it one of two ways:
  - from its author's tap: `brew install DrewCarlson/tap/bwx-cli`
  - or from crates.io, then sign it ad hoc so macOS lets the agent use
    the Keychain:
    ```sh
    cargo install --locked bwx-cli --version 2.3.1
    codesign --force -s - ~/.cargo/bin/bwx ~/.cargo/bin/bwx-agent
    ```
  Then `bwx config set email ...`, `bwx config set base_url https://your-server`,
  `bwx login`.
  A self-signed or private-CA server certificate is set up in `bwx` itself,
  not in wardenfill.
- Rust (`rustup`), for building from source. That is the way for everyone.
  If you have access to the maintainer's Forgejo server and a Mac with Apple
  silicon, you can instead download the unsigned binary, artifact
  `wardenfill-mac-arm64-unsigned`, from the page of a CI run there in which the
  job `macos` ran (docs/self-hosted-runners.md). Unpack it, then make it
  executable and, if a browser downloaded it, take away macOS's download mark:
  ```sh
  chmod +x wardenfill
  xattr -d com.apple.quarantine wardenfill
  ```
  Use its path where the commands below say `./target/release/wardenfill`.
- For the automated browser tests only: Docker (Docker Desktop, OrbStack or
  colima) and python3.

Permissions: macOS asks the first time. The app running the commands
(Terminal, iTerm, ...) needs **Accessibility** (System Settings > Privacy &
Security > Accessibility; from macOS 27.3 it is System & App Protection
Override, see [release.md](release.md)) and permission to control **Orion** and
**System Events** (Privacy & Security > Automation).

## 1. Check what Orion exposes (no build, no vault)

```sh
scripts/orion-check.sh
```

It starts a small local test site, opens four pages in Orion one after the
other and reads the focused field through Accessibility. Click into the
field when it asks. The summary answers the spec's open question
(spike 0.1, 0.3):

- whether Orion reports the page URL (`AXURL`) on the web area around a
  focused field,
- whether a field in an iframe reports the frame's own URL,
- whether password fields are `AXSecureTextField`,
- whether AppleScript reads the current tab's URL.

If `AXURL` is missing, wardenfill still works, but every fill asks for an
extra confirmation ("Site not confirmed"), because only one source could
read the address. Please paste the summary into the PR.

## 2. Build and try single commands

```sh
cargo build --release -p wardenfill
./target/release/wardenfill doctor
```

`doctor` checks the vault client, its version, whether the vault is
unlocked, Accessibility, and Automation for each running browser that
wardenfill asks over AppleScript.

```sh
./target/release/wardenfill probe            # what the helper sees, no vault
./target/release/wardenfill type-test        # typing speed and accuracy, no vault
./target/release/wardenfill fill             # one real fill
./target/release/wardenfill save             # save a login (section 9)
```

Each waits 5 seconds (`--delay N` to change) so you can click into a field
in Orion. `fill` shows the picker panel with the matching logins and types
the one you choose. It never presses Return unless the site is in
`auto_submit_sites`. In a card field it lists cards instead (section 8).

Settings live in `~/Library/Application Support/wardenfill/settings.json`
(created on first run), and the menu's **Settings...** window edits the
common ones. Notable keys: `vault_client_path` (default `bwx`,
found on PATH or in `/opt/homebrew/bin`), `hotkey` (default `cmd+shift+L`),
`http_allowlist` (hosts where plain http is OK, e.g. `"router.lan"`),
`auto_submit_sites`, `copy_totp_after_fill`, `picker` (`"panel"`, or
`"dialog"` for the old macOS dialog; it makes no difference for the window that
saves a login).

### The picker

The picker opens near the top of the screen without taking focus from the
browser. Type to search every login, ↑/↓ to choose, Return to fill, or click
a row. ⌘1 copies the username, ⌘2 copies the password (both cleared from the
clipboard after 15 seconds), ⌘3 fills the one-time code. Escape, or a click
anywhere else, closes it. ⌘A, ⌘C, ⌘X and ⌘V work in the search box and in the
fields of the settings window.

## 3. The menu bar app

```sh
./target/release/wardenfill
```

A padlock appears in the menu bar. Press **⌘⇧L** in a login field in Orion.
The menu shows the vault state and last sync, and has **Fill a card field**
(section 8), **Save a login...** (section 9), Unlock, Lock, Sync now, Settings
and Quit. The vault locks when the Mac sleeps, the screen locks or you switch
users, and `bwx` locks it after an hour on its own.

Running from Terminal means macOS attributes Accessibility to Terminal. As an
app it has a permission entry of its own and can start at login:
`scripts/install-app.sh`, see [release.md](release.md).

## 4. Automated browser tests (Tier B)

```sh
scripts/e2e-mac.sh                 # all cases
scripts/e2e-mac.sh simple react    # some cases
```

This starts a throwaway Vaultwarden in Docker, seeds a test account, logs a
**separate** `bwx` profile (`BWX_PROFILE=wardenfill-e2e`) in to it, starts
the local test site, and fills each test page in Orion through
`wardenfill fill`. The test site's record of what it received is the
oracle. Your own `bwx` profile and vault are not touched; the test profile
and container are removed at the end.

Cases and the scenarios they check:

| Case | Scenarios |
|---|---|
| simple | FILL-001, FILL-010, CTX-010 |
| password | FILL-011 |
| react | FILL-013 (inputs that only accept typed input events) |
| twostep | FILL-012 |
| iframe-same | CTX-021 (clicks into the frame's field through Accessibility) |
| iframe-cross | CTX-020 (must fill nothing) |
| focus-steal | FILL-020 (typing must stop when the page moves focus) |
| totp | TOTP-001, TOTP-002 (takes about 40 s) |
| screen-lock | VAULT-022 (the menu bar app locks the vault on screen lock) |
| panel, panel-escape | PICK-050 (the real picker panel, driven by key presses) |
| speed | FILL-002 (under half a second before the panel) |
| layouts | FILL-030, FILL-031 (switches to German, then a Japanese input method, and back) |
| lookalike | MATCH-010 (must fill nothing on a host that only looks like the login's); HTTPS mode only |

The payment pages, filled with an invented card. **None of these cases has run
yet**, so they name no scenario:

| Case | What it checks |
|---|---|
| pay | One pick fills number, name, expiry, security code and ZIP |
| pay-split | Month and year in two fields, the year with four digits |
| pay-select | Month and year as dropdowns: number and code are filled, the dropdowns stay |
| pay-frames | Name and ZIP on the page, the rest in frames: it stops at the first frame, asks there, then fills the rest |
| pay-one-frame | All fields in one frame of another host, after one confirm |
| pay-format | A number field that puts in spaces while it is typed |
| pay-auto, pay-auto-frames | The page moves the focus on by itself: no field is skipped, on the page and with a frame per field |
| pay-shipping | A shipping ZIP after the security code stays empty |
| pay-otp, pay-email | It stops at a one-time code or e-mail field after the expiry |
| card-frame-cancel | Cancel in the confirm: nothing is filled |
| card-again | In the menu bar app: a second press, after a stop, needs no picker |

No case for cards may see a Return. The frame cases use the real panel and press
the confirm's button through System Events.

The pages for saving a login. **None of these cases has run yet** either. They set
`WARDENFILL_TEST_SAVE`, with which `wardenfill save` makes a password and answers
the confirm by itself, on `localhost`, loopback addresses and
`*.wardenfill.test` only. So none of them opens the real window:

| Case | What it checks |
|---|---|
| signup | The login is saved, then the password goes into its field and the one to repeat it; nothing is sent before the script presses Return |
| change-password | In "Current password" nothing is saved. In "New password" the same entry is updated, both new fields are filled, and "Current password" stays empty |
| signup-cross | A sign-up form in another host's frame: refused, nothing saved |
| signup-steal | The page moves the focus: typing stops within 8 characters, and the login is saved |

The layouts case changes your keyboard while it runs and puts it back at
the end; leave the keyboard alone until it's done.

Results are written to `e2e-artifacts/results.txt`.

On your Mac the pages come over plain http from `localhost`, and nothing in
your keychain changes. The workflow "Mac browsers", which is started by hand,
is set up to run the same cases over HTTPS, on
host names under `wardenfill.test`, with a certificate authority that exists
only for that run. It sets `WARDENFILL_E2E_HTTPS=1` for that. HTTPS mode is
for CI jobs only: anywhere else the script stops before it makes or trusts
anything. No browser has run it yet, because there is no Mac runner with a
desktop (docs/self-hosted-runners.md).

## 5. Other browsers

The Tier B runner takes the browser by its app name:

```sh
WARDENFILL_E2E_BROWSER=Safari scripts/e2e-mac.sh
WARDENFILL_E2E_BROWSER="Google Chrome" scripts/e2e-mac.sh
WARDENFILL_E2E_BROWSER=Firefox scripts/e2e-mac.sh
```

Allow Terminal to control that browser when macOS asks. Firefox, Zen,
LibreWolf, Floorp, Opera and DuckDuckGo have no AppleScript tab URL, so
wardenfill reads the page address from Accessibility alone there (no
Automation prompt). The first time it runs in a browser, Chrome, Edge,
Brave and Arc may take a second to build their accessibility tree.

## 6. Native apps

wardenfill also fills sign-in fields in about 30 common apps (Slack, Zoom,
Teams, Discord, Steam, Dropbox and others; the list is in
`crates/core/src/apps.rs`). A login matches an app when it has an app URI:

- `macapp://com.tinyspeck.slackmacgap` (the app's bundle ID), or
- `iosapp://us.zoom.xos`, which Bitwarden's iPhone app saves; it works when
  the Mac app has the same bundle ID.

Add the URI in the Vaultwarden web vault (edit the login, add a URI). To
find an app's bundle ID: `osascript -e 'id of app "Slack"'`. If no login has
the app's URI, logins for the app's website (for Slack, `slack.com`) are
offered after a confirm.

To check an app by hand, open its sign-in screen and run:

```sh
./target/release/wardenfill probe --delay 8
```

then click into the email field. It should say "Supported: yes, app …" and
show a focused text field. Then try `wardenfill fill` the same way.

**First fill in each browser or app:** wardenfill asks once, naming who
signed the app (its Apple team ID), and remembers it in `pins.json` next to
`settings.json`. If an app with the same bundle ID later turns up signed by
someone else, or unsigned, it refuses. `wardenfill allow <bundle id>`
allows an installed app ahead of time and prints its signer. Delete its
line from `pins.json` to be asked again.

Settings: `disabled_apps` (bundle IDs to leave alone, browsers included)
and `extra_apps` (`[{"name": "My App", "bundle_ids": ["com.example.app"],
"domains": ["example.com"]}]`) to add one.

## 7. Touch ID unlock

bwx unlocks with Touch ID only after a one-time setup, and only when its
`touchid_gate` setting isn't `off` (the default). This does both:

```sh
./target/release/wardenfill touchid
```

If the vault is locked, bwx asks for your master password once. Then it
stores the vault keys in the Keychain behind Touch ID and sets
`touchid_gate` to `signing` (Touch ID to unlock, and when an SSH key from
your vault is used; not on every fill). The menu has the same thing as
**Set up Touch ID unlock...**, and `wardenfill doctor` shows whether it's on.

To check it: run `bwx lock`, click into a login field and press **⌘⇧L**.
The Touch ID prompt should appear instead of the password dialog, then the
picker. If you cancel Touch ID, bwx falls back to the master password.
bwx asks for the master password again after you add or remove a
fingerprint (run `wardenfill touchid` again then), or log in to the server
again. To turn it off: `bwx touchid disable`.

## 8. Cards

wardenfill fills cards in browsers only. Use an invented card for trying it, and
the local test site rather than a shop:

```sh
python3 e2e/fixture-site/server.py       # its index lists the payment pages
./target/release/wardenfill probe        # click into a card field
./target/release/wardenfill fill         # the same as the hotkey
./target/release/wardenfill fill --card expiry
```

- `probe` prints what the page says about the field (label, placeholder,
  identifier and so on), whether it has content (never the content), which card
  part it is recognised as, and whether a card could be filled there, with the
  hosts of the tab and the frame.
- `fill` in a card field lists the vault's cards. No card is preselected: choose
  one with ↓ or by typing its name, then Return. ⌘1, ⌘2 and ⌘3 do nothing there.
- `fill --card PART` is the same as **Fill a card field** in the menu, for a field
  that isn't recognised. The parts are `number`, `name`, `expiry`,
  `expiry-month`, `expiry-year` and `security-code`.
- To see a press go on without a picker, use the menu bar app. `wardenfill fill`
  starts afresh each time and remembers no card.
- In a browser without an AppleScript tab address (section 5), every press asks
  for the card again and has an extra confirm, as for logins there.

To have the ZIP filled, add a custom field named `ZIP` to the card in the
Vaultwarden web vault.

### Cards: not run yet, needs a desktop

No real browser has run any of this. Most important first:

1. The frame's and the tab's address in a payment frame, above all in browsers
   without AppleScript (Firefox and others). If `probe` shows the frame's host
   as the tab there, the confirm for another company's frame would be missing.
2. Whether 400 ms is enough for real browsers when a page moves the focus by
   itself, and what Tab reaches. Safari and Orion jump over dropdowns and
   buttons unless a setting says otherwise.
3. What `probe` says about the content of empty, filled, masked and password
   fields. If a browser can't tell, only the focused field is filled.
4. Labels, groups and `autocomplete` in Orion, Safari, Chrome and Firefox, and a
   page token that stays the same on one page.
5. The field keeps its focus after **Fill a card field** in the menu, and the
   panel has no buttons for cards.
6. A second press within 2 minutes in the running app needs no picker. After
   sleep and after a screen lock it does, also with locking on sleep turned off.
7. Every payment case of `scripts/e2e-mac.sh` (section 4).

## 9. Saving a login

The README, "Save a login", has the steps for the user. `wardenfill save` and
**Save a login...** in the menu do the same.

**This writes to the vault that your vault client is logged in to.** For trying
it, use a test account on your server, or an invented username that you delete in
the web vault afterwards. The local test site has the pages:

```sh
python3 e2e/fixture-site/server.py       # http://localhost:8765
./target/release/wardenfill save         # then click into the page
```

- `/signup` has a username, a password and a field to repeat it.
- `/change-password` has the current, the new and the repeated password.
  `?focus=new` puts the focus into the new one.
- `/signup-cross` has the sign-up form in another host's frame. It must be
  refused.
- `/signup-steal` moves the focus after three characters.

The window says "Not encrypted" there, because the test site uses http.
`wardenfill save` prints how the run ended, and the text of the notice. The
README's commands, under "Look at the result in a terminal", show what is in the
vault.

### Saving: not run yet, needs a desktop

Nobody has done any of these steps. Most important first:

- [ ] **Not done.** After the menu and after each window, the browser's page still
  has the focus that wardenfill reads, also on a page without a focused field.
- [ ] **Not done.** Paste, Tab, Return and Escape in the window, and that Return in
  the confirm cancels. ⌘1 and ⌘2 change between making and typing the password.
- [ ] **Not done.** Lock, sleep, screen lock and user switch close the window at
  once, also with locking on sleep turned off. Try the screen lock by itself
  too, without sleep.
- [ ] **Not done.** `/signup` and `/change-password` in Orion, Safari, Chrome and
  Firefox, including the field to repeat the password. Look whether the
  browser's own password suggestion gets in the way.
- [ ] **Not done.** What the browsers report as label and content of empty password
  fields. If a browser can't tell that a field is empty, the field to repeat the
  password stays empty.
- [ ] **Not done.** The cases signup, change-password, signup-cross and signup-steal
  of `scripts/e2e-mac.sh` (section 4), and panel and panel-escape again, because
  the picker's panel now shares code with the new window.

## What isn't in this slice

- The picker opens near the top of the screen, not next to the field.
- The settings window has no paste-the-password or per-site fill method yet,
  and the hotkey is typed as text (`cmd+shift+L`).
- Start at login needs the app bundle (`scripts/bundle-app.sh`, see
  docs/release.md); signing with a Developer ID is the maintainer's step.
