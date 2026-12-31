//! What the engine needs from the vault. Implemented by `wardenfill-vault`
//! over the `bwx` or `rbw` command-line client.

use zeroize::Zeroizing;

use crate::card::{CardIndex, CardSecret};
use crate::matching::{LoginMeta, SavedUri};
use crate::touchid::{Gate, TouchIdState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultStatus {
    Locked,
    Unlocked,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VaultError {
    #[error("Vault client not found at {path}. Install bwx-cli (see docs/mac-testing.md) and log in to your server.")]
    ClientMissing { path: String },
    #[error("Vault client {found} is not a tested version (supported: {supported}).")]
    UnsupportedVersion { found: String, supported: String },
    #[error("Vault client is not set up: {0}")]
    NotConfigured(String),
    #[error("Vault locked")]
    UnlockCancelled,
    #[error("Item not found")]
    NotFound,
    #[error("{client} can't list or read card entries")]
    CardsUnsupported { client: String },
    #[error("Vault client failed: {0}")]
    Client(String),
    /// Adding or changing a login failed. A fixed text, because the client's
    /// own could quote what it was given. The server may have saved it all
    /// the same, so look before saying anything about the vault.
    #[error("The vault client couldn't save the login")]
    WriteFailed,
}

/// What an implementation without cards calls itself in messages.
const UNNAMED_CLIENT: &str = "This vault client";

fn cannot_save() -> VaultError {
    VaultError::Client("this vault client can't save logins".into())
}

/// Metadata of the logins and cards in the vault. No secrets.
#[derive(Debug, Clone)]
pub struct VaultIndex {
    pub logins: Vec<LoginMeta>,
    pub cards: CardIndex,
}

/// The secret parts of one login, wiped on drop.
#[derive(Default)]
pub struct LoginSecret {
    pub username: Option<Zeroizing<String>>,
    pub password: Option<Zeroizing<String>>,
    /// The item has a TOTP secret (the secret itself is never returned).
    pub has_totp: bool,
    /// The item's URIs with their real match types, when the client only
    /// reports them together with the secret (see `LoginMeta::match_types_known`).
    pub uris: Option<Vec<SavedUri>>,
}

impl std::fmt::Debug for LoginSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LoginSecret(<redacted>)")
    }
}

/// One login with everything that the client shows of it, to compare it before
/// and after a change. Wiped on drop.
#[derive(PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub folder: Option<String>,
    pub username: Option<Zeroizing<String>>,
    /// An empty password isn't the same as none: a change puts it into the
    /// history.
    pub password: Option<Zeroizing<String>>,
    /// The secret of the one-time codes.
    pub totp: Option<Zeroizing<String>>,
    /// With their real match types.
    pub uris: Vec<SavedUri>,
    /// Never empty: the clients make no notes out of empty ones.
    pub notes: Option<Zeroizing<String>>,
    pub fields: Vec<EntryField>,
    /// The newest first.
    pub history: Vec<OldPassword>,
}

/// A custom field.
#[derive(PartialEq, Eq)]
pub struct EntryField {
    pub name: Option<Zeroizing<String>>,
    pub value: Option<Zeroizing<String>>,
    /// The client's word for it: `text`, `hidden`, `boolean` or `linked`.
    pub kind: Option<String>,
}

#[derive(PartialEq, Eq)]
pub struct OldPassword {
    /// As the server wrote it.
    pub last_used: String,
    pub password: Zeroizing<String>,
}

impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Entry(<redacted>)")
    }
}

/// A login to add.
#[derive(PartialEq, Eq)]
pub struct NewEntry {
    pub name: String,
    pub username: Option<String>,
    pub password: Zeroizing<String>,
    /// The address to save (`PageUrl::origin`).
    pub origin: String,
}

impl std::fmt::Debug for NewEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NewEntry(<redacted>)")
    }
}

/// Why the password of an entry can't be changed without a possible loss.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditBlock {
    /// It has an encryption key of its own, which the client would drop.
    OwnKey,
    /// It asks for the master password again. Reported before any other
    /// block, because such an entry must not be read either.
    AsksPassword,
    Organization,
    /// This client is known to lose data in a change.
    Client,
    /// Nothing proves that it is safe.
    Unknown,
}

pub trait Vault {
    fn status(&self) -> Result<VaultStatus, VaultError>;
    /// Starts the client's own unlock (Touch ID or password dialog) and
    /// waits for it. Returns `UnlockCancelled` when the user cancels.
    fn unlock(&self) -> Result<(), VaultError>;
    fn lock(&self) -> Result<(), VaultError>;
    fn sync(&self) -> Result<(), VaultError>;
    /// Metadata of every login item. No secrets.
    fn list(&self) -> Result<Vec<LoginMeta>, VaultError>;
    /// Metadata of every login and card, from one call of the client.
    fn list_all(&self) -> Result<VaultIndex, VaultError> {
        Ok(VaultIndex {
            logins: self.list()?,
            cards: CardIndex::Unsupported {
                client: UNNAMED_CLIENT.into(),
            },
        })
    }
    /// The data of one card.
    fn card(&self, _id: &str) -> Result<CardSecret, VaultError> {
        Err(VaultError::CardsUnsupported {
            client: UNNAMED_CLIENT.into(),
        })
    }
    /// Username and password of one item.
    fn secret(&self, id: &str) -> Result<LoginSecret, VaultError>;
    /// Current TOTP code of one item.
    fn totp(&self, id: &str) -> Result<Zeroizing<String>, VaultError>;

