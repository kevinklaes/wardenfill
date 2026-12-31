//! Tier A acceptance tests of saving, with the real `bwx` and `rbw` and a real
//! Vaultwarden server: first what the clients' `add` and `edit` do to entries,
//! then whole runs of "Save a login..." in the simulated browser.
//!
//! The rules for editing an entry were written from the source of the clients
//! and the server. These tests are their proof, so they compare the entries
//! on the server: the clients don't show everything that they lose.
//!
//! In a whole run, `data/wrapped-client.sh` can stand between wardenfill and
//! the real client. It writes down which commands ran and makes one go wrong.
//!
//! The last test runs the commands of the README's section on saving.
//!
//! Needs `WARDENFILL_VW_URL`, like `tier_a.rs`. Every login here is invented.

use std::cell::RefCell;
use std::io::Write as _;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use serde_json::Value;
use wardenfill_core::engine::{PageFill, SaveOutcome};
use wardenfill_core::save::{SaveAnswer, SaveKind};
use wardenfill_core::vault::{EditBlock, Entry, NewEntry, Vault, VaultStatus};
use wardenfill_e2e::fixtures::{mt, unique_email, FULL_FIELDS, FULL_HISTORY, FULL_LOGIN, PASSWORD};
use wardenfill_e2e::profile::{available_kinds, ClientProfile};
use wardenfill_e2e::proxy::{host_port, Proxy};
use wardenfill_e2e::seed::{changed_paths, wait_alive, Account, LoginExtras, NewLogin};
use wardenfill_e2e::sim::{
    test_engine, SimBrowser, SimField, SimPage, SimPicker, SimSaveUi, Window,
};
use wardenfill_vault::{CliVault, ClientKind};
use zeroize::Zeroizing;

const NEW_PASSWORD: &str = "wfsecret-new \"password\" ü";
const OLD_PASSWORD: &str = "wfsecret-run-old";
const NOTES: &str = "wfnote-run, first line\n\nlast line";
/// What differs on the server after wardenfill changed the password of an
/// entry with notes.
const UPDATED: [&str; 4] = [
    "/login/password",
    "/notes",
    "/passwordHistory",
    "/revisionDate",
];

fn each_client(test: &str, f: impl Fn(&str, ClientKind)) {
    let Some(server) = wardenfill_e2e::server_or_skip(test) else {
        return;
    };
    let kinds = available_kinds();
    assert!(
        !kinds.is_empty(),
        "{test}: no vault client (bwx or rbw) found"
    );
    for k in kinds {
        eprintln!("{test}: {k:?}");
        f(&server, k);
    }
}

fn new_account(server: &str) -> Account {
    wait_alive(server, Duration::from_secs(60)).expect("server alive");
    Account::register(server, &unique_email(), PASSWORD).expect("register")
}

/// One account for the tests that leave a healthy vault behind. They take
/// turns: after a change by one of them, the server makes the client of every
/// other one sync and write its local file in the middle of that test.
fn shared(server: &str) -> (&'static Account, MutexGuard<'static, ()>) {
    static ACCOUNT: OnceLock<Account> = OnceLock::new();
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(|failed| failed.into_inner());
    (ACCOUNT.get_or_init(|| new_account(server)), turn)
}

fn login(server: &str, kind: ClientKind, account: &Account) -> ClientProfile {
    ClientProfile::login(kind, server, &account.email, PASSWORD).expect("profile login")
}

/// To call between a change and the next use of the client. The server tells
/// the client's agent about the change too, which then syncs once more by
/// itself. Neither client writes its local file in one step, so a command in
/// that moment could find half a file.
fn settle() {
    std::thread::sleep(Duration::from_secs(1));
}

fn text(v: &Option<Zeroizing<String>>) -> Option<&str> {
    v.as_ref().map(|s| s.as_str())
}

/// What `CliVault` shows of an entry before and after its password changed.
fn assert_only_the_password_changed(before: &Entry, after: &Entry, what: &str) {
    for (part, same) in [
        ("ID", before.id == after.id),
        ("name", before.name == after.name),
        ("folder", before.folder == after.folder),
        ("username", before.username == after.username),
        ("one-time-code secret", before.totp == after.totp),
        ("addresses", before.uris == after.uris),
        ("notes", before.notes == after.notes),
        ("custom fields", before.fields == after.fields),
    ] {
        assert!(same, "{what}: the {part} changed");
    }
    assert_eq!(text(&after.password), Some(NEW_PASSWORD), "{what}");
    let old = before.password.iter();
    let expected: Vec<&Zeroizing<String>> = old
        .chain(before.history.iter().map(|h| &h.password))
        .collect();
    let history: Vec<&Zeroizing<String>> = after.history.iter().map(|h| &h.password).collect();
    assert_eq!(history, expected, "{what}: history");
}

