# Design: add-touch-id-unlock

## What bwx does (2.3.1, read from its source)
- `bwx touchid enroll` needs an unlocked agent. It wraps the vault keys with a random 64-byte key and stores that key in the Keychain (`touchid.json` holds the wrapped keys and the item's label).
- On unlock, the agent tries the Keychain first, with a Touch ID prompt, but only when `touchid_gate` is not `off`. On cancel or failure it falls back to the master password dialog and says why.
- `bwx touchid status` prints `enrolled: yes|no` and `gate: off|signing|all`. Builds other than macOS have no `touchid` command, and `config set touchid_gate` accepts only `off` there.

## wardenfill
- `Vault` gains `touch_id()`, `enroll_touch_id()` and `set_touch_id_gate()`, with defaults that report "not available", so other clients need nothing.
- `touchid::setup(vault)` is plain logic over that trait: status → (unlock if locked → enroll) if not enrolled → gate to `signing` if `off` → status again, and it fails unless Touch ID is now on. Enrolling comes before the gate so a failed enroll leaves the settings as they were.
- The CLI, doctor and menu all call it; the menu re-reads the state after setup.

## Testing
- bwx's `touchid` commands don't exist on Linux, so Tier A puts a small stand-in script in front of the real bwx that answers `touchid status`, `touchid enroll` (refusing while the real vault is locked, as bwx does) and `config set touchid_gate` from a state file. Unlock, lock and everything else go to the real bwx against the real Vaultwarden. Tests cover setup from a locked vault, already on, `all` kept, unlock cancelled, enrolled but gate off, and the real rbw and bwx reporting Touch ID as not available.
- The `wardenfill touchid` and `doctor` commands are run as the real binary against the same setup.
- The Touch ID dialog itself is checked by hand on a Mac (docs/mac-testing.md).
