//! Reading a whole entry, the check whether it can be edited, and saving, with
//! a stand-in for the client and invented vault files (spec: login-save).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use super::*;

const ID: &str = "0a1b2c3d-0000-4000-8000-000000000001";
const OTHER_ID: &str = "0a1b2c3d-0000-4000-8000-000000000002";
const NEW_PASSWORD: &str = "wfsecret-new";

/// A client that does nothing but record its calls.
struct Client {
    dir: tempfile::TempDir,
    vault: CliVault,
}

impl Client {
    fn new(kind: ClientKind) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let program = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/stand-in-client.sh");
        let vault = CliVault::new(kind, program)
            .with_env("STAND_IN", dir.path())
            .with_env("HOME", dir.path())
            .with_env("XDG_CACHE_HOME", dir.path().join("cache"))
            .with_env("BWX_PROFILE", "")
            .with_env("RBW_PROFILE", "");
        let client = Self { dir, vault };
        client.write(
            "config.out",
            r#"{"email":"alice@example.com","base_url":"https://vault.example.com"}"#,
        );
        client
    }

    /// Synced, with these entries in its local file.
    fn synced(kind: ClientKind, entries: Value) -> Self {
        let client = Self::new(kind);
        client.vault.sync().unwrap();
        client.store(&vault_file(entries));
        client
    }

    fn write(&self, name: &str, content: &str) {
        std::fs::write(self.dir.path().join(name), content).unwrap();
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.path().join(name)).unwrap_or_default()
    }

    fn store_path(&self) -> PathBuf {
        let caches = if cfg!(target_os = "macos") {
            "Library/Caches"
        } else {
            "cache"
        };
        let client = match self.vault.kind() {
            ClientKind::Bwx => "bwx",
            ClientKind::Rbw => "rbw",
        };
        self.dir
            .path()
            .join(caches)
            .join(client)
            .join("https%3A%2F%2Fvault.example.com:alice@example.com.json")
    }

    fn store(&self, content: &str) {
        let path = self.store_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn calls(&self) -> Vec<String> {
        self.read("calls").lines().map(str::to_owned).collect()
    }

    /// The calls that change something in the vault.
    fn writes(&self) -> Vec<String> {
        let mut calls = self.calls();
        calls.retain(|c| c.starts_with("<add>") || c.starts_with("<edit>"));
        calls
    }

    /// No block, and a change reaches the client.
    fn assert_editable(&self) {
        assert_eq!(self.vault.edit_block(ID), None);
        self.vault.set_password(ID, NEW_PASSWORD, None).unwrap();
        assert_eq!(self.writes(), [format!("<edit><--><{ID}>")]);
    }

    /// This block, and a change that is tried anyway doesn't reach the client.
    fn assert_blocked(&self, block: EditBlock, why: &str) {
        assert_eq!(self.vault.edit_block(ID), Some(block), "{why}");
        assert_eq!(
            self.vault.set_password(ID, NEW_PASSWORD, None),
            Err(VaultError::WriteFailed),
            "{why}"
        );
        assert!(self.writes().is_empty(), "{why}");
        let read = self.calls().iter().any(|c| c.starts_with("<get>"));
        assert!(!read, "{why}: the entry itself was read");
    }
}

/// The local file, with what else the clients keep in it.
fn vault_file(entries: Value) -> String {
    json!({
        "access_token": "wfsecret-access",
        "refresh_token": "wfsecret-refresh",
        "kdf": "0",
        "iterations": 600000,
        "protected_org_keys": {"org": "wfsecret-org"},
        "entries": entries,
    })
    .to_string()
}

/// An entry of the local file that can be edited.
fn stored(id: &str) -> Value {
    json!({
        "id": id,
        "org_id": null,
        "folder": null,
        "folder_id": null,
        "name": "2.abc|def|ghi",
        "data": {"Login": {"username": null, "password": "2.x|y|z", "totp": null, "uris": []}},
        "fields": [],
        "notes": null,
        "history": [],
        "key": null,
        "master_password_reprompt": 0,
    })
}

fn stored_with(key: &str, value: Value) -> Value {
    let mut entry = stored(ID);
    entry[key] = value;
    entry
}

const BOTH: [ClientKind; 2] = [ClientKind::Bwx, ClientKind::Rbw];

