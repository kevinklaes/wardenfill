## ADDED Requirements

### Requirement: Vault access through bwx-cli
The system SHALL read vault data only through the `bwx` command-line client configured for the user's self-hosted server, and SHALL refuse to start when `bwx` is missing, not logged in, or an untested version.

#### Scenario: VAULT-001 bwx missing
- **WHEN** the helper starts and no `bwx` binary is found on the configured path
- **THEN** the menu bar shows "Vault client not found" with install steps, and the hotkey shows the same message instead of a picker

#### Scenario: VAULT-002 Untested bwx version
- **WHEN** `bwx --version` reports a major/minor version outside the tested range
- **THEN** the helper refuses to fill and names the installed and supported versions

#### Scenario: VAULT-003 Self-hosted server
- **WHEN** `bwx` is configured with the Vaultwarden `base_url` and logged in
- **THEN** the helper lists that server's login items in its index

### Requirement: Secrets stay in the vault agent
The system SHALL keep only non-secret item metadata (id, name, username, URIs with match types, folder, has-TOTP flag) in its own memory, SHALL fetch a password or TOTP code only after the user picks an item, and SHALL wipe it from memory once the fill ends.

#### Scenario: VAULT-010 Index holds no passwords
- **WHEN** the index is built from a vault containing passwords, notes and TOTP secrets
- **THEN** a memory dump of the helper process taken after indexing contains none of the fixture passwords, notes or TOTP secrets

#### Scenario: VAULT-011 Secret fetched per fill
- **WHEN** the user picks an item in the picker
- **THEN** the helper fetches that one item's secret, and no other item's secret is requested from `bwx`

#### Scenario: VAULT-012 Nothing secret on disk or in logs
- **WHEN** a full fill completes with debug logging enabled
- **THEN** no fixture username, password, TOTP code or full URL appears in the helper's logs or any file it wrote

### Requirement: Unlock and lock
The system SHALL start an unlock through `bwx` when a fill is requested while locked, continue the same fill after a successful unlock, and lock the vault on screen lock, sleep, and when the user chooses Lock.

#### Scenario: VAULT-020 Hotkey while locked
- **WHEN** the user presses the fill hotkey while the vault is locked
- **THEN** the `bwx` unlock prompt (Touch ID or password) appears, and after success the picker opens for the page the user is on at that moment

#### Scenario: VAULT-021 Unlock cancelled
- **WHEN** the user cancels the unlock prompt
- **THEN** nothing is typed and the helper shows no error beyond "Vault locked"

#### Scenario: VAULT-022 Lock on screen lock
- **WHEN** the screen locks or the Mac sleeps
- **THEN** the helper runs `bwx lock` and drops its metadata index

#### Scenario: VAULT-023 Agent lock timeout
- **WHEN** the `bwx` agent locks itself after its lock timeout
- **THEN** the next hotkey press behaves as in VAULT-020 and the stale index is not used

### Requirement: Sync
The system SHALL refresh its index after a `bwx sync`, run periodically while unlocked and on demand from the menu.

#### Scenario: VAULT-030 New item appears
- **WHEN** a login is added on the server and the user chooses Sync now
- **THEN** the new login is offered on its site without restarting the helper

#### Scenario: VAULT-031 Server unreachable
- **WHEN** the server can't be reached during sync
- **THEN** fills keep working from the last synced vault and the menu shows the time of the last successful sync
