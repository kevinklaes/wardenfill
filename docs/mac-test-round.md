# Checks that still need a person

These two need you at your own Mac. About 5 minutes.

Everything else in the Mac test round is automated in
`.github/workflows/mac-browsers.yml`. It is started by hand and needs a runner
with a desktop, which doesn't exist yet (docs/self-hosted-runners.md). Until
then, run those tests by hand too:
the README, "Development", lists the commands.

## 0. Build

Quit wardenfill from its menu if it's running, then in the repo folder:

```sh
git fetch && git checkout main && git pull
cargo build --release -p wardenfill
```

## 1. Touch ID unlock (VAULT-046)

```sh
./target/release/wardenfill touchid
bwx lock
./target/release/wardenfill
```

The first command asks for your master password once. Then press ⌘⇧L in a
login field. Good: a Touch ID prompt instead of the password dialog, then
the picker. The menu shows "Touch ID unlock: on".

## 2. An app (NATIVE checks)

In the Vaultwarden web vault, add the URI `macapp://com.tinyspeck.slackmacgap`
to your Slack login (or `macapp://us.zoom.xos` for Zoom). Sync from the
wardenfill menu, open the app's sign-in screen, click into the email field
and press ⌘⇧L. Good: the first time, a question names the app and who
signed it; after Allow, the login fills. The next time it doesn't ask.