#[test]
fn an_entry_without_any_doubt_can_be_edited() {
    for kind in BOTH {
        Client::synced(kind, json!([stored(OTHER_ID), stored(ID)])).assert_editable();
    }
}

#[test]
fn save_070_own_encryption_key_blocks_an_edit() {
    for kind in BOTH {
        let client = Client::synced(kind, json!([stored_with("key", json!("2.k|k|k"))]));
        client.assert_blocked(EditBlock::OwnKey, "own key");
    }
}

#[test]
fn save_071_an_entry_that_asks_for_the_master_password_is_neither_read_nor_edited() {
    let mut entry = stored_with("master_password_reprompt", json!(1));
    let client = Client::synced(ClientKind::Bwx, json!([entry]));
    client.assert_blocked(EditBlock::AsksPassword, "asks");

    // With other blocks too, this is the one to know: it forbids reading.
    entry["key"] = json!("2.k|k|k");
    entry["org_id"] = json!(OTHER_ID);
    let client = Client::synced(ClientKind::Rbw, json!([entry]));
    client.assert_blocked(EditBlock::AsksPassword, "asks, own key, organization");
}

#[test]
fn save_072_an_entry_of_an_organization_is_not_edited() {
    for kind in BOTH {
        let client = Client::synced(kind, json!([stored_with("org_id", json!(OTHER_ID))]));
        client.assert_blocked(EditBlock::Organization, "organization");
    }
}

