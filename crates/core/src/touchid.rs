//! Touch ID unlock (spec: vault-access, change add-touch-id-unlock).
//!
//! The vault client does the Touch ID part: `bwx` keeps the vault keys
//! wrapped under a Keychain item that only a Touch ID check releases. Two
//! things have to be true before `bwx unlock` uses it, and neither is by
//! default: the vault is enrolled (`bwx touchid enroll`, once, while
//! unlocked), and bwx's `touchid_gate` setting is not `off`. This module
//! reads that state and turns it on.

use crate::vault::{Vault, VaultError, VaultStatus};

/// bwx's `touchid_gate`: when it asks for Touch ID besides unlocking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// Never; Touch ID unlock is off too.
    Off,
    /// Unlock, plus SSH key use and one-time codes.
    Signing,
    /// Unlock, plus every read of a secret.
    All,
}

impl Gate {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "off" => Some(Self::Off),
            "signing" => Some(Self::Signing),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Signing => "signing",
            Self::All => "all",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TouchIdState {
    /// The client can't do Touch ID (rbw, or bwx on another OS).
    Unsupported(String),
    Status {
        enrolled: bool,
        gate: Gate,
    },
}

impl TouchIdState {
    /// Unlock will ask for Touch ID before the master password.
    pub fn ready(&self) -> bool {
        matches!(self, Self::Status { enrolled: true, gate } if *gate != Gate::Off)
    }

    /// One line for `wardenfill doctor` and the menu.
    pub fn describe(&self) -> String {
        match self {
            Self::Unsupported(why) => format!("not available ({why})"),
            Self::Status { enrolled: true, gate: Gate::Off } => {
                "set up but turned off in bwx (touchid_gate is off). Run `wardenfill touchid` to turn it on.".into()
            }
            Self::Status { enrolled: false, .. } => {
                "off. Run `wardenfill touchid` to unlock with your fingerprint.".into()
            }
            Self::Status { gate: Gate::Signing, .. } => "on".into(),
            Self::Status { gate: Gate::All, .. } => {
                "on, and bwx asks for Touch ID on every fill (touchid_gate is all)".into()
            }
        }
    }
}

/// What `setup` did, in order, for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupStep {
    AlreadyOn,
    UnlockedWithPassword,
    Enrolled,
    GateSet(Gate),
}

impl SetupStep {
    pub fn describe(&self) -> String {
        match self {
            Self::AlreadyOn => "Touch ID unlock was already on.".into(),
            Self::UnlockedWithPassword => {
                "Unlocked the vault with your master password (needed once to set up Touch ID).".into()
            }
            Self::Enrolled => {
                "Set up Touch ID in bwx: your vault keys are now kept in the Keychain behind Touch ID.".into()
            }
            Self::GateSet(g) => format!(
                "Turned on Touch ID in bwx (touchid_gate = {}). bwx may also ask for Touch ID when an SSH key from your vault is used.",
                g.as_str()
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SetupError {
    #[error("Touch ID unlock isn't available: {0}")]
    Unsupported(String),
    #[error("The vault stayed locked, so Touch ID wasn't set up. Nothing was changed.")]
    UnlockCancelled,
    #[error("Setting up Touch ID failed: {0}")]
    Failed(String),
}

impl From<VaultError> for SetupError {
    fn from(e: VaultError) -> Self {
        match e {
            VaultError::UnlockCancelled => Self::UnlockCancelled,
            other => Self::Failed(other.to_string()),
        }
    }
}

/// Turns on Touch ID unlock: unlocks with the master password if needed,
/// enrolls, and sets `touchid_gate` to `signing` when it is `off` (an
/// existing `all` is kept). Changes nothing when it is already on.
pub fn setup(vault: &dyn Vault) -> Result<Vec<SetupStep>, SetupError> {
    let (enrolled, gate) = match vault.touch_id()? {
        TouchIdState::Unsupported(why) => return Err(SetupError::Unsupported(why)),
        s if s.ready() => return Ok(vec![SetupStep::AlreadyOn]),
        TouchIdState::Status { enrolled, gate } => (enrolled, gate),
    };
    let mut done = Vec::new();
    if !enrolled {
        if vault.status()? == VaultStatus::Locked {
            vault.unlock()?;
            done.push(SetupStep::UnlockedWithPassword);
        }
        vault.enroll_touch_id()?;
        done.push(SetupStep::Enrolled);
    }
    if gate == Gate::Off {
        vault.set_touch_id_gate(Gate::Signing)?;
        done.push(SetupStep::GateSet(Gate::Signing));
    }
    let after = vault.touch_id()?;
    if !after.ready() {
        return Err(SetupError::Failed(format!(
            "bwx still reports Touch ID as {}",
            after.describe()
        )));
    }
    Ok(done)
}
