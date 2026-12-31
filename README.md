<p align="center"><img src="docs/images/icon.png" width="128" alt=""></p>
<h1 align="center">wardenfill</h1>
<p align="center">
  <a href="CHANGELOG.md"><img alt="Version" src="https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2Fkevinklaes%2Fwardenfill%2Fmain%2FCargo.toml&amp;query=%24.workspace.package.version&amp;label=version"></a>
  <a href="https://github.com/kevinklaes/wardenfill/actions/workflows/github.yml"><img alt="Build" src="https://img.shields.io/github/actions/workflow/status/kevinklaes/wardenfill/github.yml?branch=main&amp;label=build"></a>
  <a href="https://github.com/kevinklaes/wardenfill/stargazers"><img alt="Stars" src="https://img.shields.io/github/stars/kevinklaes/wardenfill?style=flat"></a>
  <a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue"></a>
</p>
<p align="center"><a href="https://buymeacoffee.com/kevinklaes"><img src="https://cdn.buymeacoffee.com/buttons/v2/default-yellow.png" height="41" alt="Buy me a coffee"></a></p>

A macOS menu bar helper that fills logins from a Bitwarden or Vaultwarden vault, without the Bitwarden browser extension. Press a hotkey in a login field, pick the matching login, and it types it in.

- **Logins:** in the major Mac browsers (Orion, Safari, Chrome, Firefox, Brave, Edge, Arc and others) and about 30 common Mac apps.
- **Cards:** in payment forms in a browser, the same way.
- **Saving:** when you ask it to, a new login for the page in front, with a password that it makes or that you type, or a new password for a login you have.

