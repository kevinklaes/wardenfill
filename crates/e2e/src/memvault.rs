//! An in-memory vault holding the fixture items, for engine acceptance tests
//! on machines without a Vaultwarden container (the macOS CI runner). It
//! behaves like the tested `bwx` versions: `list` has no URI match types and
//! no card brands, `secret` returns the real match types.

use std::cell::{Cell, RefCell};

use wardenfill_core::card::{CardIndex, CardMeta, CardSecret};
use wardenfill_core::matching::{LoginMeta, MatchType, SavedUri};
use wardenfill_core::vault::{LoginSecret, Vault, VaultError, VaultIndex, VaultStatus};
use zeroize::Zeroizing;

use crate::fixtures::{all_cards, LoginFixture, LOGINS};

pub struct MemVault {
    pub unlocked: Cell<bool>,
    /// What the next unlock prompt does.
    pub unlock_succeeds: Cell<bool>,
    pub unix_time: Cell<u64>,
    extra: RefCell<Vec<&'static LoginFixture>>,
}

impl Default for MemVault {
    fn default() -> Self {
        Self {
            unlocked: Cell::new(true),
            unlock_succeeds: Cell::new(true),
            unix_time: Cell::new(0),
            extra: RefCell::default(),
        }
    }
}

impl MemVault {
    pub fn locked() -> Self {
        let v = Self::default();
        v.unlocked.set(false);
        v
    }

    fn all(&self) -> Vec<&'static LoginFixture> {
        LOGINS
            .iter()
            .chain(self.extra.borrow().iter().copied())
            .collect()
    }

    /// Fixture ids in the in-memory vault are the fixture keys.
    pub fn id(key: &str) -> String {
        key.to_string()
    }
}

fn uris(l: &LoginFixture, with_types: bool) -> Vec<SavedUri> {
    l.uris
        .iter()
        .map(|(u, m)| SavedUri {
            uri: u.to_string(),
            match_type: if with_types {
                m.and_then(MatchType::from_api)
            } else {
                None
            },
        })
        .collect()
}

impl Vault for MemVault {
    fn status(&self) -> Result<VaultStatus, VaultError> {
        Ok(if self.unlocked.get() {
            VaultStatus::Unlocked
        } else {
            VaultStatus::Locked
        })
    }
    fn unlock(&self) -> Result<(), VaultError> {
        if self.unlock_succeeds.get() {
            self.unlocked.set(true);
            Ok(())
        } else {
            Err(VaultError::UnlockCancelled)
        }
    }
    fn lock(&self) -> Result<(), VaultError> {
        self.unlocked.set(false);
        Ok(())
    }
    fn sync(&self) -> Result<(), VaultError> {
        Ok(())
    }
    fn list(&self) -> Result<Vec<LoginMeta>, VaultError> {
        if !self.unlocked.get() {
            return Err(VaultError::Client("locked".into()));
        }
        Ok(self
            .all()
            .into_iter()
            .map(|l| LoginMeta {
                id: l.key.into(),
                name: l.name.into(),
                username: l.username.map(Into::into),
                folder: None,
                uris: uris(l, false),
                has_totp: false,
                match_types_known: false,
            })
            .collect())
    }
    fn list_all(&self) -> Result<VaultIndex, VaultError> {
        Ok(VaultIndex {
            logins: self.list()?,
            cards: CardIndex::Listed(
                all_cards()
                    .map(|c| CardMeta {
                        id: c.key.into(),
                        name: c.name.into(),
                        brand: None,
                    })
                    .collect(),
            ),
        })
    }
    fn card(&self, id: &str) -> Result<CardSecret, VaultError> {
        let c = all_cards()
            .find(|c| c.key == id)
            .ok_or(VaultError::NotFound)?;
        let secret = |v: Option<&str>| v.map(|s| Zeroizing::new(s.to_string()));
        Ok(CardSecret {
            number: secret(Some(c.number)),
            name: secret(c.cardholder),
            exp_month: secret(c.exp_month),
            exp_year: secret(c.exp_year),
            code: secret(c.code),
            zip: secret(c.zip),
            zip_ambiguous: false,
        })
    }
    fn secret(&self, id: &str) -> Result<LoginSecret, VaultError> {
        let l = self
            .all()
            .into_iter()
            .find(|l| l.key == id)
            .ok_or(VaultError::NotFound)?;
        Ok(LoginSecret {
            username: l.username.map(|s| Zeroizing::new(s.to_string())),
            password: l.password.map(|s| Zeroizing::new(s.to_string())),
            has_totp: l.totp.is_some(),
            uris: Some(uris(l, true)),
        })
    }
    fn totp(&self, id: &str) -> Result<Zeroizing<String>, VaultError> {
        let l = self
            .all()
            .into_iter()
            .find(|l| l.key == id)
            .ok_or(VaultError::NotFound)?;
        let uri = l.totp.ok_or_else(|| VaultError::Client("no totp".into()))?;
        let secret = uri
            .split("secret=")
            .nth(1)
            .unwrap_or("")
            .split('&')
            .next()
            .unwrap_or("");
        Ok(Zeroizing::new(crate::totp::code(
            secret,
            self.unix_time.get(),
        )))
    }
}
