# Proposal: add-touch-id-unlock

## Why
The first change decided "Touch ID only to unlock", and assumed `bwx` would do it on its own. It doesn't by default. In bwx-cli 2.3.1, `bwx unlock` tries Touch ID only when two things are true: the vault has been enrolled (`bwx touchid enroll`, once, while unlocked) and the `touchid_gate` setting is not `off`, which is its default. Without both, every unlock asks for the master password. People shouldn't have to find that in bwx's source.

## What Changes
- `wardenfill touchid`: turns Touch ID unlock on. It unlocks with the master password if the vault is locked (once), runs `bwx touchid enroll`, and sets `touchid_gate` to `signing` when it is `off`. An existing `all` is kept. It changes nothing when Touch ID is already on, and nothing when the unlock is cancelled.
- The menu bar shows "Touch ID unlock: on", or "Set up Touch ID unlock..." which runs the same setup.
- `wardenfill doctor` reports the Touch ID state and how to fix it.
- The vault adapter learns `touchid status`, `touchid enroll` and the gate setting. rbw, and bwx builds other than macOS, report Touch ID as not available.

## Why `signing` and not `all`
`all` makes bwx ask for Touch ID on every secret read, which means every fill. The decision was Touch ID on unlock only. `signing` turns on Touch ID unlock and otherwise asks only when an SSH key from the vault is used (bwx 2.3 also lists one-time codes under `signing`, but doesn't ask for them yet). People who want a fingerprint on every fill can set `all` in bwx; setup keeps it.

## Impact
- Changes the user's bwx settings (`touchid_gate`) and adds bwx's Touch ID Keychain item, only when they run the setup.
- bwx installed with `cargo install` and ad hoc signed keeps the wrapped keys in the login Keychain with bwx's own Touch ID check; Homebrew's signed build uses the data-protection Keychain. Both work.
- The master password is still needed after the enrolled fingerprints change, after `bwx touchid disable`, and after a new login to the server.