    /// Why this entry can't be edited, as of the last `sync`. `None` only if
    /// it is known to be safe.
    fn edit_block(&self, _id: &str) -> Option<EditBlock> {
        Some(EditBlock::Unknown)
    }
    /// Everything about one login. Never for an entry with
    /// `EditBlock::AsksPassword`: the client would open its password dialog.
    fn entry(&self, _id: &str) -> Result<Entry, VaultError> {
        Err(cannot_save())
    }
    /// Adds a login. It is tried once, also when it fails.
    fn add_login(&self, _entry: &NewEntry) -> Result<(), VaultError> {
        Err(cannot_save())
    }
    /// Changes the password of a login. The client replaces the notes too, so
    /// they have to be given as they are (`Entry::notes`). It is tried once,
    /// also when it fails.
    fn set_password(
        &self,
        _id: &str,
        _password: &str,
        _notes: Option<&str>,
    ) -> Result<(), VaultError> {
        Err(cannot_save())
    }

    /// Whether unlock can use Touch ID (see `touchid`).
    fn touch_id(&self) -> Result<TouchIdState, VaultError> {
        Ok(TouchIdState::Unsupported(
            "this vault client has no Touch ID".into(),
        ))
    }
    /// Wraps the unlocked vault's keys under Touch ID (`bwx touchid enroll`).
    fn enroll_touch_id(&self) -> Result<(), VaultError> {
        Err(VaultError::Client(
            "this vault client has no Touch ID".into(),
        ))
    }
    /// Sets when the client asks for Touch ID (`touchid_gate`).
    fn set_touch_id_gate(&self, _gate: Gate) -> Result<(), VaultError> {
        Err(VaultError::Client(
            "this vault client has no Touch ID".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A vault from before cards: only the required methods.
    struct LoginsOnly;

    impl Vault for LoginsOnly {
        fn status(&self) -> Result<VaultStatus, VaultError> {
            Ok(VaultStatus::Unlocked)
        }
        fn unlock(&self) -> Result<(), VaultError> {
            Ok(())
        }
        fn lock(&self) -> Result<(), VaultError> {
            Ok(())
        }
        fn sync(&self) -> Result<(), VaultError> {
            Ok(())
        }
        fn list(&self) -> Result<Vec<LoginMeta>, VaultError> {
            Ok(vec![LoginMeta {
                id: "1".into(),
                name: "Shop".into(),
                username: None,
                folder: None,
                uris: Vec::new(),
                has_totp: false,
                match_types_known: true,
            }])
        }
        fn secret(&self, _: &str) -> Result<LoginSecret, VaultError> {
            Err(VaultError::NotFound)
        }
        fn totp(&self, _: &str) -> Result<Zeroizing<String>, VaultError> {
            Err(VaultError::NotFound)
        }
    }

    #[test]
    fn card_111_a_vault_without_cards_keeps_its_logins_and_says_so() {
        let index = LoginsOnly.list_all().unwrap();
        assert_eq!(index.logins.len(), 1);
        assert!(matches!(index.cards, CardIndex::Unsupported { .. }));
        assert!(matches!(
            LoginsOnly.card("1"),
            Err(VaultError::CardsUnsupported { .. })
        ));
    }

    #[test]
    fn a_vault_that_only_reads_can_save_nothing() {
        let new = NewEntry {
            name: "shop.example.com".into(),
            username: None,
            password: Zeroizing::new("wfsecret-new".into()),
            origin: "https://shop.example.com".into(),
        };
        assert_eq!(LoginsOnly.edit_block("1"), Some(EditBlock::Unknown));
        for refused in [
            LoginsOnly.entry("1").map(drop),
            LoginsOnly.add_login(&new),
            LoginsOnly.set_password("1", "wfsecret-new", None),
        ] {
            let text = refused.unwrap_err().to_string();
            assert!(text.contains("can't save logins"), "{text}");
            assert!(!text.contains("wfsecret"), "{text}");
        }
        assert!(!format!("{new:?}").contains("wfsecret"));
    }

    fn entry() -> Entry {
        let secret = |s: &str| Zeroizing::new(format!("wfsecret-{s}"));
        Entry {
            id: "1".into(),
            name: "Shop".into(),
            folder: Some("Home".into()),
            username: Some(secret("username")),
            password: Some(secret("password")),
            totp: Some(secret("totp")),
            uris: vec![SavedUri {
                uri: "https://shop.example.com".into(),
                match_type: None,
            }],
            notes: Some(secret("notes")),
            fields: vec![EntryField {
                name: Some(secret("field")),
                value: Some(secret("value")),
                kind: Some("hidden".into()),
            }],
            history: vec![OldPassword {
                last_used: "2026-01-02T03:04:05Z".into(),
                password: secret("old"),
            }],
        }
    }

    #[test]
    fn entries_differ_when_any_part_differs() {
        assert_eq!(entry(), entry());
        assert!(!format!("{:?}", entry()).contains("wfsecret"));
        let changes: [fn(&mut Entry); 10] = [
            |e| e.id.push('x'),
            |e| e.name.push('x'),
            |e| e.folder = None,
            |e| e.username = None,
            |e| e.password = None,
            |e| e.totp = None,
            |e| e.uris[0].match_type = Some(crate::matching::MatchType::Host),
            |e| e.notes = None,
            |e| e.fields[0].kind = None,
            |e| e.history.clear(),
        ];
        for change in changes {
            let mut other = entry();
            change(&mut other);
            assert!(other != entry());
        }
    }
}
