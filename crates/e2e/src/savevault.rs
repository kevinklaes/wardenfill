//! An in-memory vault that can be written to, for the tests of saving a login.
//! It is made of a server and the client's copy of it, as with the tested
//! clients: reading uses the copy, `sync` fetches it, a write goes to the
//! server and fetches it again. It can fail in every way that a client can,
//! and it counts what a real client would have asked the user.

use std::cell::{Cell, RefCell};

use wardenfill_core::matching::{LoginMeta, MatchType, SavedUri};
use wardenfill_core::save::notes_survive_edit;
use wardenfill_core::vault::{
    EditBlock, Entry, EntryField, LoginSecret, NewEntry, OldPassword, Vault, VaultError,
    VaultStatus,
};
use zeroize::Zeroizing;

/// One login on the server. Its values are invented and may be printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub id: String,
    pub name: String,
    pub folder: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub totp: Option<String>,
    pub uris: Vec<(String, Option<MatchType>)>,
    pub notes: Option<String>,
    /// Name, value and type.
    pub fields: Vec<(String, String, String)>,
    /// Date and password, the newest first.
    pub history: Vec<(String, String)>,
    pub block: Option<EditBlock>,
    /// The client can't read it, or it isn't a login.
    pub unreadable: bool,
}

impl Stored {
    pub fn new(id: &str, uri: &str, username: Option<&str>, password: &str) -> Self {
        Self {
            id: id.into(),
            name: format!("Entry {id}"),
            folder: None,
            username: username.map(Into::into),
            password: Some(password.into()),
            totp: None,
            uris: vec![(uri.into(), None)],
            notes: None,
            fields: Vec::new(),
            history: Vec::new(),
            block: None,
            unreadable: false,
        }
    }

    /// With something in every part that a change could lose.
    pub fn full(id: &str, uri: &str, username: &str, password: &str) -> Self {
        Self {
            folder: Some("Shops".into()),
            totp: Some("wfsecret-totp".into()),
            uris: vec![
                (uri.into(), Some(MatchType::Host)),
                ("https://other.example.net".into(), Some(MatchType::Exact)),
            ],
            notes: Some("wfnote-first line\n\nwfnote-last line".into()),
            fields: vec![("PIN".into(), "wfsecret-field".into(), "hidden".into())],
            history: vec![("2026-01-02".into(), "wfsecret-older".into())],
            ..Self::new(id, uri, Some(username), password)
        }
    }

    pub fn blocked(mut self, block: EditBlock) -> Self {
        self.block = Some(block);
        self
    }

    pub fn matching(mut self, match_type: MatchType) -> Self {
        self.uris[0].1 = Some(match_type);
        self
    }

    pub fn with_notes(mut self, notes: &str) -> Self {
        self.notes = Some(notes.into());
        self
    }

    fn saved_uris(&self, with_types: bool) -> Vec<SavedUri> {
        self.uris
            .iter()
            .map(|(uri, match_type)| SavedUri {
                uri: uri.clone(),
                match_type: match_type.filter(|_| with_types),
            })
            .collect()
    }

    fn entry(&self) -> Entry {
        let secret = |s: &String| Zeroizing::new(s.clone());
        Entry {
            id: self.id.clone(),
            name: self.name.clone(),
            folder: self.folder.clone(),
            username: self.username.as_ref().map(secret),
            password: self.password.as_ref().map(secret),
            totp: self.totp.as_ref().map(secret),
            uris: self.saved_uris(true),
            notes: self.notes.as_ref().map(secret),
            fields: self
                .fields
                .iter()
                .map(|(name, value, kind)| EntryField {
                    name: Some(secret(name)),
                    value: Some(secret(value)),
                    kind: Some(kind.clone()),
                })
                .collect(),
            history: self
                .history
                .iter()
                .map(|(last_used, password)| OldPassword {
                    last_used: last_used.clone(),
                    password: secret(password),
                })
                .collect(),
        }
    }
}

/// A write that the engine asked for, whatever came of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Write {
    Add {
        name: String,
        username: Option<String>,
        password: String,
        origin: String,
    },
    SetPassword {
        id: String,
        password: String,
        notes: Option<String>,
    },
}

/// What happens to a write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnWrite {
    Works,
    /// The client fails, and the server never saw the change.
    FailsBefore,
    /// The server saved it, but the client's sync after it failed.
    FailsAfter,
    /// The server can't be reached from then on. `saved`: it had the change.
    LosesServer {
        saved: bool,
    },
    /// It works, and then the client locks itself.
    ThenLocks,
    /// The client says that all is well, but nothing was saved.
    SavesNothing,
}

