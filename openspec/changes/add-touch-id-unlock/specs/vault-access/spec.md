## ADDED Requirements

### Requirement: Touch ID unlock setup
The system SHALL offer a setup that turns on Touch ID unlock in the vault client: unlock with the master password if the vault is locked, enroll the vault for Touch ID, and set the client's Touch ID gate to `signing` when it is `off`, keeping a stricter existing gate. It SHALL change nothing when Touch ID unlock is already on, and SHALL change nothing when the unlock is cancelled.

#### Scenario: VAULT-040 Setup from a locked vault
- **WHEN** the vault is locked, not enrolled, the gate is `off`, and the user runs the setup
- **THEN** bwx asks for the master password once, the vault is enrolled, the gate becomes `signing`, and Touch ID unlock reports as on

#### Scenario: VAULT-041 Already on
- **WHEN** the vault is enrolled and the gate is `signing`
- **THEN** the setup says Touch ID unlock is already on, and doesn't unlock or change anything

#### Scenario: VAULT-042 Stricter gate kept
- **WHEN** the gate is `all` and the vault isn't enrolled
- **THEN** the setup enrolls and leaves the gate at `all`

#### Scenario: VAULT-043 Unlock cancelled
- **WHEN** the master password prompt during setup is cancelled
- **THEN** the vault stays locked, isn't enrolled, the gate is unchanged, and the message says nothing was changed

#### Scenario: VAULT-044 Client without Touch ID
- **WHEN** the vault client is rbw, or a bwx build without Touch ID
- **THEN** the Touch ID state reads as not available with the reason, and the setup changes nothing

#### Scenario: VAULT-045 Enrolled but turned off
- **WHEN** the vault is enrolled but the gate is `off`
- **THEN** the state says Touch ID is set up but turned off in bwx, and the setup only sets the gate, without an unlock

### Requirement: Touch ID on unlock
When Touch ID unlock is on, an unlock started by the helper SHALL use the client's Touch ID prompt, and fall back to the master password dialog when Touch ID is cancelled.

#### Scenario: VAULT-046 Hotkey on a locked vault with Touch ID on
- **WHEN** Touch ID unlock is on, the vault is locked, and the user presses the fill hotkey
- **THEN** the Touch ID prompt appears, and after a fingerprint the picker opens without a master password