#[test]
fn save_075_missing_or_unknown_local_file_blocks_every_edit() {
    let client = Client::new(ClientKind::Bwx);
    client.vault.sync().unwrap();
    client.assert_blocked(EditBlock::Unknown, "no file");

    let client = Client::new(ClientKind::Bwx);
    client.vault.sync().unwrap();
    std::fs::create_dir_all(client.store_path()).unwrap();
    client.assert_blocked(EditBlock::Unknown, "a folder");

    let good = vault_file(json!([stored(ID)]));
    let without = |key: &str| {
        let mut entry = stored(ID);
        entry.as_object_mut().unwrap().remove(key).unwrap();
        // The entry in question is fine; another one isn't understood.
        entry["id"] = json!(OTHER_ID);
        vault_file(json!([stored(ID), entry]))
    };
    for (why, content) in [
        ("empty", String::new()),
        ("cut off", good[..good.len() - 1].to_owned()),
        ("more after the end", format!("{good}{{}}")),
        ("no entries", r#"{"access_token":null}"#.to_owned()),
        ("entries by ID", vault_file(json!({ID: stored(ID)}))),
        ("no key", without("key")),
        ("no organization", without("org_id")),
        ("no question", without("master_password_reprompt")),
        (
            "a key of another type",
            vault_file(json!([stored_with("key", json!(false))])),
        ),
        (
            "an organization of another type",
            vault_file(json!([stored_with("org_id", json!(0))])),
        ),
        (
            "an unknown question",
            vault_file(json!([stored_with("master_password_reprompt", json!(2))])),
        ),
        (
            "a question that is null",
            vault_file(json!([stored_with(
                "master_password_reprompt",
                Value::Null
            )])),
        ),
    ] {
        client_with_file(&content).assert_blocked(EditBlock::Unknown, why);
    }
    client_with_file(&good).assert_editable();

    // Without the client's settings nobody knows which file it is.
    for (name, content) in [("config.out", "{}"), ("config.status", "1")] {
        let client = client_with_file(&good);
        client.write(name, content);
        client.assert_blocked(EditBlock::Unknown, name);
    }
}

fn client_with_file(content: &str) -> Client {
    let client = Client::new(ClientKind::Bwx);
    client.vault.sync().unwrap();
    client.store(content);
    client
}

#[test]
fn save_076_a_file_from_before_the_last_sync_blocks_every_edit() {
    let client = Client::synced(ClientKind::Bwx, json!([stored(ID)]));
    let changed = |before: Duration| {
        let file = std::fs::File::options()
            .append(true)
            .open(client.store_path())
            .unwrap();
        file.set_modified(SystemTime::now() - before).unwrap();
    };
    changed(Duration::from_secs(3600));
    client.assert_blocked(EditBlock::Unknown, "an hour old");
    changed(Duration::ZERO);
    client.assert_editable();

    // Never synced.
    let client = Client::new(ClientKind::Bwx);
    client.store(&vault_file(json!([stored(ID)])));
    client.assert_blocked(EditBlock::Unknown, "no sync");
    // A sync that failed proves nothing.
    client.write("sync.status", "1");
    client.vault.sync().unwrap_err();
    client.assert_blocked(EditBlock::Unknown, "failed sync");
    // One of a clone counts for all.
    client.write("sync.status", "0");
    client.vault.clone().sync().unwrap();
    client.assert_editable();
}

#[test]
fn save_077_an_entry_that_is_not_clearly_there_is_not_edited() {
    let client = Client::synced(ClientKind::Bwx, json!([stored(OTHER_ID)]));
    client.assert_blocked(EditBlock::Unknown, "not there");
    let twice = json!([stored(ID), stored(&ID.to_uppercase())]);
    let client = Client::synced(ClientKind::Bwx, twice);
    client.assert_blocked(EditBlock::Unknown, "there twice");

    // For the client, an ID that is no UUID is a name.
    let client = Client::synced(ClientKind::Bwx, json!([stored("Shop")]));
    assert_eq!(client.vault.edit_block("Shop"), Some(EditBlock::Unknown));
    client.vault.set_password("Shop", "x", None).unwrap_err();
    assert!(client.writes().is_empty());

    // Not a login.
    let client = Client::new(ClientKind::Bwx);
    for data in [
        json!({}),
        json!({"cardholder_name": null, "number": "9999 1111", "brand": null,
               "exp_month": null, "exp_year": null, "code": null}),
        json!({"title": null, "first_name": "Alice", "username": "alice"}),
        json!({"private_key": "wfsecret-key", "public_key": null, "fingerprint": null}),
    ] {
        let mut entry = shown();
        entry["data"] = data;
        client.write("get.out", &entry.to_string());
        assert_eq!(client.vault.entry(ID), Err(unreadable_entry()));
    }
}

#[test]
fn save_078_a_client_that_loses_data_edits_nothing() {
    let facts = |entry: Value| {
        let client = Client::synced(ClientKind::Bwx, json!([entry]));
        client.vault.facts(ID)
    };
    let block = |entry: Value| store::block(false, facts(entry));
    assert_eq!(block(stored(ID)), Some(EditBlock::Client));
    assert_eq!(
        block(stored_with("key", json!("2.k|k|k"))),
        Some(EditBlock::Client)
    );
    // It still says which entries must not be read.
    assert_eq!(
        block(stored_with("master_password_reprompt", json!(1))),
        Some(EditBlock::AsksPassword)
    );
    assert_eq!(store::block(false, None), Some(EditBlock::Unknown));
    assert_eq!(store::block(true, facts(stored(ID))), None);
}

/// `get --raw` of a login with something in every place.
fn shown() -> Value {
    json!({
        "id": ID,
        "folder": "Home",
        "name": "Shop",
        "data": {
            "username": "alice",
            "password": " #\"wfsecret\\ü ",
            "totp": "otpauth://totp/x?secret=WFSECRET",
            "uris": [
                {"uri": "https://shop.example.com", "match_type": 3},
                {"uri": "https://example.com", "match_type": null},
            ],
        },
        "fields": [
            {"name": "PIN", "value": "wfsecret-pin", "type": "hidden"},
            {"name": null, "value": null, "type": "linked"},
        ],
        "notes": "first\n\n  second",
        "history": [
            {"last_used_date": "2026-02-02T00:00:00.000Z", "password": "wfsecret-2"},
            {"last_used_date": "2026-01-01T00:00:00.000Z", "password": "wfsecret-1"},
        ],
    })
}

fn text(v: &Option<Zeroizing<String>>) -> Option<&str> {
    v.as_ref().map(|s| s.as_str())
}

#[test]
fn an_entry_is_read_with_everything_in_it() {
    let client = Client::new(ClientKind::Bwx);
    client.write("get.out", &shown().to_string());
    let e = client.vault.entry(ID).unwrap();
    assert_eq!(client.calls(), [format!("<get><--raw><--><{ID}>")]);
    assert_eq!((e.id.as_str(), e.name.as_str()), (ID, "Shop"));
    assert_eq!(e.folder.as_deref(), Some("Home"));
    assert_eq!(text(&e.username), Some("alice"));
    assert_eq!(text(&e.password), Some(" #\"wfsecret\\ü "));
    assert_eq!(text(&e.totp), Some("otpauth://totp/x?secret=WFSECRET"));
    let types: Vec<_> = e.uris.iter().map(|u| u.match_type).collect();
    assert_eq!(types, [Some(MatchType::Exact), None]);
    assert_eq!(e.uris[0].uri, "https://shop.example.com");
    assert_eq!(text(&e.notes), Some("first\n\n  second"));
    assert_eq!(e.fields.len(), 2);
    assert_eq!(text(&e.fields[0].name), Some("PIN"));
    assert_eq!(text(&e.fields[0].value), Some("wfsecret-pin"));
    assert_eq!(e.fields[1].kind.as_deref(), Some("linked"));
    let old: Vec<&str> = e.history.iter().map(|h| h.password.as_str()).collect();
    assert_eq!(old, ["wfsecret-2", "wfsecret-1"]);
}

#[test]
fn empty_notes_are_no_notes_but_an_empty_password_is_one() {
    let mut json = shown();
    json["notes"] = json!("");
    json["data"]["password"] = json!("");
    let e = parse_get_entry(json.to_string().as_bytes()).unwrap();
    assert_eq!(text(&e.notes), None);
    assert_eq!(text(&e.password), Some(""));
    json["notes"] = Value::Null;
    json["data"]["password"] = Value::Null;
    let e = parse_get_entry(json.to_string().as_bytes()).unwrap();
    assert_eq!(text(&e.notes), None);
    assert_eq!(text(&e.password), None);
}

#[test]
fn an_entry_that_is_not_fully_understood_is_an_error() {
    for key in ["id", "name", "folder", "data", "fields", "notes", "history"] {
        let mut json = shown();
        json.as_object_mut().unwrap().remove(key).unwrap();
        let e = parse_get_entry(json.to_string().as_bytes());
        assert_eq!(e, Err(unreadable_entry()), "{key}");
    }
    for key in ["username", "password", "totp", "uris"] {
        let mut json = shown();
        json["data"].as_object_mut().unwrap().remove(key).unwrap();
        let e = parse_get_entry(json.to_string().as_bytes());
        assert_eq!(e, Err(unreadable_entry()), "{key}");
    }
    // Null instead of the addresses: the client couldn't decrypt one.
    let mut json = shown();
    json["data"]["uris"] = Value::Null;
    assert!(parse_get_entry(json.to_string().as_bytes()).is_err());
    let mut json = shown();
    json["data"]["uris"][0]["match_type"] = json!(9);
    assert!(parse_get_entry(json.to_string().as_bytes()).is_err());
}

#[test]
fn an_entry_that_the_client_cannot_read_is_an_error_without_its_words() {
    let client = Client::new(ClientKind::Bwx);
    client.write("get.out", &shown().to_string());
    // The client leaves out what it can't decrypt, and ends well.
    client.write(
        "get.err",
        "warning: failed to decrypt notes: wfsecret-text\n",
    );
    assert_eq!(client.vault.entry(ID), Err(unreadable_entry()));
    assert!(client.read("env").lines().any(|l| l == "RUST_LOG=warn"));

    client.write("get.status", "1");
    client.write("get.err", "bwx get: wfsecret-text\n");
    assert_eq!(client.vault.entry(ID), Err(unreadable_entry()));
    client.write("get.err", "bwx get: couldn't find entry for 'x'\n");
    assert_eq!(client.vault.entry(ID), Err(VaultError::NotFound));

    // An entry whose name is the ID isn't the one that was asked for.
    let client = Client::new(ClientKind::Bwx);
    client.write("get.out", &shown().to_string());
    assert_eq!(client.vault.entry(OTHER_ID), Err(VaultError::NotFound));
}

fn new_login(username: Option<&str>, password: &str) -> NewEntry {
    NewEntry {
        name: "shop.example.com".into(),
        username: username.map(str::to_owned),
        password: Zeroizing::new(password.into()),
        origin: "https://shop.example.com:8443".into(),
    }
}

#[test]
fn a_new_login_has_its_password_on_stdin_only() {
    for (username, last) in [
        (Some("alice"), "<alice>"),
        (Some("-alice"), "<-alice>"),
        (Some(""), ""),
        (None, ""),
    ] {
        for password in [NEW_PASSWORD, "#wfsecret", "-wfsecret", " wf'\"\\ü "] {
            let client = Client::new(ClientKind::Rbw);
            client
                .vault
                .add_login(&new_login(username, password))
                .unwrap();
            assert_eq!(
                client.calls(),
                [format!(
                    "<add><--uri><https://shop.example.com:8443><--><shop.example.com>{last}"
                )]
            );
            assert_eq!(client.read("add.stdin"), format!("{password}\n"));
            assert!(!client.read("env").contains(password));
        }
    }
}

#[test]
fn a_new_password_goes_with_the_notes_to_stdin_only() {
    for (notes, sent) in [
        (None, "wfsecret-new\n".to_owned()),
        (Some(""), "wfsecret-new\n".to_owned()),
        (
            Some("wfsecret-a\n\n wfsecret-b "),
            "wfsecret-new\n\nwfsecret-a\n\n wfsecret-b \n".to_owned(),
        ),
    ] {
        let client = Client::synced(ClientKind::Bwx, json!([stored(ID)]));
        client.vault.set_password(ID, NEW_PASSWORD, notes).unwrap();
        assert_eq!(client.writes(), [format!("<edit><--><{ID}>")]);
        assert_eq!(client.read("edit.stdin"), sent);
        assert!(!client.read("calls").contains("wfsecret"));
        assert!(!client.read("env").contains("wfsecret"));
    }
}

#[test]
fn notes_that_the_client_would_change_are_never_sent() {
    let client = Client::synced(ClientKind::Bwx, json!([stored(ID)]));
    for notes in [
        "# recovery codes",
        "\nfirst line blank",
        "last line blank\n",
    ] {
        assert_eq!(
            client.vault.set_password(ID, NEW_PASSWORD, Some(notes)),
            Err(VaultError::WriteFailed)
        );
    }
    assert!(client.writes().is_empty());
}

#[test]
fn text_that_the_client_would_cut_is_refused_before_it_starts() {
    let client = Client::synced(ClientKind::Bwx, json!([stored(ID)]));
    let refused = |entry: NewEntry| {
        assert_eq!(client.vault.add_login(&entry), Err(VaultError::WriteFailed));
    };
    for password in ["", "two\nlines", "end\r"] {
        refused(new_login(None, password));
        assert_eq!(
            client.vault.set_password(ID, password, None),
            Err(VaultError::WriteFailed)
        );
    }
    for bad in ["a\nb", "a\rb", "a\0b"] {
        refused(new_login(Some(bad), NEW_PASSWORD));
        let mut entry = new_login(None, NEW_PASSWORD);
        entry.name = bad.into();
        refused(entry);
        let mut entry = new_login(None, NEW_PASSWORD);
        entry.origin = bad.into();
        refused(entry);
    }
    assert!(client.writes().is_empty());
}

#[test]
fn a_failed_write_is_tried_once_and_says_nothing_of_the_client() {
    let client = Client::new(ClientKind::Bwx);
    client.write("add.out", "wfsecret-out");
    client.write("add.err", "bwx add: wfsecret-new");
    client.write("add.status", "1");
    let failed = client.vault.add_login(&new_login(None, NEW_PASSWORD));
    assert_eq!(failed, Err(VaultError::WriteFailed));
    assert!(!VaultError::WriteFailed.to_string().contains("wfsecret"));
    assert_eq!(client.writes().len(), 1);

    let vault = CliVault::new(ClientKind::Bwx, client.dir.path().join("missing"));
    assert!(matches!(
        vault.add_login(&new_login(None, NEW_PASSWORD)),
        Err(VaultError::ClientMissing { .. })
    ));
}

#[test]
fn a_client_that_does_not_read_to_the_end_is_judged_by_its_exit_status() {
    let client = Client::new(ClientKind::Bwx);
    client.write("add.deaf", "");
    // More than a pipe holds, so that writing meets the closed end.
    let long = new_login(None, &"x".repeat(1 << 20));
    client.vault.add_login(&long).unwrap();
    client.write("add.status", "3");
    assert_eq!(client.vault.add_login(&long), Err(VaultError::WriteFailed));
    assert_eq!(client.writes().len(), 2);
}