type OnSync<'a> = Box<dyn Fn(usize) + 'a>;

#[derive(Default)]
pub struct SaveVault<'a> {
    server: RefCell<Vec<Stored>>,
    copy: RefCell<Vec<Stored>>,
    locked: Cell<bool>,
    offline: Cell<bool>,
    synced: Cell<bool>,
    syncs: Cell<usize>,
    /// What each sync runs before it fetches, with its number from 1.
    on_sync: RefCell<Option<OnSync<'a>>>,
    on_write: Cell<Option<OnWrite>>,
    /// Changes the written entry on its way into the vault.
    mangle: Cell<Option<fn(&mut Stored)>>,
    /// Reads after a write that find a half-written file.
    half_written: Cell<usize>,
    writes: RefCell<Vec<Write>>,
    /// IDs given to `entry`.
    reads: RefCell<Vec<String>>,
    unlocks: Cell<usize>,
    /// Commands that would have opened a dialog of the client in the middle
    /// of a run.
    dialogs: Cell<usize>,
}

impl<'a> SaveVault<'a> {
    pub fn new(entries: impl IntoIterator<Item = Stored>) -> Self {
        let entries: Vec<_> = entries.into_iter().collect();
        Self {
            copy: RefCell::new(entries.clone()),
            server: RefCell::new(entries),
            ..Default::default()
        }
    }

    pub fn on_write(self, what: OnWrite) -> Self {
        self.on_write.set(Some(what));
        self
    }

    pub fn mangling(self, change: fn(&mut Stored)) -> Self {
        self.mangle.set(Some(change));
        self
    }

    /// After a write, this many reads fail.
    pub fn half_written_for(self, reads: usize) -> Self {
        self.half_written.set(reads);
        self
    }

    pub fn on_sync(self, run: impl Fn(usize) + 'a) -> Self {
        *self.on_sync.borrow_mut() = Some(Box::new(run));
        self
    }

    pub fn set_locked(&self, locked: bool) {
        self.locked.set(locked);
    }

    pub fn is_locked(&self) -> bool {
        self.locked.get()
    }

    pub fn set_offline(&self, offline: bool) {
        self.offline.set(offline);
    }

    /// Somebody changes the vault from elsewhere.
    pub fn elsewhere(&self, change: impl FnOnce(&mut Vec<Stored>)) {
        change(&mut self.server.borrow_mut());
    }

    pub fn server(&self) -> Vec<Stored> {
        self.server.borrow().clone()
    }

    pub fn writes(&self) -> Vec<Write> {
        self.writes.borrow().clone()
    }

    pub fn reads(&self) -> Vec<String> {
        self.reads.borrow().clone()
    }

    /// How often the user was asked to unlock.
    pub fn unlocks(&self) -> usize {
        self.unlocks.get()
    }

    pub fn dialogs(&self) -> usize {
        self.dialogs.get()
    }

    /// What every command but `sync` needs.
    fn need_unlocked(&self) -> Result<(), VaultError> {
        if self.locked.get() {
            self.dialogs.set(self.dialogs.get() + 1);
            return Err(VaultError::UnlockCancelled);
        }
        Ok(())
    }

    fn read_copy(&self) -> Result<(), VaultError> {
        self.need_unlocked()?;
        let left = self.half_written.get();
        if left > 0 && !self.writes.borrow().is_empty() {
            self.half_written.set(left - 1);
            return Err(VaultError::Client("half a file".into()));
        }
        Ok(())
    }

    fn find(&self, id: &str) -> Result<Stored, VaultError> {
        let copy = self.copy.borrow();
        copy.iter()
            .find(|e| e.id == id)
            .cloned()
            .ok_or(VaultError::NotFound)
    }

    fn fetch(&self) {
        *self.copy.borrow_mut() = self.server();
    }

    /// `change` gives the entry as the server is to have it.
    fn write(
        &self,
        write: Write,
        change: impl FnOnce(&mut Vec<Stored>) -> Option<usize>,
    ) -> Result<(), VaultError> {
        self.writes.borrow_mut().push(write);
        self.need_unlocked()?;
        let what = self.on_write.get().unwrap_or(OnWrite::Works);
        let reaches_server = !matches!(
            what,
            OnWrite::FailsBefore | OnWrite::SavesNothing | OnWrite::LosesServer { saved: false }
        );
        if reaches_server {
            let mut server = self.server.borrow_mut();
            let i = change(&mut server).ok_or(VaultError::WriteFailed)?;
            if let Some(mangle) = self.mangle.get() {
                mangle(&mut server[i]);
            }
        }
        match what {
            OnWrite::Works | OnWrite::SavesNothing => {}
            OnWrite::ThenLocks => self.locked.set(true),
            OnWrite::FailsBefore | OnWrite::FailsAfter => return Err(VaultError::WriteFailed),
            OnWrite::LosesServer { .. } => {
                self.offline.set(true);
                return Err(VaultError::WriteFailed);
            }
        }
        self.fetch();
        Ok(())
    }
}