**You need** a Mac, the vault client [`bwx`](https://crates.io/crates/bwx-cli) or `rbw`, and a Bitwarden or Vaultwarden account.

## Status: early
Try it with logins that don't matter first.

- **Tested:** the vault layer against a real Vaultwarden server, through both `bwx` and `rbw`; URL matching, page checks and the fill engine with it and in a simulated browser.
- **Partly tested:** real browsers. Orion has had the most real-world use. The checks in real browsers on a Mac haven't had a complete run yet.
- **Never run in a real browser:** filling cards ([what to check](docs/mac-testing.md#cards-not-run-yet-needs-a-desktop)) and saving logins ([what to check](docs/mac-testing.md#saving-not-run-yet-needs-a-desktop)).
- **Not checked yet in real apps:** the sign-in screens of the Mac apps. Their rules are tested with simulated apps.
- **Not tested:** accounts on bitwarden.com. Every test with a real server uses Vaultwarden.

## How it works
- Vault access goes through [`bwx`](https://crates.io/crates/bwx-cli) (or plain `rbw`), which holds the keys, does Touch ID and talks to your server. wardenfill only keeps names, usernames and URIs in memory (of a card, the name only) and fetches a password or a card when you pick it, or the entry that you are about to update.
- The page address comes from Accessibility (the web area around the focused field) and, where the browser has one, is cross-checked with its AppleScript tab URL. If they disagree, or the field is in another site's iframe, or the page isn't https (localhost and allowlisted hosts excepted), nothing is filled.
- In native apps, logins match by app URI (`macapp://<bundle id>`, or the `iosapp://` form Bitwarden's iPhone app saves). Before the first fill into a browser or app, wardenfill asks once and remembers who signed it; a different or missing signature later is refused.
- Logins match by Bitwarden's URI rules (base domain via the Public Suffix List, host, starts with, exact, regex, never).
- Values are typed as Unicode key events, with a focus check before every 8 characters; typing stops if focus moves.

## Cards
Press the hotkey in the first card field of a payment form in a browser and pick a card. wardenfill types that field, then goes on through the card fields that follow it: number, name, expiry, security code and ZIP, whichever the form has. It stops at any other text field and never presses Return. A page that submits by itself when its last field is full still does that, as it would for a person typing. One notice says what was filled and what is left to do by hand.

- **If it stops halfway,** press the hotkey in the next card field. For 2 minutes after the pick, on the same site, it goes on without asking for the card again.
- **Frames of a payment company:** many shops show the card fields in another company's frame. For a card, wardenfill asks first and names both hosts, once per pick; there is no "always allow". A login is never filled in such a frame.
- **Secure pages only:** page and frame must be https (or on this Mac). `http_allowlist` counts for logins only.
- **ZIP:** Bitwarden's cards have none. To have it filled, add a custom field named `ZIP` (or `ZIP code`, `Postal code`, `Postcode`) to the card entry. A shipping ZIP is left alone.
- **A field it doesn't recognise:** click into it and choose **Fill a card field** in the menu bar menu, then what the field is for. A field that says only "Expiry date" or "Security code" can need this.
- **By hand:** dropdowns, such as the expiry month in some forms.

## Save a login
wardenfill saves a login only when you ask for it: choose **Save a login...** in the menu bar menu, or run `wardenfill save` in a terminal, which gives you 5 seconds to click into the page. It works for web pages in the supported browsers, not in native apps, and only where a login could be filled too: on an https page, on this Mac or on a host in `http_allowlist`, and never in another site's frame.

Nobody has tried this in a real browser yet. Try it with an account that doesn't matter first.

### Sign up with a password that wardenfill makes
1. Fill in the rest of the form, then click into its password field.
2. Choose **Save a login...** in the menu. wardenfill's own window opens and names the site.
3. Enter the username that you gave the site. wardenfill doesn't read it from the page. Leave **Generate a password** selected. It makes 20 characters with symbols; if the site has other rules, change the length (8 to 64) or turn the symbols off.
4. Press **Continue**. A confirm names the site and the username. Check both, then choose **Save**. Return and Escape cancel.
5. wardenfill saves the login, reads it back from the vault, and only then types the password into the field. If the next field is an empty password field, as for "Repeat password", it types it there too.
6. Send the form yourself. wardenfill doesn't press Return.

### Save a login that you typed yourself
1. Stay on the site after you signed in, and click on the page once.
2. Choose **Save a login...**, enter the username, choose **Type the password**, and type or paste it into wardenfill's window. The window stays open for up to 5 minutes, also while you get the password from another app.
3. Press **Continue**, check the confirm and choose **Save**. Nothing is typed into the page.

### Change a saved password
1. On the site's page for this, **fill the current password first**, with the hotkey. After the update the hotkey fills the new one.
2. Click into the field for the new password and choose **Save a login...**. Enter the username as it is saved, or choose it from the list.
3. The confirm names the entry in your vault. Choose **Update**, and the entry gets the new password; the old one stays in its history. **Save as a new login** leaves the entry alone.
4. Send the form yourself.

If several saved logins match, you choose which one is meant. If the login has this password already, wardenfill says so and changes nothing.

### What the confirm shows, and what is saved
- **Nothing is saved without the confirm.** It names the site's host and the username, and says whether a new login is saved or which entry gets a new password. It never shows a password. Right before saving, wardenfill looks at the page and the vault again, and saves nothing if either changed.
- **A new login** gets the site's host as its name, the username, the password, and the site's address without anything after the host: `https://shop.example.com`, not `https://shop.example.com/join?token=...`. It has no folder and no notes.
- **"Saved" and "Updated"** appear only after wardenfill read the entry back. If the notice says that a login may have been saved, look into the vault before you try again.
- **If the site rejects the password,** the vault has it already. Save another one the same way, which updates the login. The one from before an update is in the entry's history.

### When an update becomes a new login
wardenfill changes an entry only if it can tell that the vault client won't damage it. If it can't, it leaves the entry as it is. The confirm then says why and offers a new login instead, named `shop.example.com (new password)`.

**Expect this often if you use Bitwarden's own apps, browser extension or web vault.** They can give an entry an encryption key of its own if the server reports version 2024.2.0 or later, as Vaultwarden 1.38.0 does. The vault client would drop that key, and then nobody could read the entry's name, username and other fields any more. How many of your entries have such a key depends on the apps that saved them; nobody has counted. A login that wardenfill saved has none, but can get one when such an app changes it.

It also happens for an entry that asks for the master password again, belongs to an organization, or has notes with a line that starts with `#` or a blank line at the start or end.

You then have two logins for the site, and the picker shows both. Sign in with the new one to see that it works. Then, in the web vault, do one of these:

- **Keep the old entry:** put the new password into it and delete the new login. Choose this if the old entry has notes, a one-time code, a passkey or custom fields, because the new login has none of them.
- **Delete the old entry,** if there is nothing else in it that you need.

### What an update can lose
- A **passkey** in the entry, and its own **"autofill on page load"** setting, are removed. wardenfill can't see whether there are any, so the confirm always warns. If the entry has a passkey, choose **Save as a new login**.
- An archived entry comes back out of the archive.
- A change that another device makes to the entry in the last second before the update is overwritten, and nothing tells you.

This and the part about encryption keys were read in the source of `bwx-cli` 2.3.1, `rbw` 1.15.0 and Vaultwarden 1.38.0. The tests SAVE-110 to SAVE-115 check it in CI with the real programs, except for the version number, organizations, the archive and that last second. The [design](openspec/changes/save-logins/design.md) has the details.

### Why nothing appears after you sign in
Password managers with a browser extension offer to save a login right after you used it. wardenfill can't: a password field doesn't tell other programs what is in it. It would have to be a browser extension or record your keystrokes, and it does neither, on purpose. So it doesn't notice a sign-in, and you start saving yourself.

Passwords and notes never go on the vault client's command line. The username, the entry's name and the site's address do, so other programs on this Mac can see those for a moment.

### Look at the result in a terminal
The first line gets the current vault from the server. The second prints the entry, and the third the passwords it had before, newest first. For a new login, the entry's name is the site's host. **They print passwords,** and the second also notes and other secrets of the entry, so mind who can see the screen.

<!-- save_116: start. A test runs the commands up to the end marker as they are written here. -->
```sh
bwx sync
bwx get --full shop.example.com alice@example.com
bwx history shop.example.com alice@example.com
```
<!-- save_116: end -->

With `rbw`, write `rbw` instead of `bwx`. Put a name with spaces in quotes, such as `"shop.example.com (new password)"`.

## Try it
See [docs/mac-testing.md](docs/mac-testing.md). Short version:

```sh
scripts/orion-check.sh                  # what Orion exposes, no build
cargo build --release -p wardenfill
./target/release/wardenfill doctor
./target/release/wardenfill touchid     # unlock with your fingerprint from now on
./target/release/wardenfill             # menu bar app, ⌘⇧L to fill
```

To run it as an app that can start at login, see [docs/release.md](docs/release.md).

## Install a version
There is no ready-made Mac app to download, and no version is released yet. Until there is one, leave out the `git checkout` line and build `main`. How releases will get to GitHub is still open.

You need a Mac with the Xcode command line tools, Rust ([rustup](https://rustup.rs)), and `bwx` set up as in [docs/mac-testing.md](docs/mac-testing.md).

```sh
git clone <address of this repository>
cd wardenfill
git checkout vX.Y.Z                     # the version you want
scripts/install-app.sh                  # builds, signs, puts it in /Applications and opens it
```

Run the last line again to update. [docs/release.md](docs/release.md) covers the permission it asks for, start at login, and signing.

## Development
- `make test`: unit and engine acceptance tests (any OS, no server).
- `make tier-a`: acceptance tests against a Vaultwarden container through the real `bwx`/`rbw` (Docker needed).
- `make e2e-mac`: real-browser tests on a Mac (Orion by default; `WARDENFILL_E2E_BROWSER=Safari` and so on).
- `make lint`: fmt, clippy, the check that every spec scenario has a test or a listed reason, the check that all version numbers agree, and the tests of the scripts.
- `make spec`: validates the specs with OpenSpec (needs Node.js 22.20 or later).

The browser tests use a local test site. To look at its pages over HTTPS, start it by hand (needs `openssl`):

```sh
python3 e2e/fixture-site/server.py --https --info site-info.json
```

It serves on loopback only, for the hosts in [e2e/fixture-site/site.json](e2e/fixture-site/site.json), with a certificate authority (CA) made for that run. `site-info.json` has the addresses and the path of the CA's certificate, for example for `curl --cacert`. The hosts don't resolve, so point the client to 127.0.0.1 (`curl --resolve`). Ctrl-C stops the site and deletes the certificates and `site-info.json`; nothing is left.

GitHub runs `github.yml`: formatting, clippy, the script tests and the tests that need no server, on Linux and on a Mac. The full checks run on the maintainer's own Forgejo server ([CONTRIBUTING.md](CONTRIBUTING.md) says what that means for a pull request):

- `ci.yml`: what `make lint` runs, then all Linux tests, with Tier A against a real, throwaway Vaultwarden through both `bwx` and `rbw`. A skipped test fails the job.
- `ci.yml`, job `macos`: clippy, the unit and engine tests, the release build and a short start of the binary on a Mac. The binary is kept as an artifact.
- `checks.yml`: workflow security (zizmor), `actions.lock`, `VERSION` with the changelog, and the specs.

After editing a workflow, run `gh actions-lock --no-interactive --no-narrow` and commit `.github/workflows/actions.lock` with it.

### What CI doesn't check on the Mac
The job `macos` has no desktop, so green checks say nothing about Accessibility, typing, the picker, the menu bar, the pasteboard or the app bundle. Those checks are in `mac-browsers.yml`, which is started by hand and needs a Mac runner with a desktop; there is none yet. If `macos` was skipped, Mac code wasn't checked at all, and the `lint` job's log says "Mac code not checked". If you change Mac code, run these on a Mac:

```sh
cargo clippy --workspace --all-targets --locked -- -D warnings
make test
cargo test -p wardenfill-macos --test pasteboard -- --include-ignored --test-threads=1
make e2e-mac                            # Orion; needs Docker
WARDENFILL_E2E_BROWSER=Safari make e2e-mac
WARDENFILL_E2E_BROWSER="Google Chrome" make e2e-mac
WARDENFILL_E2E_BROWSER=Firefox make e2e-mac
scripts/bundle-app.sh
```

[docs/mac-testing.md](docs/mac-testing.md) explains the browser tests, and [docs/self-hosted-runners.md](docs/self-hosted-runners.md) what the two kinds of Mac runner need. Run these checks before a release too ([docs/release.md](docs/release.md)).

Crates: `core` (matching, context rules, fill engine; no OS deps), `vault` (bwx/rbw adapter), `macos` (Accessibility, AppleScript, key events, pasteboard, picker, window for saving), `app` (the `wardenfill` binary), `e2e` (test harness: Vaultwarden seeding, client profiles, simulated browser).

## Releases
This is how the maintainer releases, on their own server. How releases get to GitHub is still open.

Each pull request adds a bullet under "Unreleased" in [CHANGELOG.md](CHANGELOG.md).

To release, open a pull request that:

1. sets the new version in `VERSION`, in `Cargo.toml` (`[workspace.package]`) and, by running `cargo update --workspace`, in `Cargo.lock`;
2. moves the bullets from "Unreleased" into a section named after the version, such as `## 0.2.0`.

`python3 scripts/check-version.py` shows whether the version numbers agree. When the pull request is merged, the Release workflow sees that `VERSION` went up, and makes the tag `vX.Y.Z` and a release with that section as its text. A merge that leaves `VERSION` alone releases nothing.

The first version, 0.1.0, is released by hand, because `VERSION` already says 0.1.0:

1. Merge a pull request with the label `no-changelog` that moves the bullets into `## 0.1.0` and deletes "Not released yet." there.
2. Start the Release workflow on `main` from the repository's Actions page.

If a release fails, run it again or start it by hand on `main`. It never moves an existing tag.

## Specs
What wardenfill does is written down as [OpenSpec](https://openspec.dev) specs. A pull request that changes behaviour changes the spec too. `make spec` validates them, and `python3 scripts/check-scenarios.py` checks that every scenario has a test or a reason in [e2e/pending-scenarios.txt](e2e/pending-scenarios.txt).

All changes are still open, because each has tasks that need a Mac or a person, so there is no `openspec/specs/` yet.

- macOS CI and start at login: [openspec/changes/add-mac-ci-and-login-item](openspec/changes/add-mac-ci-and-login-item)
- Picker panel and settings window: [openspec/changes/add-native-picker](openspec/changes/add-native-picker)
- Touch ID unlock setup: [openspec/changes/add-touch-id-unlock](openspec/changes/add-touch-id-unlock)
- Second change (more browsers and native apps): [openspec/changes/add-more-browsers-and-apps](openspec/changes/add-more-browsers-and-apps)
- Filling credit cards: [openspec/changes/fill-credit-cards](openspec/changes/fill-credit-cards)
- Saving logins: [openspec/changes/save-logins](openspec/changes/save-logins)
- Project context: [openspec/project.md](openspec/project.md)
- Change proposal: [openspec/changes/add-orion-autofill-helper/proposal.md](openspec/changes/add-orion-autofill-helper/proposal.md)
- Design and decisions: [openspec/changes/add-orion-autofill-helper/design.md](openspec/changes/add-orion-autofill-helper/design.md)
- Specs: [openspec/changes/add-orion-autofill-helper/specs](openspec/changes/add-orion-autofill-helper/specs)
- Tasks: [openspec/changes/add-orion-autofill-helper/tasks.md](openspec/changes/add-orion-autofill-helper/tasks.md)

## License
Copyright (c) 2026 The wardenfill contributors

wardenfill is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.

It is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See [LICENSE](LICENSE) for the details.
