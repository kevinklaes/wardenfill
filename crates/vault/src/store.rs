//! The client's local vault file: where it is, and the few facts in it that
//! say whether an entry can be edited without a loss.
//!
//! The file also holds the access tokens of the account. It is read into
//! memory that is wiped, only the facts below are taken out of it, and
//! nothing here logs or returns an error text.
//!
//! The rules for the path are copied from the source of `bwx-cli` 2.3.1 and
//! `rbw` 1.15.0 (`src/dirs.rs` in both; `rbw` uses the crate `directories`).

use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::de::{Deserializer, Error, Visitor};
use serde::Deserialize;
use wardenfill_core::vault::EditBlock;
use zeroize::Zeroizing;

use crate::ClientKind;

/// How much older than the start of the sync the file may look: some file
/// systems keep whole seconds only.
const TOLERANCE: Duration = Duration::from_secs(1);

/// What the clients call a server when none is set.
const DEFAULT_SERVER: &str = "default";

/// The account that the client is set up for, from `config show`.
#[derive(Deserialize)]
pub(crate) struct Account {
    email: Option<String>,
    base_url: Option<String>,
}

impl Account {
    pub(crate) fn parse(config: &[u8]) -> Option<Self> {
        serde_json::from_slice(config).ok()
    }
}

/// Where the client keeps the vault of this account. `var` is the client's
/// environment; `mac` says by which system's rules it looks for folders.
pub(crate) fn path(
    kind: ClientKind,
    mac: bool,
    var: &dyn Fn(&str) -> Option<OsString>,
    account: &Account,
) -> Option<PathBuf> {
    let email = account.email.as_deref()?;
    let server = encode(kind, account.base_url.as_deref().unwrap_or(DEFAULT_SERVER));
    Some(folder(kind, mac, var)?.join(format!("{server}:{email}.json")))
}

