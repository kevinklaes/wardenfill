# Where the checks run

This page describes the maintainer's own Forgejo server. You don't need it, or a
runner, to contribute: [CONTRIBUTING.md](../CONTRIBUTING.md) says how a pull
request gets in.

The Linux jobs run on the Forgejo account's own runners and need no setup
here. The Mac jobs come in two kinds, each with a repository variable that
holds a JSON list of runner labels:

| Variable | Value | Turns on | Runs |
|---|---|---|---|
| `WARDENFILL_MAC_RUNNER` | for example `["my-mac"]` | the job `macos` in `ci.yml` | on every pull request and push to `main` |
| `WARDENFILL_MAC_DESKTOP_RUNNER` | unset: there is no such runner yet | `mac-browsers.yml` and `runner-preflight.yml` | by hand only |

While `WARDENFILL_MAC_RUNNER` is unset, `macos` is skipped and the log of
`lint` says "Mac code not checked". A skipped job counts as green, so look at
the log of `macos` before you rely on it. Unsetting the variable turns the job
off without a commit.

While `WARDENFILL_MAC_DESKTOP_RUNNER` is unset, **Mac browsers** and **Runner
preflight** fail when someone starts them, and name the variable. The README,
"Development", lists the commands to run on a Mac in the meantime.

## The small Mac job

`macos` needs no desktop. It runs clippy, the unit and engine tests and the
release build, then starts the binary: `help` has to work, and `doctor` has to
get as far as the macOS permissions. The binary is kept as the artifact
`wardenfill-mac-arm64-unsigned`.

It doesn't check:

- fills in real browsers, hotkeys, screen lock, the app bundle and start at
  login: they need a desktop;
- the pasteboard: without a login session macOS gives the job none, and the log
  says so;
- the tests that need a Vaultwarden: they only skip there, and `tier-a` runs
  them on Linux.

What it expects from the runner:

- macOS on Apple silicon, with the Xcode command line tools, Python 3.9 or
  later, Node for the actions, and a default Rust toolchain with clippy. The
  job installs nothing and changes no shared tool. It needs no Docker, no
  Homebrew, no administrator rights and no cache service.
- `CI_TARGET_CACHE`, set by the runner in the job's environment: a folder that
  stays from one job to the next. The job builds there (`CARGO_TARGET_DIR`), so
  a later run can reuse what is already compiled. Without the variable the job
  fails and says so.
- `CARGO_BUILD_JOBS`, if the runner wants to limit the build. The job doesn't
  set it.

The job may take 30 minutes. Its last step, "Stop what this job left running",
ends any process that still works in the job's folders
(`scripts/stop-leftovers.py`).

## Mac runner with a desktop (browser fills, hotkeys, screen lock, app bundle, pasteboard)

There is none yet, so nothing in this section has run on our runners. Setting
one up is still open.

The browser checks type into real browser windows, so the Mac needs a
desktop session. A Mac mini that does nothing else is ideal: the checks
take over the keyboard focus and register ⌘⇧L while they run.

1. Make a macOS user for the runner, turn on automatic login for it, and
   set Energy > display sleep to never. Keep the Mac awake and unlocked.
2. Install the Xcode command line tools, Rust (rustup), Safari, Google
   Chrome and Firefox. Docker isn't needed: the job builds Vaultwarden
   once and keeps it.
3. Run the Forgejo runner as that user from a LaunchAgent, which runs inside
   the desktop session; a LaunchDaemon would have no screen. Give it a label
   such as `wardenfill-gui`, and run one runner per Mac.
4. Set `WARDENFILL_MAC_DESKTOP_RUNNER`, for example to
   `["self-hosted","macOS","wardenfill-gui"]`, then run the **Runner preflight** workflow
   (Actions > Runner preflight > Run workflow) while you're at the Mac's
   screen. It sets off each permission prompt (Accessibility, and control
   of each browser) and waits for your click. Run it again until it says
   "All set". macOS ties these permissions to the program that asks, so
   approve them from the runner's own run rather than from Terminal.
5. Point the three hosts of the HTTPS test site to `127.0.0.1` on that Mac.
   This needs an administrator, once:
   - `login.wardenfill.test`
   - `embed.wardenfill.test`
   - `login.wardenfill.test.lookalike.test`

   The browser job checks them first and names the one that is missing or
   points elsewhere. The names are in `e2e/fixture-site/site.json`.
6. If macOS asks again after a rebuild (an ad hoc signature changes each
   build), run the preflight again. A Developer ID signature
   (docs/release.md) keeps the grants across builds.
7. Start the checks by hand: Actions > Mac browsers > Run workflow. They belong
   before a release (docs/release.md) and after a change that only a desktop can
   prove. Two runs take turns.

The browser job makes a certificate authority for each run and trusts it for
the runner's user only, for TLS only and during the job only
(`scripts/ci-mac-ca.sh`). It is removed when the run ends, by a last step of
the job, and at the start of the next run. It can sign for the test hosts only,
its key is deleted before the site starts, and it expires after a day.

Not solved yet: macOS may ask for a password when a user's trust settings
change, and nobody answers that in a job. The job then stops after 30 seconds
and says so. How to allow it on the runner is still open. Whether Firefox
accepts the certificate authority from macOS isn't known either.

### After a cancelled run

The desktop jobs end with steps that close the browser if the job opened it,
stop the vault client's agent and Vaultwarden, and remove the test CA, the login
item and the copied app. No run has proven these steps yet. They also run after
a failure, but when a job is cancelled or runs out of time, the runner may skip
them. Then look on that Mac for:

- a Vaultwarden that still runs (port 18080; the next run refuses to start then)
  and a `bwx-agent`;
- a browser window that shows a test page;
- wardenfill in System Settings > General > Login Items.

The next run removes a test CA that was left, and the CA expires after a day.

### What runs without a person

What the desktop jobs are built to run without a person: fills in Safari,
Chrome and Firefox (including inside frames), the picker panel driven by
real key presses, the speed limit before the panel, German and Japanese
keyboards (Safari job), one-time codes, screen lock, hotkey switching, the
app bundle, start at login and the pasteboard.

What still needs a person even on your own Mac: the Touch ID prompt (needs
a finger), signing in to apps like Slack, and sleep (it would stop the
runner).
