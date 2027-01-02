# Changelog

Each pull request adds a bullet under "Unreleased". A release moves those
bullets into a section named after the new version, which becomes the text of
the release.

## Unreleased

- Pull requests are checked on the project's own Forgejo runners, including the
  vault tests against a real Vaultwarden with both `bwx` and `rbw`. Raising
  `VERSION` on `main` now makes a release, and Renovate keeps dependencies up
  to date.
- The test site can also run over HTTPS on `*.wardenfill.test`, with a
  certificate authority made for each run, and has a lookalike host. It is
  tested on Linux. The Mac browser checks are set up to use it in CI, but no
  browser has run them over HTTPS yet.
- Pull requests have a job that compiles and tests the Mac code on a Mac and
  keeps the unsigned binary for download. The checks that need a desktop
  (browsers, app bundle, start at login, pasteboard) are started by hand and
  wait for a Mac runner with a desktop.
- The app has an icon.
- `scripts/install-app.sh` builds, installs and updates the app. It signs with a
  certificate made for that Mac, so the Accessibility permission stays from
  one build to the next.
- The first press of the hotkey after a browser starts works: wardenfill waits
  up to 1.5 seconds for the page to show its login field.
- When macOS keeps a page from wardenfill, the notice says so and names the
  right settings page, which is a new one from macOS 27.3.
- The app sends its own notifications, so a click on one no longer opens Script
  Editor. macOS asks once whether to allow them.
- **Minor:** wardenfill fills credit cards into payment forms in browsers. Press
  the hotkey in the first card field and pick a card: it fills that field and
  the card fields after it (number, name, expiry, security code, ZIP). "Fill a
  card field" in the menu is for fields it doesn't recognise. The ZIP comes from
  a custom field named `ZIP` in the card entry. A field called "Card number" on
  a login page now lists cards instead of logins. Return is never pressed, but
  a page that submits by itself when its last field is full still does. No real
  browser has run this yet. After installing, check that:
  - a card is typed only in the card fields that follow the one with the focus;
  - a frame of another company always asks before a card goes in;
  - a login is still refused in such a frame.
- **Minor:** wardenfill saves logins from pages in browsers. "Save a login..." in
  the menu, or `wardenfill save` in a terminal, asks for the username and either
  makes a password, saves it and types it into the page, or takes one that you
  type into its own window. A login that is already saved for the site gets the
  new password, and the old one stays in its history. An entry that the vault
  client could damage isn't changed: a new login is saved next to it. Nothing
  offers to save by itself. The README has the steps. Nobody has tried it in a
  real browser yet. After installing, check that:
  - the confirm names the right site and username;
  - an update keeps the rest of the entry, and the old password is in its
    history;
  - nothing is saved after Cancel.
- Two expiry fields that share a label such as "Expiry (month / year)" and have
  the placeholders `MM` and `YY` now get the month and the year. Before, the
  first one got the whole date. After installing, check that a split expiry gets
  month and year, and that a single `MM/YY` field still gets the whole date.
- The README says at the start what wardenfill is, what you need and what hasn't
  been tested, and the contributing guide explains how a pull request on GitHub
  gets in.
- The quick build on GitHub can also be started by hand.
- The code passes the linter of Rust 1.101.
- The repository has a security policy (`SECURITY.md`), which says how to report a
  problem in private, and a contributing guide (`CONTRIBUTING.md`).
- wardenfill is licensed under the GNU General Public License, version 3 or any
  later version. The text is in `LICENSE`.
- GitHub shows the state of a quick build for Linux and macOS, and the README has
  labels for version, build, stars and license.
- ⌘A, ⌘C, ⌘X and ⌘V work in the picker's search box and in the fields of the
  settings window. ⌘A and typing starts a new search.
- The tests use newer cryptography and HTTP libraries, which closes a security
  alert about `rsa`. The app itself is unchanged. Running the tests needs Rust
  1.89 or later, and CI uses one fixed Rust version.
- wardenfill uses newer versions of the libraries that supply random numbers,
  hash hosts in the log and draw the menu bar item, and a newer list of shared
  domains. There is nothing new to see: passwords are made the same way, and a
  few small hosting domains are sorted differently. Building it, tests included,
  now needs Rust 1.92 or later.

## 0.1.0

Not released yet.

- Menu bar app for macOS that fills logins from a Bitwarden or Vaultwarden
  vault with a hotkey, through the `bwx` or `rbw` command-line client.
- Fills in the major Mac browsers and in about 30 native apps, and refuses when
  the page, the frame or the app's signature isn't the expected one.
- Picker panel, settings window, Touch ID unlock setup and start at login.