fn folder(kind: ClientKind, mac: bool, var: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let (base, profile_var) = match kind {
        ClientKind::Bwx => ("bwx", "BWX_PROFILE"),
        ClientKind::Rbw => ("rbw", "RBW_PROFILE"),
    };
    let profile = var(profile_var).and_then(|p| p.into_string().ok());
    let name = match profile.filter(|p| !p.is_empty()) {
        Some(profile) => format!("{base}-{profile}"),
        None => base.to_owned(),
    };
    let name = match (kind, mac) {
        (ClientKind::Bwx, _) => name,
        (ClientKind::Rbw, true) => name.replace(' ', "-"),
        (ClientKind::Rbw, false) => name.split_whitespace().collect::<String>().to_lowercase(),
    };
    let home = match kind {
        ClientKind::Bwx => var("HOME").unwrap_or_else(|| "/".into()),
        // Without it, `rbw` asks the system's user list.
        ClientKind::Rbw => var("HOME").filter(|h| !h.is_empty())?,
    };
    let home = PathBuf::from(home);
    let caches = if mac {
        home.join("Library/Caches")
    } else {
        var("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".cache"))
    };
    Some(caches.join(name))
}

/// The server's address as part of a file name.
fn encode(kind: ClientKind, server: &str) -> String {
    let mut out = String::with_capacity(server.len());
    for b in server.bytes() {
        let as_it_is = match kind {
            // The crate `urlencoding`.
            ClientKind::Bwx => b.is_ascii_alphanumeric() || b"-._~".contains(&b),
            // The crate `percent-encoding` with a set of `rbw`'s own.
            ClientKind::Rbw => b.is_ascii() && !b.is_ascii_control() && !b"/%:".contains(&b),
        };
        if as_it_is {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// What the file says about one entry.
#[derive(Clone, Copy)]
pub(crate) struct Facts {
    own_key: bool,
    organization: bool,
    asks_password: bool,
}

/// `None` stands for every doubt: no file, one from before the sync that began
/// at `synced`, one of another shape, or an entry that isn't there exactly once.
pub(crate) fn facts(path: &Path, synced: SystemTime, id: &str) -> Option<Facts> {
    // For anything but a UUID, `edit` would look for an entry with that name.
    if !is_uuid(id) {
        return None;
    }
    let json = read(path, synced)?;
    let file: VaultFile = serde_json::from_slice(&json).ok()?;
    let mut found = file
        .entries
        .iter()
        .filter(|e| e.id.eq_ignore_ascii_case(id));
    let entry = found.next()?;
    if found.next().is_some() {
        return None;
    }
    Some(Facts {
        own_key: entry.key.0,
        organization: entry.org_id.0,
        asks_password: entry.master_password_reprompt.0,
    })
}

pub(crate) fn block(can_update: bool, facts: Option<Facts>) -> Option<EditBlock> {
    let Some(facts) = facts else {
        return Some(EditBlock::Unknown);
    };
    // First, because such an entry must not even be read.
    if facts.asks_password {
        Some(EditBlock::AsksPassword)
    } else if !can_update {
        Some(EditBlock::Client)
    } else if facts.own_key {
        Some(EditBlock::OwnKey)
    } else if facts.organization {
        Some(EditBlock::Organization)
    } else {
        None
    }
}

fn is_uuid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

fn read(path: &Path, synced: SystemTime) -> Option<Zeroizing<Vec<u8>>> {
    let mut file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.modified().ok()? < synced.checked_sub(TOLERANCE)? {
        return None;
    }
    let len = usize::try_from(meta.len()).ok()?;
    // Room for everything from the start: a buffer that grows leaves copies
    // behind. One byte more shows whether the file grew in the meantime.
    let mut buf = Zeroizing::new(vec![0; len.checked_add(1)?]);
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    if filled != len {
        return None;
    }
    buf.truncate(len);
    Some(buf)
}

#[derive(Deserialize)]
struct VaultFile {
    entries: Vec<StoredEntry>,
}

/// All four keys have to be there, in every entry.
#[derive(Deserialize)]
struct StoredEntry {
    id: String,
    org_id: HasText,
    key: HasText,
    master_password_reprompt: Asks,
}

/// Whether there is a text or null. The text itself isn't kept.
struct HasText(bool);

impl<'de> Deserialize<'de> for HasText {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct NullOrText;
        impl Visitor<'_> for NullOrText {
            type Value = HasText;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("null or a text")
            }
            fn visit_unit<E>(self) -> Result<HasText, E> {
                Ok(HasText(false))
            }
            fn visit_str<E>(self, _: &str) -> Result<HasText, E> {
                Ok(HasText(true))
            }
        }
        d.deserialize_any(NullOrText)
    }
}

struct Asks(bool);

impl<'de> Deserialize<'de> for Asks {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match u8::deserialize(d)? {
            0 => Ok(Self(false)),
            1 => Ok(Self(true)),
            _ => Err(D::Error::custom("neither 0 nor 1")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(base_url: Option<&str>) -> Account {
        Account {
            email: Some("alice@example.com".into()),
            base_url: base_url.map(str::to_owned),
        }
    }

    fn path_with(kind: ClientKind, mac: bool, env: &[(&str, &str)]) -> Option<String> {
        let var = |name: &str| {
            env.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| OsString::from(v))
        };
        let path = path(kind, mac, &var, &account(None))?;
        Some(path.to_str().unwrap().to_owned())
    }

    #[test]
    fn the_folder_depends_on_client_system_and_profile() {
        use ClientKind::{Bwx, Rbw};
        let file = "default:alice@example.com.json";
        let home = ("HOME", "/home/a");
        let cache = ("XDG_CACHE_HOME", "/var/c");
        for (kind, mac, env, folder) in [
            (Bwx, true, vec![home, cache], "/home/a/Library/Caches/bwx"),
            (Rbw, true, vec![home, cache], "/home/a/Library/Caches/rbw"),
            (Bwx, false, vec![home, cache], "/var/c/bwx"),
            (Rbw, false, vec![home, cache], "/var/c/rbw"),
            (Bwx, false, vec![home], "/home/a/.cache/bwx"),
            (Rbw, false, vec![home], "/home/a/.cache/rbw"),
            // Not an absolute path: the clients don't use it.
            (
                Bwx,
                false,
                vec![home, ("XDG_CACHE_HOME", "c")],
                "/home/a/.cache/bwx",
            ),
            (
                Rbw,
                false,
                vec![home, ("XDG_CACHE_HOME", "")],
                "/home/a/.cache/rbw",
            ),
            // Each client has a profile variable of its own.
            (
                Bwx,
                false,
                vec![home, ("BWX_PROFILE", "My Test"), ("RBW_PROFILE", "x")],
                "/home/a/.cache/bwx-My Test",
            ),
            (
                Rbw,
                false,
                vec![home, ("RBW_PROFILE", "My Test"), ("BWX_PROFILE", "x")],
                "/home/a/.cache/rbw-mytest",
            ),
            (
                Rbw,
                true,
                vec![home, ("RBW_PROFILE", "My Test")],
                "/home/a/Library/Caches/rbw-My-Test",
            ),
            (
                Bwx,
                true,
                vec![home, ("BWX_PROFILE", "")],
                "/home/a/Library/Caches/bwx",
            ),
            (Bwx, false, vec![], "/.cache/bwx"),
        ] {
            assert_eq!(
                path_with(kind, mac, &env),
                Some(format!("{folder}/{file}")),
                "{kind:?} mac={mac} {env:?}"
            );
        }
        assert_eq!(path_with(Rbw, false, &[]), None);
    }

    #[test]
    fn each_client_writes_the_server_its_own_way() {
        for (server, bwx, rbw) in [
            (
                "https://vault.example.com:8443/a b",
                "https%3A%2F%2Fvault.example.com%3A8443%2Fa%20b",
                "https%3A%2F%2Fvault.example.com%3A8443%2Fa b",
            ),
            ("a-b_c~d%?=", "a-b_c~d%25%3F%3D", "a-b_c~d%25?="),
            ("ü\u{7f}", "%C3%BC%7F", "%C3%BC%7F"),
            ("default", "default", "default"),
        ] {
            assert_eq!(encode(ClientKind::Bwx, server), bwx);
            assert_eq!(encode(ClientKind::Rbw, server), rbw);
        }
    }

    #[test]
    fn the_account_comes_from_the_clients_settings() {
        let read = |json: &str| {
            let account = Account::parse(json.as_bytes())?;
            path(
                ClientKind::Bwx,
                false,
                &|name| (name == "HOME").then(|| "/h".into()),
                &account,
            )
        };
        assert_eq!(
            read(
                r#"{"email":"a@b.test","sso_id":null,"base_url":"https://v.test","lock_timeout":3600}"#
            ),
            Some("/h/.cache/bwx/https%3A%2F%2Fv.test:a@b.test.json".into())
        );
        for no_server in [
            r#"{"email":"a@b.test","base_url":null}"#,
            r#"{"email":"a@b.test"}"#,
        ] {
            assert_eq!(
                read(no_server),
                Some("/h/.cache/bwx/default:a@b.test.json".into())
            );
        }
        for unusable in [r#"{"email":null}"#, "{}", "", "email: a@b.test"] {
            assert_eq!(read(unusable), None, "{unusable}");
        }
    }

    #[test]
    fn only_uuids_are_ids() {
        assert!(is_uuid("0a1b2c3d-0000-4000-8000-00000000000F"));
        for other in [
            "",
            "Shop",
            "https://shop.example.com",
            "0a1b2c3d-0000-4000-8000-00000000000",
            "0a1b2c3d-0000-4000-8000-00000000000g",
            "0a1b2c3d00000-4000-8000-000000000000",
        ] {
            assert!(!is_uuid(other), "{other}");
        }
    }
}