impl Vault for SaveVault<'_> {
    fn status(&self) -> Result<VaultStatus, VaultError> {
        Ok(if self.locked.get() {
            VaultStatus::Locked
        } else {
            VaultStatus::Unlocked
        })
    }

    fn unlock(&self) -> Result<(), VaultError> {
        self.unlocks.set(self.unlocks.get() + 1);
        self.locked.set(false);
        Ok(())
    }

    fn lock(&self) -> Result<(), VaultError> {
        self.locked.set(true);
        Ok(())
    }

    /// Also works while locked, as with the real clients.
    fn sync(&self) -> Result<(), VaultError> {
        self.syncs.set(self.syncs.get() + 1);
        if let Some(run) = &*self.on_sync.borrow() {
            run(self.syncs.get());
        }
        if self.offline.get() {
            return Err(VaultError::Client("wfclient: no route to server".into()));
        }
        self.synced.set(true);
        self.fetch();
        Ok(())
    }

    /// Without match types, as `bwx` lists them.
    fn list(&self) -> Result<Vec<LoginMeta>, VaultError> {
        self.read_copy()?;
        let copy = self.copy.borrow();
        Ok(copy
            .iter()
            .map(|e| LoginMeta {
                id: e.id.clone(),
                name: e.name.clone(),
                username: e.username.clone(),
                folder: e.folder.clone(),
                uris: e.saved_uris(false),
                has_totp: false,
                match_types_known: false,
            })
            .collect())
    }

    fn secret(&self, id: &str) -> Result<LoginSecret, VaultError> {
        self.read_copy()?;
        let e = self.find(id)?;
        Ok(LoginSecret {
            username: e.username.clone().map(Zeroizing::new),
            password: e.password.clone().map(Zeroizing::new),
            has_totp: e.totp.is_some(),
            uris: Some(e.saved_uris(true)),
        })
    }

    fn totp(&self, _id: &str) -> Result<Zeroizing<String>, VaultError> {
        Err(VaultError::NotFound)
    }

    fn edit_block(&self, id: &str) -> Option<EditBlock> {
        match self.find(id) {
            Ok(e) if self.synced.get() => e.block,
            _ => Some(EditBlock::Unknown),
        }
    }

    fn entry(&self, id: &str) -> Result<Entry, VaultError> {
        self.reads.borrow_mut().push(id.into());
        self.read_copy()?;
        let e = self.find(id)?;
        if e.block == Some(EditBlock::AsksPassword) {
            self.dialogs.set(self.dialogs.get() + 1);
        }
        if e.unreadable {
            return Err(VaultError::Client("wfclient: can't read it".into()));
        }
        Ok(e.entry())
    }

    fn add_login(&self, new: &NewEntry) -> Result<(), VaultError> {
        let write = Write::Add {
            name: new.name.clone(),
            username: new.username.clone(),
            password: new.password.to_string(),
            origin: new.origin.clone(),
        };
        self.write(write, |server| {
            let id = format!("new-{}", server.len() + 1);
            server.push(Stored {
                name: new.name.clone(),
                ..Stored::new(&id, &new.origin, new.username.as_deref(), &new.password)
            });
            Some(server.len() - 1)
        })
    }

    fn set_password(
        &self,
        id: &str,
        password: &str,
        notes: Option<&str>,
    ) -> Result<(), VaultError> {
        let write = Write::SetPassword {
            id: id.into(),
            password: password.into(),
            notes: notes.map(Into::into),
        };
        let refused = !notes_survive_edit(notes) || self.edit_block(id).is_some();
        self.write(write, |server| {
            let i = server.iter().position(|e| e.id == id && !refused)?;
            let e = &mut server[i];
            if let Some(old) = e.password.replace(password.into()) {
                e.history.insert(0, ("2026-12-28".into(), old));
            }
            // The client replaces the notes with what it was given.
            e.notes = notes.map(Into::into);
            Some(i)
        })
    }
}