/// The same on the server: the new password, and the old one in front of the
/// history that was there.
fn assert_password_and_history(account: &Account, before: &Value, after: &Value, what: &str) {
    assert_eq!(
        account.read(after, "/login/password"),
        Ok(Some(NEW_PASSWORD.into())),
        "{what}"
    );
    let entries = |item: &Value| item["passwordHistory"].as_array().cloned();
    let history = entries(after).unwrap_or_default();
    let older = entries(before).unwrap_or_default();
    assert_eq!(history.len(), older.len() + 1, "{what}: {history:?}");
    assert_eq!(history[1..], older, "{what}: older history");
    assert_eq!(
        history[0]["password"], before["login"]["password"],
        "{what}: the old password comes first"
    );
    // What the server makes of a date that it can't read.
    let date = history[0]["lastUsedDate"].as_str().unwrap_or_default();
    assert!(
        !date.is_empty() && !date.starts_with("1970"),
        "{what}: {date:?}"
    );
}

#[test]
fn save_110_new_logins_with_unusual_characters_come_back_the_same() {
    let logins: &[(&str, Option<&str>, &str)] = &[
        ("hash", Some("alice"), "#wfsecret first"),
        ("dash", Some("alice@example.test"), "-wfsecret"),
        ("option", Some("alice"), "--help"),
        ("spaces", Some("alice"), "  wfsecret \t "),
        ("quotes", Some("o'alice \"a\""), r#"wf"sec'ret`$HOME\n\"#),
        ("letters", Some("älice"), "wfsecret-Zürich-日本語-🔑"),
        ("dash-user", Some("-alice"), "wfsecret-dash-user"),
        ("option-user", Some("--folder=x"), "wfsecret-option-user"),
        ("no-user", None, "wfsecret-no-user"),
    ];
    each_client("save_110", |server, kind| {
        let (account, _turn) = shared(server);
        let p = login(server, kind, account);
        let v = p.vault();
        let host = |key: &str| format!("{key}.{kind:?}.example.com").to_lowercase();
        for (key, username, password) in logins {
            v.add_login(&NewEntry {
                name: host(key),
                username: username.map(str::to_string),
                password: Zeroizing::new(password.to_string()),
                origin: format!("https://{}:8443", host(key)),
            })
            .unwrap_or_else(|e| panic!("{kind:?} {key}: {e}"));
            settle();
        }
        v.sync().expect("sync");
        settle();

        let items = account.items().expect("items on the server");
        for (key, username, password) in logins {
            let what = format!("{kind:?} {key}");
            let read = |item: &Value, path: &str| {
                account
                    .read(item, path)
                    .unwrap_or_else(|e| panic!("{what} {path}: {e}"))
            };
            let found: Vec<&Value> = items
                .iter()
                .filter(|item| read(item, "/name") == Some(host(key)))
                .collect();
            let [item] = found.as_slice() else {
                panic!("{what}: {} times on the server", found.len());
            };
            assert_eq!(read(item, "/login/username").as_deref(), *username);
            assert_eq!(read(item, "/login/password").as_deref(), Some(*password));
            assert_eq!(
                read(item, "/login/uris/0/uri"),
                Some(format!("https://{}:8443", host(key)))
            );
            assert_eq!(item["login"]["uris"].as_array().map(Vec::len), Some(1));
            assert!(item["login"]["uris"][0]["match"].is_null(), "{what}");
            for none in ["key", "notes", "folderId", "organizationId"] {
                assert!(item[none].is_null(), "{what}: {none} is {}", item[none]);
            }
            assert_eq!(item["reprompt"], 0, "{what}");

            // Read back as wardenfill does it.
            let id = item["id"].as_str().expect("id");
            let entry = v.entry(id).unwrap_or_else(|e| panic!("{what}: {e}"));
            assert_eq!(text(&entry.username), *username, "{what}");
            assert_eq!(text(&entry.password), Some(*password), "{what}");
            assert_eq!(v.edit_block(id), None, "{what}: its password can change");
        }
    });
}

#[test]
fn save_111_update_keeps_the_rest_of_the_entry() {
    let bare = NewLogin {
        name: "Bare entry",
        username: None,
        password: Some("wfsecret-bare-old"),
        totp: None,
        notes: None,
        uris: &[("https://bare.example.com", mt::DEFAULT)],
    };
    each_client("save_111", |server, kind| {
        let (account, _turn) = shared(server);
        let folder = account.add_folder("Save tests").expect("folder");
        let full = LoginExtras {
            fields: FULL_FIELDS,
            history: FULL_HISTORY,
            folder: Some(&folder),
            favorite: true,
            ..Default::default()
        };
        let seed = |l: &NewLogin<'_>, x: &LoginExtras<'_>| {
            account.add_login_with(l, x).expect("seed an entry")
        };
        let entries = [
            (
                "full entry",
                seed(&FULL_LOGIN, &full),
                vec![
                    "/login/password",
                    "/notes",
                    "/passwordHistory",
                    "/revisionDate",
                ],
            ),
            (
                "entry without notes",
                seed(&bare, &LoginExtras::default()),
                vec!["/login/password", "/passwordHistory", "/revisionDate"],
            ),
        ];

        let p = login(server, kind, account);
        let v = p.vault();
        for (name, id, expected) in entries {
            let what = format!("{kind:?}, {name}");
            v.sync().expect("sync");
            settle();
            let before = account.item(&id).expect("item before");
            // Without the client's local file, this would be `Unknown`.
            assert_eq!(v.edit_block(&id), None, "{what}: can be edited");
            let entry = v.entry(&id).expect("entry before");
            v.set_password(&id, NEW_PASSWORD, text(&entry.notes))
                .unwrap_or_else(|e| panic!("{what}: {e}"));

            // On the server: custom fields of the type "linked", favorite and
            // match types don't all show in what the client prints.
            let after = account.item(&id).expect("item after");
            assert_eq!(
                changed_paths(&before, &after),
                expected,
                "{what}: what differs on the server\nbefore: {before:#}\nafter: {after:#}"
            );
            assert_eq!(account.unreadable(&after), [""; 0], "{what}");
            assert_eq!(
                account.read(&after, "/notes"),
                account.read(&before, "/notes"),
                "{what}: text of the notes"
            );
            assert_password_and_history(account, &before, &after, &what);

            settle();
            let read_back = v.entry(&id).expect("entry after");
            assert_only_the_password_changed(&entry, &read_back, &what);
        }
    });
}

/// `edit` of the client itself, with none of the checks of `CliVault`.
fn client_edit(p: &ClientProfile, id: &str, notes: Option<&str>, what: &str) {
    let v = p.vault();
    let mut child = std::process::Command::new(v.resolved_program())
        .args(["edit", "--", id])
        .envs(v.envs().iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run the client");
    let input = format!("{NEW_PASSWORD}\n\n{}\n", notes.unwrap_or_default());
    let mut stdin = child.stdin.take().expect("stdin");
    // A client that stops early says why below.
    let _ = stdin.write_all(input.as_bytes());
    drop(stdin);
    let out = child.wait_with_output().expect("wait for the client");
    assert!(
        out.status.success(),
        "{what}: edit failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

struct EntryCopy {
    what: &'static str,
    id: String,
    /// What wardenfill says about it before the edit.
    block: Option<EditBlock>,
    /// What differs on the server afterwards, besides password, history and
    /// revision date.
    lost: &'static [&'static str],
}

#[test]
fn save_112_the_clients_own_edit_loses_what_the_design_names() {
    // If this fails because a client loses less, or more, the table in the
    // change's design.md is wrong. Correct both; the blocks stay as they are.
    let simple = NewLogin {
        name: "Copy",
        username: Some("copy-user"),
        password: Some("wfsecret-copy-old"),
        totp: None,
        notes: None,
        uris: &[("https://copy.example.com", mt::DEFAULT)],
    };
    each_client("save_112", |server, kind| {
        // An account for each client: the last edit leaves a vault behind that
        // no client can list any more.
        let account = new_account(server);
        let copy = |what, extras: LoginExtras<'_>, block, lost| EntryCopy {
            what,
            id: account
                .add_login_with(&simple, &extras)
                .expect("seed a copy"),
            block,
            lost,
        };
        let none = LoginExtras::default();
        let copies = [
            copy(
                "passkey",
                LoginExtras {
                    passkey: true,
                    ..none
                },
                None,
                &["/login/fido2Credentials"],
            ),
            copy(
                "autofill on page load",
                LoginExtras {
                    autofill_on_page_load: true,
                    ..none
                },
                None,
                &["/login/autofillOnPageLoad"],
            ),
            copy(
                "as an app writes it",
                LoginExtras {
                    app_details: true,
                    ..none
                },
                None,
                &["/login/passwordRevisionDate", "/login/uris/0/uriChecksum"],
            ),
            copy(
                "master password question",
                LoginExtras {
                    asks_password: true,
                    ..none
                },
                Some(EditBlock::AsksPassword),
                &["/reprompt"],
            ),
        ];
        let folder = account.add_folder("Copies").expect("folder");
        let own_key = account
            .add_login_with(
                &FULL_LOGIN,
                &LoginExtras {
                    fields: FULL_FIELDS,
                    history: FULL_HISTORY,
                    folder: Some(&folder),
                    own_key: true,
                    ..none
                },
            )
            .expect("seed a copy with a key of its own");

        let p = login(server, kind, &account);
        let v = p.vault();
        v.sync().expect("sync");
        settle();

        for c in &copies {
            let what = format!("{kind:?}, {}", c.what);
            assert_eq!(v.edit_block(&c.id), c.block, "{what}: before the edit");
            // The client would ask for the master password.
            let entry = (c.block != Some(EditBlock::AsksPassword))
                .then(|| v.entry(&c.id).expect("entry before"));
            let before = account.item(&c.id).expect("item before");
            client_edit(&p, &c.id, None, &what);
            let after = account.item(&c.id).expect("item after");

            let mut expected = vec!["/login/password", "/passwordHistory", "/revisionDate"];
            expected.extend(c.lost);
            expected.sort_unstable();
            assert_eq!(
                changed_paths(&before, &after),
                expected,
                "{what}: what differs on the server\nbefore: {before:#}\nafter: {after:#}"
            );
            for path in c.lost {
                let left = after.pointer(path).unwrap_or(&Value::Null);
                assert!(
                    left.is_null() || *left == 0,
                    "{what}: {path} is {left} after the edit"
                );
            }
            assert_eq!(account.unreadable(&after), [""; 0], "{what}");
            assert_password_and_history(&account, &before, &after, &what);

            settle();
            // The client's own output shows nothing of the loss.
            if let Some(entry) = entry {
                let read_back = v.entry(&c.id).expect("entry after");
                assert_only_the_password_changed(&entry, &read_back, &what);
            }
        }

        let what = format!("{kind:?}, own key");
        assert_eq!(v.edit_block(&own_key), Some(EditBlock::OwnKey), "{what}");
        // Everything is readable before, so the damage isn't the seeder's.
        let before = account.item(&own_key).expect("item before");
        assert_eq!(account.unreadable(&before), [""; 0], "{what}");
        let entry = v.entry(&own_key).expect("entry before");
        assert_eq!(text(&entry.password), FULL_LOGIN.password);
        v.list().expect("list before");

        client_edit(&p, &own_key, FULL_LOGIN.notes, &what);
        let after = account.item(&own_key).expect("item after");
        assert_eq!(
            changed_paths(&before, &after),
            [
                "/key",
                "/login/password",
                "/notes",
                "/passwordHistory",
                "/revisionDate"
            ],
            "{what}: what differs on the server\nbefore: {before:#}\nafter: {after:#}"
        );
        assert!(after["key"].is_null(), "{what}: the key is gone");
        // What the client encrypted anew is fine; everything else is lost, the
        // old password included.
        assert_password_and_history(&account, &before, &after, &what);
        assert_eq!(
            account.read(&after, "/notes"),
            Ok(FULL_LOGIN.notes.map(str::to_string)),
            "{what}"
        );
        assert_eq!(
            account.unreadable(&after),
            [
                "/fields/0/name",
                "/fields/0/value",
                "/fields/1/name",
                "/fields/1/value",
                "/fields/2/name",
                "/fields/2/value",
                "/fields/3/name",
                "/login/totp",
                "/login/uri",
                "/login/uris/0/uri",
                "/login/uris/1/uri",
                "/login/username",
                "/name",
                "/passwordHistory/0/password",
                "/passwordHistory/1/password",
            ],
            "{what}: what nobody can read any more"
        );
        settle();
        assert!(v.entry(&own_key).is_err(), "{what}: the client reads it");
        assert!(
            v.list().is_err(),
            "{what}: one name that can't be read doesn't stop the client's list"
        );
    });
}

// ---------- whole runs ----------

/// A site and the username for it. No other test of the shared account has
/// the same username, so none of its logins is a candidate here.
struct Site {
    host: String,
    origin: String,
    username: String,
}

impl Site {
    fn new(key: &str, kind: ClientKind) -> Self {
        let host = format!("{key}.{kind:?}.example.com").to_lowercase();
        Self {
            origin: format!("https://{host}"),
            username: format!("{key}-{kind:?}@example.test").to_lowercase(),
            host,
        }
    }

    /// Name of the entry that `seed` makes.
    fn entry(&self) -> String {
        format!("Entry of {}", self.host)
    }

    /// Puts a login for the site on the server.
    fn seed(&self, account: &Account, notes: Option<&str>, extras: &LoginExtras<'_>) -> String {
        self.with_login(OLD_PASSWORD, notes, |login| {
            account.add_login_with(login, extras).expect("seed a login")
        })
    }

    fn with_login<R>(
        &self,
        password: &str,
        notes: Option<&str>,
        f: impl FnOnce(&NewLogin<'_>) -> R,
    ) -> R {
        f(&NewLogin {
            name: &self.entry(),
            username: Some(&self.username),
            password: Some(password),
            totp: FULL_LOGIN.totp,
            notes,
            uris: &[
                (&self.origin, mt::HOST),
                (r"^https://full\.example\.(net|org)/", mt::REGEX),
            ],
        })
    }

    /// A sign-up page with the focus in the password field.
    fn browser(&self) -> SimBrowser {
        let fields = vec![
            SimField::text("username"),
            SimField::password("password"),
            SimField::password("repeat"),
            SimField::button("submit"),
        ];
        let b = SimBrowser::new(SimPage::new(&format!("{}/join", self.origin), fields, 1));
        // The client's agent needs the time between two looks at the vault.
        b.with(|s| s.real_pauses = true);
        b
    }

    /// Every login with this username on the server.
    fn logins(&self, account: &Account) -> Vec<Value> {
        let mut items = account.items().expect("items on the server");
        items.retain(|item| {
            let username = account.read(item, "/login/username");
            username.expect("a readable username").as_deref() == Some(self.username.as_str())
        });
        items
    }

    /// The only login with this username, as `add` makes it. Returns its ID.
    fn assert_one_new_login(&self, account: &Account, password: &str, what: &str) -> String {
        let logins = self.logins(account);
        let [item] = logins.as_slice() else {
            panic!("{what}: {} times on the server", logins.len());
        };
        self.assert_new_login(account, item, &self.host, password, what)
    }

    fn assert_new_login(
        &self,
        account: &Account,
        item: &Value,
        name: &str,
        password: &str,
        what: &str,
    ) -> String {
        for (path, expected) in [
            ("/name", name),
            ("/login/username", &self.username),
            ("/login/password", password),
            ("/login/uris/0/uri", &self.origin),
        ] {
            assert_eq!(
                account.read(item, path),
                Ok(Some(expected.to_string())),
                "{what}: {path}"
            );
        }
        item["id"].as_str().expect("id").to_string()
    }
}

/// The adapter with `data/wrapped-client.sh` between it and the real client.
struct Wrapped {
    vault: CliVault,
    dir: tempfile::TempDir,
}

impl Wrapped {
    fn new(p: &ClientProfile, mode: &str) -> Self {
        let real = p.vault();
        let dir = tempfile::tempdir().expect("folder for the wrapper");
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/wrapped-client.sh");
        let mut vault = CliVault::new(p.kind, script)
            .with_env("REAL_CLIENT", real.resolved_program())
            .with_env("WRAPPER_MODE", mode)
            .with_env("WRAPPER_DIR", dir.path());
        for (name, value) in real.envs() {
            vault = vault.with_env(name, value);
        }
        Self { vault, dir }
    }

    /// The name of every command that ran, in order.
    fn calls(&self) -> Vec<String> {
        let calls = std::fs::read_to_string(self.dir.path().join("calls")).expect("calls");
        calls.lines().map(str::to_string).collect()
    }

    /// The commands among them that change the vault.
    fn writes(&self) -> Vec<String> {
        let mut calls = self.calls();
        calls.retain(|c| c == "add" || c == "edit");
        calls
    }
}

/// One run of "Save a login...". The background sync that a change sets off
/// is over when this returns.
fn save(b: &SimBrowser, v: &CliVault, ui: &SimSaveUi<'_>) -> SaveOutcome {
    let out = test_engine().on_save(b, v, &SimPicker::escape(), ui);
    settle();
    out
}

fn notice(b: &SimBrowser) -> String {
    let notices = b.with(|s| s.notices.clone());
    let [notice] = notices.as_slice() else {
        panic!("not one notice: {notices:?}");
    };
    notice.clone()
}

/// Saves a password for an entry that mustn't be edited. The entry has to stay
/// byte for byte as it was, with a new login next to it.
fn assert_left_alone(
    account: &Account,
    client: &Wrapped,
    site: &Site,
    id: &str,
    why: &str,
    what: &str,
) {
    let before = account.raw_item(id).expect("item before");
    let b = site.browser();
    let ui = SimSaveUi::typing(&b, &site.username, NEW_PASSWORD);
    let out = save(&b, &client.vault, &ui);

    match ui.last_confirm().kind {
        SaveKind::NotEditable { entry, why: said } => {
            assert_eq!(entry, site.entry(), "{what}");
            assert!(said.contains(why), "{what}: {said}");
        }
        other => panic!("{what}: {other:?}"),
    }
    assert_eq!(
        account.raw_item(id).expect("item after"),
        before,
        "{what}: the entry changed"
    );
    assert_eq!(client.writes(), ["add"], "{what}");

    let logins = site.logins(account);
    assert_eq!(logins.len(), 2, "{what}: logins on the server");
    let new = logins.iter().find(|item| item["id"] != id);
    let name = format!("{} (new password)", site.host);
    let new_id = site.assert_new_login(
        account,
        new.expect("a login with another ID"),
        &name,
        NEW_PASSWORD,
        what,
    );
    assert_eq!(
        out,
        SaveOutcome::Saved {
            id: new_id,
            host: site.host.clone(),
            page: PageFill::NotMeant,
        },
        "{what}"
    );
}

#[test]
fn save_074_a_whole_run_changes_only_the_password() {
    each_client("save_074", |server, kind| {
        let (account, _turn) = shared(server);
        let site = Site::new("update", kind);
        let folder = account.add_folder("Whole runs").expect("folder");
        let id = site.seed(
            account,
            Some(NOTES),
            &LoginExtras {
                fields: FULL_FIELDS,
                history: FULL_HISTORY,
                folder: Some(&folder),
                favorite: true,
                ..Default::default()
            },
        );
        let p = login(server, kind, account);
        settle();
        let what = format!("{kind:?}");
        let before = account.item(&id).expect("item before");

        let b = site.browser();
        // Usernames are compared without letter case.
        let ui = SimSaveUi::typing(&b, &site.username.to_uppercase(), NEW_PASSWORD);
        let out = save(&b, &p.vault(), &ui);
        assert_eq!(
            out,
            SaveOutcome::Updated {
                id: id.clone(),
                entry: site.entry(),
                page: PageFill::NotMeant,
            },
            "{what}"
        );

        let after = account.item(&id).expect("item after");
        assert_eq!(changed_paths(&before, &after), UPDATED, "{what}");
        assert_eq!(account.unreadable(&after), [""; 0], "{what}");
        assert_eq!(account.read(&after, "/notes"), Ok(Some(NOTES.into())));
        assert_password_and_history(account, &before, &after, &what);
        assert_eq!(site.logins(account).len(), 1, "{what}: no second login");
    });
}

#[test]
fn save_075_076_no_proof_from_the_local_file_means_no_edit() {
    each_client("save_075_076", |server, kind| {
        let (account, _turn) = shared(server);
        let cases = ["hides-file", "old-file"].map(|mode| {
            let site = Site::new(mode, kind);
            let id = site.seed(account, Some(NOTES), &LoginExtras::default());
            (mode, site, id)
        });
        let p = login(server, kind, account);
        settle();
        for (mode, site, id) in &cases {
            let client = Wrapped::new(&p, mode);
            let what = format!("{kind:?}, {mode}");
            assert_left_alone(account, &client, site, id, "can't tell", &what);
        }
    });
}

#[test]
fn save_080_a_generated_password_is_the_same_in_the_vault_and_on_the_page() {
    each_client("save_080", |server, kind| {
        let (account, _turn) = shared(server);
        let site = Site::new("generated", kind);
        let p = login(server, kind, account);
        settle();
        let b = site.browser();
        let ui = SimSaveUi::generating(&b, &site.username);
        let out = save(&b, &p.vault(), &ui);

        let what = format!("{kind:?}");
        let password = b.value("password");
        assert_eq!(password.chars().count(), 20, "{what}");
        assert!(b.value("repeat") == password, "{what}: the repeat field");
        let id = site.assert_one_new_login(account, &password, &what);
        assert_eq!(
            out,
            SaveOutcome::Saved {
                id,
                host: site.host.clone(),
                page: PageFill::Both,
            },
            "{what}"
        );
    });
}

#[test]
fn save_083_a_run_that_cant_look_says_so() {
    each_client("save_083", |server, kind| {
        let (account, _turn) = shared(server);
        let p = login(server, kind, account);
        settle();
        // The second one leaves the client locked, so it comes last.
        for mode in ["gone-after", "locks-after"] {
            let what = format!("{kind:?}, {mode}");
            let site = Site::new(mode, kind);
            let client = Wrapped::new(&p, mode);
            let b = site.browser();
            let ui = SimSaveUi::typing(&b, &site.username, NEW_PASSWORD);
            let out = save(&b, &client.vault, &ui);
            assert_eq!(out, SaveOutcome::Uncertain { entry: None }, "{what}");
            assert!(notice(&b).contains("may have been saved"), "{what}");
            assert_eq!(client.writes(), ["add"], "{what}");
            site.assert_one_new_login(account, NEW_PASSWORD, &what);

            assert!(!client.calls().contains(&"unlock".into()), "{what}");
            let expected = match mode {
                "locks-after" => VaultStatus::Locked,
                _ => VaultStatus::Unlocked,
            };
            assert_eq!(p.vault().status(), Ok(expected), "{what}");
        }
    });
}

#[test]
fn save_084_an_update_that_loses_the_notes_is_noticed() {
    each_client("save_084", |server, kind| {
        let (account, _turn) = shared(server);
        let site = Site::new("loses-notes", kind);
        let id = site.seed(account, Some(NOTES), &LoginExtras::default());
        let p = login(server, kind, account);
        settle();
        let what = format!("{kind:?}");
        let before = account.item(&id).expect("item before");

        let client = Wrapped::new(&p, "loses-notes");
        let b = site.browser();
        let ui = SimSaveUi::typing(&b, &site.username, NEW_PASSWORD);
        let out = save(&b, &client.vault, &ui);
        let entry = site.entry();
        assert!(notice(&b).contains(&entry), "{what}");
        assert_eq!(out, SaveOutcome::CheckEntry { entry }, "{what}");
        assert_eq!(client.writes(), ["edit"], "{what}");

        let after = account.item(&id).expect("item after");
        assert!(after["notes"].is_null(), "{what}: the wrapper drops them");
        assert_password_and_history(account, &before, &after, &what);
    });
}

#[test]
fn save_113_entries_that_mustnt_be_edited_stay_as_they_are() {
    let full = LoginExtras {
        fields: FULL_FIELDS,
        history: FULL_HISTORY,
        ..Default::default()
    };
    let own_key = LoginExtras {
        own_key: true,
        passkey: true,
        ..full
    };
    let asks_password = LoginExtras {
        asks_password: true,
        ..full
    };
    let codes = "wfnote-codes\n# recovery codes\nwfnote-last";
    // What it is, its notes, and what the confirm says about it.
    let entries = [
        ("own-key", own_key, NOTES, "its own encryption key"),
        ("asks-password", asks_password, NOTES, "master password"),
        ("hash-notes", full, codes, "change its notes"),
    ];
    each_client("save_113", |server, kind| {
        let (account, _turn) = shared(server);
        let seeded = entries.map(|(key, extras, notes, why)| {
            let site = Site::new(key, kind);
            let id = site.seed(account, Some(notes), &extras);
            (key, site, id, why)
        });
        let p = login(server, kind, account);
        settle();
        for (key, site, id, why) in &seeded {
            let what = format!("{kind:?}, {key}");
            let client = Wrapped::new(&p, "works");
            assert_left_alone(account, &client, site, id, why, &what);
            // Reading an entry that asks for the master password would open
            // the client's dialog.
            let calls = client.calls();
            let was_read = calls.iter().take_while(|c| *c != "add").any(|c| c == "get");
            assert_eq!(was_read, *key != "asks-password", "{what}: {calls:?}");
        }
    });
}

#[test]
fn save_114_a_change_made_elsewhere_isnt_overwritten() {
    const ELSEWHERE: &str = "wfsecret-elsewhere";
    const ELSEWHERE_NOTES: &str = "wfnote-elsewhere";
    each_client("save_114", |server, kind| {
        let (account, _turn) = shared(server);
        let before_start = Site::new("before-start", kind);
        let while_open = Site::new("while-open", kind);
        let seed = |site: &Site| site.seed(account, Some(NOTES), &LoginExtras::default());
        let (first, second) = (seed(&before_start), seed(&while_open));

        // The server tells the client's agent about a change, and the agent
        // then syncs by itself. While the client is cut off it hears nothing,
        // so only wardenfill's own sync can bring the change.
        let proxy = Proxy::start(&host_port(server)).expect("proxy");
        let p = login(&proxy.url(), kind, account);
        settle();
        let v = p.vault();
        let change_elsewhere = |site: &Site, id: &str| {
            proxy.set_up(false);
            let extras = LoginExtras {
                history: &[("2026-03-04T05:06:07.000000Z", OLD_PASSWORD)],
                ..Default::default()
            };
            site.with_login(ELSEWHERE, Some(ELSEWHERE_NOTES), |login| {
                account.replace_login(id, login, &extras).expect("change")
            });
            let known = v.entry(id).expect("the client's own copy");
            assert_eq!(
                text(&known.password),
                Some(OLD_PASSWORD),
                "{kind:?}: the client knows of the change already"
            );
            proxy.set_up(true);
        };

        // Before the start: the update builds on the change.
        let what = format!("{kind:?}, before the start");
        change_elsewhere(&before_start, &first);
        let changed = account.item(&first).expect("item with the change");
        let b = before_start.browser();
        let ui = SimSaveUi::typing(&b, &before_start.username, NEW_PASSWORD);
        let out = save(&b, &v, &ui);
        assert!(
            matches!(&out, SaveOutcome::Updated { id, .. } if *id == first),
            "{what}: {out:?}"
        );
        let after = account.item(&first).expect("item after");
        assert_eq!(changed_paths(&changed, &after), UPDATED, "{what}");
        assert_password_and_history(account, &changed, &after, &what);
        for (path, expected) in [
            ("/notes", ELSEWHERE_NOTES),
            ("/passwordHistory/0/password", ELSEWHERE),
            ("/passwordHistory/1/password", OLD_PASSWORD),
        ] {
            assert_eq!(
                account.read(&after, path),
                Ok(Some(expected.into())),
                "{what}: {path}"
            );
        }

        // While the confirm is open: nothing is saved.
        let what = format!("{kind:?}, while the confirm is open");
        let changed = RefCell::new(None);
        let b = while_open.browser();
        let ui = SimSaveUi::typing(&b, &while_open.username, NEW_PASSWORD).while_open(|window| {
            if window == Window::Confirm {
                change_elsewhere(&while_open, &second);
                let raw = account.raw_item(&second).expect("item with the change");
                changed.replace(Some(raw));
            }
        });
        let out = save(&b, &v, &ui);
        assert!(
            matches!(ui.last_confirm().kind, SaveKind::Update { .. }),
            "{what}"
        );
        assert!(matches!(out, SaveOutcome::Refused(_)), "{what}: {out:?}");
        assert_eq!(
            notice(&b),
            "The vault changed in the meantime. Nothing was saved.",
            "{what}"
        );
        let after = account.raw_item(&second).expect("item after");
        assert_eq!(changed.borrow().as_ref(), Some(&after), "{what}");
        assert_eq!(while_open.logins(account).len(), 1, "{what}");
    });
}

#[test]
fn save_115_a_client_that_fails_is_reported_truthfully() {
    each_client("save_115", |server, kind| {
        let (account, _turn) = shared(server);
        // The way it fails, and whether there is an entry to update.
        let cases = [
            ("fails-after", false),
            ("fails-before", false),
            ("fails-after", true),
            ("fails-before", true),
        ]
        .map(|(mode, update)| {
            let key = format!("{mode}-{}", if update { "edit" } else { "add" });
            let site = Site::new(&key, kind);
            let id = update.then(|| site.seed(account, Some(NOTES), &LoginExtras::default()));
            (mode, site, id)
        });
        let p = login(server, kind, account);
        settle();
        for (mode, site, old) in &cases {
            let what = format!("{kind:?}, {}", site.host);
            let saves = *mode == "fails-after";
            let before = old.as_ref().map(|id| account.item(id).expect("before"));
            let client = Wrapped::new(&p, mode);
            let b = site.browser();
            let ui = SimSaveUi::typing(&b, &site.username, NEW_PASSWORD);
            let out = save(&b, &client.vault, &ui);

            let command = if old.is_some() { "edit" } else { "add" };
            assert_eq!(client.writes(), [command], "{what}: one write");
            let answers: Vec<SaveAnswer> = ui.agreed.borrow().iter().map(|(_, a)| *a).collect();
            let answer = match old {
                Some(_) => SaveAnswer::Update,
                None => SaveAnswer::New,
            };
            assert_eq!(answers, [answer], "{what}");

            let logins = site.logins(account);
            let expected = usize::from(saves || old.is_some());
            assert_eq!(logins.len(), expected, "{what}: logins on the server");
            if !saves {
                assert_eq!(out, SaveOutcome::NotSaved, "{what}");
                assert!(notice(&b).contains("Nothing was saved"), "{what}");
                let now = old.as_ref().map(|id| account.item(id).expect("item after"));
                assert_eq!(now, before, "{what}: the entry changed");
                continue;
            }
            match (old, &before) {
                (Some(id), Some(before)) => {
                    assert_eq!(
                        out,
                        SaveOutcome::Updated {
                            id: id.clone(),
                            entry: site.entry(),
                            page: PageFill::NotMeant,
                        },
                        "{what}"
                    );
                    let after = account.item(id).expect("item after");
                    assert_eq!(changed_paths(before, &after), UPDATED, "{what}");
                    assert_password_and_history(account, before, &after, &what);
                }
                _ => {
                    let id = site.assert_one_new_login(account, NEW_PASSWORD, &what);
                    assert_eq!(
                        out,
                        SaveOutcome::Saved {
                            id,
                            host: site.host.clone(),
                            page: PageFill::NotMeant,
                        },
                        "{what}"
                    );
                    assert!(notice(&b).starts_with("Saved a new login"), "{what}");
                }
            }
        }
    });
}

// ---------- the README ----------

/// The commands between the README's two markers, one for each line.
fn readme_commands() -> Vec<&'static str> {
    const README: &str = include_str!("../../../README.md");
    let block = README
        .split_once("<!-- save_116: start.")
        .and_then(|(_, rest)| rest.split_once("```sh\n"))
        .and_then(|(_, rest)| rest.split_once("```\n<!-- save_116: end -->"))
        .map(|(block, _)| block)
        .expect("the README has the commands between the markers");
    block.lines().filter(|line| !line.is_empty()).collect()
}

#[test]
fn save_116_the_readmes_commands_run_as_written() {
    // Outside the closure, so that it is checked without a server too.
    let commands = readme_commands();
    assert_eq!(commands.len(), 3, "{commands:?}");
    each_client("save_116", |server, kind| {
        // The README's names are the same for both clients, so each client gets
        // an account of its own.
        let account = new_account(server);
        let site = Site {
            host: "shop.example.com".into(),
            origin: "https://shop.example.com".into(),
            username: "alice@example.com".into(),
        };
        let p = login(server, kind, &account);
        settle();
        let v = p.vault();
        for password in [OLD_PASSWORD, NEW_PASSWORD] {
            let b = site.browser();
            let ui = SimSaveUi::typing(&b, &site.username, password);
            let out = save(&b, &v, &ui);
            let expected = match password {
                OLD_PASSWORD => matches!(out, SaveOutcome::Saved { .. }),
                _ => matches!(out, SaveOutcome::Updated { .. }),
            };
            assert!(expected, "{kind:?}: {out:?}");
        }

        // The client by its name, as in a terminal.
        let program = v.resolved_program();
        let mut path = vec![program.parent().expect("the client's folder").to_path_buf()];
        path.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        let path = std::env::join_paths(path).expect("PATH");
        let printed: Vec<String> = commands
            .iter()
            .map(|command| {
                // The only change, and the README names it.
                let command = match kind {
                    ClientKind::Bwx => command.to_string(),
                    ClientKind::Rbw => command.replacen("bwx", "rbw", 1),
                };
                let out = std::process::Command::new("sh")
                    .args(["-c", &command])
                    .envs(v.envs().iter().map(|(k, v)| (k, v)))
                    .env("PATH", &path)
                    .stdin(Stdio::null())
                    .output()
                    .expect("run sh");
                assert!(
                    out.status.success(),
                    "{command}: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
                String::from_utf8(out.stdout).expect("text")
            })
            .collect();

        // What the README says about the second and the third.
        assert_eq!(
            printed[1],
            format!(
                "{NEW_PASSWORD}\nUsername: {}\nURI: {}\n",
                site.username, site.origin
            ),
            "{kind:?}: the entry"
        );
        let history: Vec<&str> = printed[2].lines().collect();
        let [before] = history.as_slice() else {
            panic!("{kind:?}: not one password before: {history:?}");
        };
        assert!(
            before.ends_with(&format!(": {OLD_PASSWORD}")),
            "{kind:?}: {before}"
        );
    });
}
