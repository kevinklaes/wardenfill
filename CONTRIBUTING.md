# Contributing to wardenfill

Bug reports, fixes and tests on real Macs are all welcome. Found a security
problem? Don't open an issue: [SECURITY.md](SECURITY.md) says how to report it
in private.

## Report a bug

Say which versions of macOS, the browser or app, and `bwx` or `rbw` you use, what
you did, and what the notice or the terminal said. These two commands help:

```sh
wardenfill doctor             # vault client, its version, macOS permissions
wardenfill probe              # what wardenfill sees in the focused field
```

Issues are public. Use a test page or a made-up login, and read what you paste
first: `probe` prints the full address of the page in front.

## Before a large change

Open an issue first, so that nobody writes something that can't be merged. Some
things are left out on purpose, such as a browser extension, recording
keystrokes, reading a page's password field and passkeys. The proposals in
[openspec/changes](openspec/changes) list what is out of scope and why.

## How a pull request gets in

Development happens on the maintainer's own Forgejo server, which isn't open to
others. GitHub has a copy of `main`, and it is the place for issues, pull
requests and private security reports.

A pull request on GitHub gets the quick checks: formatting, clippy and the tests
that need no server, on Linux and on a Mac. For a first pull request they wait
until the maintainer allows them. It isn't merged with GitHub's button:

1. The maintainer takes your change over to that server, where all checks run,
   with a real Vaultwarden too.
2. Once it is merged there, it reaches GitHub's `main` with the next copy. You
   stay named as the author of the commit.
3. Your pull request is then closed with a note. Closed doesn't mean rejected.

## Set up

You need Rust ([rustup](https://rustup.rs)) and Python 3.9 or later. Most of the
code builds and is tested on Linux as well as on a Mac: only `crates/macos` and
the menu bar app need macOS.

| Command | What it does | Needs |
|---|---|---|
| `make test` | unit and engine tests | any system |
| `make lint` | formatting, clippy, spec scenarios, version numbers, script tests | any system, with `openssl` |
| `make tier-a` | the vault layer against a real, throwaway Vaultwarden | Docker and `bwx` |
| `make spec` | validates the specs | Node.js 22.20 or later |
| `make e2e-mac` | fills in a real browser | a Mac, Docker and `bwx` |

`make tier-a` and `make e2e-mac` use a vault client profile of their own, not
your vault. [docs/mac-testing.md](docs/mac-testing.md) explains the Mac tests.

## What a pull request needs

1. **One topic.** Describe what it was like before, and what it is like after.
2. **`make test` and `make lint` pass.** Say which commands you ran and on what
   system.
3. **A test** that fails without your change.
4. **The spec, if behavior changes.** Every scenario in
   [openspec/changes](openspec/changes) has an ID, such as `FILL-007`, and a test
   named after it. If it can't be tested yet, give the reason in
   [e2e/pending-scenarios.txt](e2e/pending-scenarios.txt). `make lint` checks this.
5. **A bullet under "Unreleased"** in [CHANGELOG.md](CHANGELOG.md), written for
   people who use wardenfill. Leave `VERSION` alone: raising it makes a release.

If you change Mac code, green checks on Linux prove little. Run the commands in
the README under "What CI doesn't check on the Mac", or say that you couldn't.
A pull request without a Mac run is still welcome when it says so.

## Rules for the code

- **When in doubt, fill nothing** and say why. If the site, the frame, the field or
  the focus isn't certain, that is a refusal and not a guess.
- **Secrets stay out of logs, files, error texts and command lines,** and are
  wiped from memory after use. Hosts are hashed in logs.
- **Only made-up data in tests.** Use example domains and invented logins, never
  something from a real vault.
- **`crates/core` has no macOS code.** The rules live there, so that they can be
  tested anywhere.
- **Say why a new dependency is needed.** This program handles passwords, so fewer
  is better. Its license has to be compatible with the GPL, version 3.
- After editing a workflow, update `actions.lock` as the README says under
  "Development".

## License of your contribution

wardenfill is licensed under the GNU General Public License, version 3 or any later
version ([LICENSE](LICENSE)). By submitting something for inclusion you agree that
it is licensed the same way. You keep the copyright in what you wrote.
