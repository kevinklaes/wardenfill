# Security policy

wardenfill reads passwords and card details from your vault and types them
into other programs. A mistake here can hand a secret to the wrong site, so
please report anything that looks wrong, even if you aren't sure.

## Report a problem in private

Don't open a public issue or pull request for a security problem.

On GitHub, open the repository's **Security** tab and choose **Report a
vulnerability**. Only the maintainers can read the report. If the button isn't
there, open an issue that says only that you want to report a security problem,
with no details, and a maintainer will arrange a private way.

Please include:

- the commit or version of wardenfill, and the versions of macOS, the browser
  or app, and `bwx` or `rbw`;
- what you did, what happened, and what should have happened;
- a page or steps that show it, if you have them.

Use a test account and made-up logins. Never send a real password, card number,
one-time code or vault file, and look through what you paste: `wardenfill probe`
prints the full address of the page in front, which can contain tokens.

This is a small volunteer project. There is no bounty and no fixed response
time. Please give the maintainers a fair chance to fix the problem before you
publish it.

## Which versions get fixes

Fixes go to `main` and into the next release. Older releases don't get them.
There is no release yet, so today that means `main`.

## What counts

Report it here if wardenfill:

- fills a login, code or card into the wrong site, frame, app or field, or keeps
  typing after the focus moved;
- fills or saves without a confirm that it should have asked for;
- accepts a program whose signature isn't the one you allowed;
- leaves a password, one-time code, card detail or note in a log, a file, a
  notification or a command line, or on the clipboard for longer than it says;
- leaves the vault unlocked when it says that it locks it;
- damages or overwrites a vault entry.

Problems in other projects belong to them: the vault clients
([`bwx-cli`](https://github.com/drewcarlson/bwx-cli),
[`rbw`](https://github.com/doy/rbw)), Bitwarden, Vaultwarden, and the browsers.
If you can't tell whose problem it is, report it here.

## What wardenfill doesn't protect against

These are known limits, not vulnerabilities:

- **Programs that already run under your account.** They can use the same vault
  client, change wardenfill's settings and its list of allowed signers, and sign
  with the certificate that `scripts/signing-cert.sh` makes.
- **A compromised browser, browser extension or site.** wardenfill checks which
  site a field belongs to. What the right site does with a password is up to it.
- **Hosts that you put in `http_allowlist`.** Logins for them travel without
  encryption.
- **Names on the command line.** While a login is saved, other programs on the
  Mac can see its username, entry name and site address for a moment. Passwords
  and notes are never there.

wardenfill is at an early stage. Its rules are tested against a simulated browser
and a real Vaultwarden, but the checks in real browsers on a Mac haven't had a
complete run yet, and filling cards and saving logins have had none. Try it with
logins that don't matter first.
