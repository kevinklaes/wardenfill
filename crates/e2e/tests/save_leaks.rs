//! SAVE-100 and SAVE-101: saving a login leaves no password and no notes
//! behind. The test starts itself again as a process of its own, with an
//! empty environment and empty folders, and does every kind of run there with
//! all logging on. Then it searches everything that came out: the log, what
//! the user saw, the clipboard, every file, and the arguments and environment
//! that the vault client got.
//!
//! Two vaults take part: `SaveVault`, which can fail in every way, and the
//! real adapter with a stand-in for the client (`data/saving-client.sh`). The
//! folders named `server` stand for the server and the client's stdin, where
//! the secrets belong. They are the only thing that isn't searched.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

use serde_json::json;
use wardenfill_core::engine::SaveOutcome;
use wardenfill_core::platform::Platform;
use wardenfill_core::save::SaveUi;
use wardenfill_core::save_model::Key;
use wardenfill_core::vault::{EditBlock, Vault};
use wardenfill_e2e::savevault::{OnWrite, SaveVault, Stored};
use wardenfill_e2e::sim::{
    test_engine, Press, SimBrowser, SimField, SimPage, SimPicker, SimSaveUi, Window,
};
use wardenfill_vault::{CliVault, ClientKind};

const ORIGIN: &str = "https://shop.example.com";
const OLD: &str = "wfsecret-old";
const NEW: &str = "wfsecret-new";
const NOTES: &str = "wfnote-first line\n\nwfnote-last line";
/// Every invented secret starts with one of these, and so does everything
/// that a client says when it fails.
const MARKS: [&str; 3] = ["wfsecret", "wfnote", "wfclient"];

const ID: &str = "11111111-1111-4111-8111-111111111111";
const NEW_ID: &str = "22222222-2222-4222-8222-222222222222";

/// The folder of the process that does the runs. Only that process has it.
const FOLDER: &str = "WF_LEAKS_FOLDER";
/// Leaks something into every place instead, to test the search.
const PLANT: &str = "WF_LEAKS_PLANT";

// ---------- the search ----------

/// Everything that came out of the runs.
struct Traces {
    /// By place: "log", "output", "file names", or the path of a file.
    places: BTreeMap<String, String>,
    /// The passwords that wardenfill made.
    generated: Vec<String>,
}

impl Traces {
    /// Where `text` is.
    fn find(&self, text: &str) -> Vec<String> {
        self.places
            .iter()
            .filter(|(_, said)| said.contains(text))
            .map(|(place, _)| place.clone())
            .collect()
    }

    /// Where any secret is. A generated password counts from 8 characters on,
    /// which is what is typed at a time.
    fn leaks(&self) -> Vec<String> {
        let marks = MARKS.iter().map(|m| m.to_string());
        let pieces = self.generated.iter().flat_map(|password| {
            let chars: Vec<char> = password.chars().collect();
            let pieces: Vec<String> = chars.windows(8).map(|w| w.iter().collect()).collect();
            pieces
        });
        let mut found: Vec<String> = marks.chain(pieces).flat_map(|s| self.find(&s)).collect();
        found.sort();
        found.dedup();
        found
    }

    /// The files of this name, one for each run with the stand-in client.
    fn files(&self, name: &str) -> Vec<&str> {
        self.places
            .iter()
            .filter(|(place, _)| place.ends_with(&format!("/{name}")))
            .map(|(_, text)| text.as_str())
            .collect()
    }
}

/// Reads all files below `dir`: what is in a folder named `server` into
/// `secret`, and the rest into `places`.
fn read_all(
    root: &Path,
    dir: &Path,
    places: &mut BTreeMap<String, String>,
    secret: &mut BTreeMap<String, String>,
) {
    for item in std::fs::read_dir(dir).unwrap() {
        let path = item.unwrap().path();
        let name = path.strip_prefix(root).unwrap();
        let name = format!("/{}", name.to_string_lossy());
        if path.is_dir() {
            read_all(root, &path, places, secret);
        } else {
            let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
            if name.contains("/server/") {
                secret.insert(name, text);
            } else {
                // A name can give something away too.
                let names = places.entry("file names".into()).or_default();
                names.push_str(&name);
                names.push('\n');
                places.insert(name, text);
            }
        }
    }
}

/// Does the runs in a process of their own.
fn traces(plant: bool) -> Traces {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for folder in ["home", "tmp", "work", "server"] {
        std::fs::create_dir(root.join(folder)).unwrap();
    }
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args(["--exact", "in_a_process_of_its_own", "--nocapture"])
        .current_dir(root.join("work"))
        // The real environment has no place in a file.
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", root.join("home"))
        .env("TMPDIR", root.join("tmp"))
        .env(FOLDER, root);
    if plant {
        child.env(PLANT, "1");
    }
    let out = child.output().unwrap();
    let log = String::from_utf8_lossy(&out.stderr).into_owned();
    let output = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "{output}\n{log}");
    assert!(output.contains("1 passed"), "{output}");

    let mut places = BTreeMap::from([("log".into(), log), ("output".into(), output)]);
    let mut secret = BTreeMap::new();
    read_all(root, root, &mut places, &mut secret);
    let generated = secret
        .iter()
        .filter(|(name, _)| name.ends_with("/generated"))
        .flat_map(|(_, text)| text.lines().map(String::from))
        .collect();
    Traces { places, generated }
}

static RUNS: LazyLock<Traces> = LazyLock::new(|| traces(false));

#[test]
fn save_100_no_trace_of_a_secret() {
    let t = &*RUNS;
    // The runs were there, and the log is on.
    for (place, says) in [
        ("log", "DEBUG"),
        ("log", "save outcome: updated"),
        ("log", "vault client: edit"),
        ("output", "Saved a new login for shop.example.com"),
        ("output", "may have been saved"),
        ("output", "Nothing was saved"),
        ("output", "clipboard: None"),
    ] {
        assert!(t.places[place].contains(says), "no {says:?} in the {place}");
    }
    assert!(t.generated.len() > 10);
    assert!(t.generated.iter().all(|p| p.chars().count() == 20));

    assert_eq!(t.leaks(), Vec::<String>::new());
}

#[test]
fn save_101_arguments_and_environment_of_the_client() {
    let args = RUNS.files("args");
    let env = RUNS.files("env");
    assert_eq!(args.len(), CLIENT_RUNS);
    assert_eq!(env.len(), CLIENT_RUNS);
    // All that a write says on the command line.
    let add = format!("<add><--uri><{ORIGIN}><--><shop.example.com><alice>");
    let edit = format!("<edit><--><{ID}>");
    let writes: Vec<&str> = args
        .iter()
        .flat_map(|calls| calls.lines())
        .filter(|call| call.starts_with("<add>") || call.starts_with("<edit>"))
        .collect();
    assert!(writes.contains(&add.as_str()));
    assert!(writes.contains(&edit.as_str()));
    assert!(writes.iter().all(|call| *call == add || *call == edit));
    assert!(env.iter().all(|vars| vars.contains("STAND_IN=")));

    let found = RUNS.leaks();
    let in_a_call = |place: &&String| place.ends_with("/args") || place.ends_with("/env");
    assert_eq!(found.iter().find(in_a_call), None);
}

/// Without this, a search that finds nothing would say little.
#[test]
fn the_search_finds_what_is_planted() {
    let t = traces(true);
    for (what, place) in [
        ("log", "log"),
        ("notice", "output"),
        ("error", "output"),
        ("clipboard", "output"),
        ("work", "/work/planted"),
        ("name", "file names"),
        ("temp", "/tmp/planted"),
        ("home", "/home/planted"),
        ("argument", "/planted/args"),
        ("environment", "/planted/env"),
    ] {
        let found = t.find(&format!("wfsecret-planted-{what}"));
        assert!(found.iter().any(|p| p == place), "{what}: {found:?}");
        assert!(t.leaks().iter().any(|p| p == place), "{what}");
    }
    // Eight characters of a generated password are enough.
    let only_generated = Traces {
        places: BTreeMap::from([("log".into(), "typed Pl4nted! now".into())]),
        generated: vec!["xx-Pl4nted!-yy".into()],
    };
    assert_eq!(only_generated.leaks(), ["log"]);
}

// ---------- the runs ----------

struct Stderr;
impl log::Log for Stderr {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        let _ = writeln!(
            std::io::stderr(),
            "{} {} {}",
            r.level(),
            r.target(),
            r.args()
        );
    }
    fn flush(&self) {}
}

/// Not a test by itself: `traces` starts it.
#[test]
fn in_a_process_of_its_own() {
    let Some(root) = std::env::var_os(FOLDER).map(PathBuf::from) else {
        return;
    };
    log::set_logger(&Stderr).unwrap();
    log::set_max_level(log::LevelFilter::Trace);
    if std::env::var_os(PLANT).is_some() {
        return plant_everywhere(&root);
    }
    let mut generated = in_memory();
    generated.extend(with_a_client(&root));
    std::fs::write(root.join("server/generated"), generated.join("\n")).unwrap();
}

/// Puts out everything that a user, or somebody at their Mac, could see. Not
/// what is in the page's fields, which is where the password goes.
fn show(b: &SimBrowser, out: &SaveOutcome) {
    println!("outcome: {out:?}");
    println!("message: {:?}", out.message());
    b.with(|s| {
        println!("notices: {:?}", s.notices);
        println!("clipboard: {:?}", s.clipboard);
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Typed,
    Generated,
}
const WAYS: [Way; 2] = [Way::Typed, Way::Generated];

fn browser() -> SimBrowser {
    let fields = vec![
        SimField::text("username"),
        SimField::password("password"),
        SimField::password("repeat"),
    ];
    SimBrowser::new(SimPage::new("https://shop.example.com/join", fields, 1))
}

fn user(b: &SimBrowser, way: Way) -> SimSaveUi<'_> {
    match way {
        Way::Typed => SimSaveUi::typing(b, "alice", NEW),
        Way::Generated => SimSaveUi::generating(b, "alice"),
    }
}

/// One run, with everything shown that the windows had in them.
fn save(b: &SimBrowser, v: &dyn Vault, ui: &SimSaveUi) -> SaveOutcome {
    let out = test_engine().on_save(b, v, &SimPicker::escape(), ui);
    show(b, &out);
    println!("requests: {:?}", ui.requests.borrow());
    println!("choices: {:?}", ui.choices.borrow());
    for confirm in ui.confirms.borrow().iter() {
        println!("confirm: {confirm:?}");
        println!("{} {:?}", confirm.question(), confirm.warnings());
    }
    println!("interrupted: {}", ui.interrupted());
    out
}

/// Runs that end in every way. Returns the generated passwords.
fn in_memory() -> Vec<String> {
    let full = || Stored::full(ID, ORIGIN, "alice", OLD);
    let vaults = || {
        [
            vec![],
            vec![full()],
            vec![full(), full().with_notes("# wfnote-codes")]
                .into_iter()
                .enumerate()
                .map(|(i, e)| Stored {
                    id: format!("{ID}{i}"),
                    ..e
                })
                .collect(),
            vec![full().blocked(EditBlock::OwnKey)],
            vec![full().with_notes("# wfnote-codes")],
            vec![Stored {
                unreadable: true,
                ..full()
            }],
        ]
    };
    let mut generated = Vec::new();
    // Every password that was handed to the vault.
    let mut keep = |way: Way, v: &SaveVault| {
        use wardenfill_e2e::savevault::Write::{Add, SetPassword};
        for write in v.writes() {
            let (Add { password, .. } | SetPassword { password, .. }) = write;
            if way == Way::Generated {
                generated.push(password);
            } else {
                assert_eq!(password, NEW);
            }
        }
    };
    const FIRST: &[Press] = &[Press::Key(Key::Click(0))];
    const ESCAPE: &[Press] = &[Press::Key(Key::Escape)];
    for way in WAYS {
        for entries in vaults() {
            for what in [
                OnWrite::Works,
                OnWrite::FailsBefore,
                OnWrite::FailsAfter,
                OnWrite::LosesServer { saved: true },
                OnWrite::LosesServer { saved: false },
                OnWrite::ThenLocks,
                OnWrite::SavesNothing,
            ] {
                let b = browser();
                let v = SaveVault::new(entries.clone()).on_write(what);
                save(&b, &v, &user(&b, way).pressing(Window::Choice, FIRST));
                assert_eq!(v.writes().len(), 1);
                keep(way, &v);
            }
            // Cancelled, left open, and closed by a lock.
            for window in [Window::Form, Window::Confirm] {
                for presses in [ESCAPE, &[]] {
                    let b = browser();
                    let v = SaveVault::new(entries.clone());
                    let ui = user(&b, way)
                        .pressing(Window::Choice, FIRST)
                        .pressing(window, presses);
                    save(&b, &v, &ui);
                    assert_eq!(v.writes(), []);
                }
                let b = browser();
                let v = SaveVault::new(entries.clone());
                let interrupted = std::rc::Rc::new(std::cell::Cell::new(false));
                let mut ui = user(&b, way)
                    .pressing(Window::Choice, FIRST)
                    .while_open(|w| interrupted.set(w == window));
                ui.interrupted = interrupted.clone();
                save(&b, &v, &ui);
                assert_eq!(v.writes(), []);
            }
            // It reads back differently.
            let b = browser();
            let v = SaveVault::new(entries.clone())
                .mangling(|e| e.password = Some("wfsecret-other".into()));
            save(&b, &v, &user(&b, way).pressing(Window::Choice, FIRST));
            keep(way, &v);
            // The server can't be reached.
            let b = browser();
            let v = SaveVault::new(entries.clone());
            v.set_offline(true);
            save(&b, &v, &user(&b, way));
        }
        // Already saved.
        let b = browser();
        let v = SaveVault::new([Stored::full(ID, ORIGIN, "alice", NEW)]);
        save(&b, &v, &user(&b, way));
        keep(way, &v);
        // The typing stops in either field.
        for after in [8, 24] {
            let b = browser();
            b.with(|s| s.steal_focus_after = Some(after));
            let v = SaveVault::new([]);
            save(&b, &v, &user(&b, way));
            keep(way, &v);
        }
    }
    generated
}

/// `with_a_client` starts this many runs.
const CLIENT_RUNS: usize = 20;

/// Runs with the real adapter and a stand-in for the client. Returns the
/// generated passwords.
fn with_a_client(root: &Path) -> Vec<String> {
    let mut generated = Vec::new();
    let mut runs = 0;
    for kind in [ClientKind::Bwx, ClientKind::Rbw] {
        for way in WAYS {
            for update in [false, true] {
                for end in ["works", "before", "after", "cancelled"] {
                    // The clients differ in nothing that these runs could see.
                    if kind == ClientKind::Rbw && end != "works" {
                        continue;
                    }
                    runs += 1;
                    let dir = root.join(format!("run-{runs}"));
                    let v = stand_in(&dir, kind, update, end);
                    let b = browser();
                    let mut ui = user(&b, way);
                    if end == "cancelled" {
                        ui = ui.pressing(Window::Confirm, &[Press::Key(Key::Escape)]);
                    }
                    let out = save(&b, &v, &ui);
                    let as_expected = match end {
                        "cancelled" => out == SaveOutcome::Cancelled,
                        "before" => out == SaveOutcome::NotSaved,
                        _ if update => matches!(out, SaveOutcome::Updated { .. }),
                        _ => matches!(out, SaveOutcome::Saved { .. }),
                    };
                    assert!(as_expected, "run {runs}, {kind:?}, {end}");

                    // The secrets did arrive, through stdin.
                    let got = |name| std::fs::read_to_string(dir.join("server").join(name)).ok();
                    let notes = match (end, update) {
                        ("cancelled", _) => None,
                        (_, false) => Some(String::new()),
                        (_, true) => Some(format!("\n{NOTES}\n")),
                    };
                    assert!(got("notes") == notes, "run {runs}: other notes");
                    match (got("password"), way) {
                        (None, _) => assert!(["before", "cancelled"].contains(&end)),
                        (Some(password), Way::Typed) => assert!(password == NEW),
                        (Some(password), Way::Generated) => {
                            assert!(b.value("repeat") == password);
                            generated.push(password);
                        }
                    }
                }
            }
        }
    }
    assert_eq!(runs, CLIENT_RUNS);
    generated
}

/// The client with a vault that has nothing in it, or one entry.
fn stand_in(dir: &Path, kind: ClientKind, update: bool, end: &str) -> CliVault {
    let server = dir.join("server");
    std::fs::create_dir_all(&server).unwrap();
    let put = |path: &str, text: &str| std::fs::write(dir.join(path), text).unwrap();

    let email = format!("{}@example.com", dir.file_name().unwrap().to_string_lossy());
    let (name, version) = match kind {
        ClientKind::Bwx => ("bwx", "bwx-cli 2.3.1\n"),
        ClientKind::Rbw => ("rbw", "rbw 1.15.0\n"),
    };
    // Where the client keeps its vault file, without a server's address.
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let caches = if cfg!(target_os = "macos") {
        home.join("Library/Caches")
    } else {
        home.join(".cache")
    };
    std::fs::create_dir_all(caches.join(name)).unwrap();
    let file = caches.join(name).join(format!("default:{email}.json"));
    put("where", file.to_str().unwrap());
    put("version", version);
    put(
        "config",
        &json!({"email": email, "base_url": null}).to_string(),
    );
    put(
        "fails",
        if ["before", "after"].contains(&end) {
            end
        } else {
            ""
        },
    );

    let entry = |id: &str, name: &str, password: &str| {
        let full = id == ID;
        let history = |list: &[&str]| -> Vec<_> {
            list.iter()
                .map(|p| json!({"last_used_date": "2026-01-02", "password": p}))
                .collect()
        };
        json!({
            "id": id, "name": name, "folder": null,
            "data": {
                "username": "alice", "password": password,
                "totp": full.then_some("wfsecret-totp"),
                "uris": [{"uri": ORIGIN, "match_type": null}],
            },
            "fields": if full {
                json!([{"name": "PIN", "value": "wfsecret-field", "type": "hidden"}])
            } else {
                json!([])
            },
            "notes": full.then_some(NOTES),
            "history": match (full, password == OLD) {
                (false, _) => history(&[]),
                (true, true) => history(&["wfsecret-older"]),
                (true, false) => history(&[OLD, "wfsecret-older"]),
            },
        })
        .to_string()
    };
    let list = |entries: &[(&str, &str)]| {
        let rows: Vec<_> = entries
            .iter()
            .map(|(id, name)| {
                json!({
                    "id": id, "name": name, "user": "alice", "folder": null,
                    "uris": [ORIGIN], "type": "Login",
                })
            })
            .collect();
        json!(rows).to_string()
    };
    let facts = |entries: &[(&str, &str)]| {
        let rows: Vec<_> = entries
            .iter()
            .map(|(id, _)| {
                json!({"id": id, "org_id": null, "key": null, "master_password_reprompt": 0})
            })
            .collect();
        json!({ "entries": rows }).to_string()
    };
    let (before, after) = if update {
        (vec![(ID, "My shop")], vec![(ID, "My shop")])
    } else {
        (vec![], vec![(NEW_ID, "shop.example.com")])
    };
    for (now, entries) in [("before", &before), ("after", &after)] {
        put(&format!("server/{now}.list"), &list(entries));
        put(&format!("server/{now}.file"), &facts(entries));
    }
    put("server/before.entry", &entry(ID, "My shop", OLD));
    let (id, name) = after[0];
    // The client puts the password in between.
    let written = entry(id, name, "PASSWORD");
    let (head, tail) = written.split_once("PASSWORD").unwrap();
    put("server/after.head", head);
    put("server/after.tail", tail);

    let program = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/saving-client.sh");
    CliVault::new(kind, program).with_env("STAND_IN", OsString::from(dir))
}

fn plant_everywhere(root: &Path) {
    log::debug!("wfsecret-planted-log");
    let b = browser();
    b.notify("wfsecret-planted-notice");
    b.set_clipboard_concealed("wfsecret-planted-clipboard", Default::default());
    show(&b, &SaveOutcome::Refused("wfsecret-planted-error".into()));

    std::fs::write("planted", "wfsecret-planted-work").unwrap();
    std::fs::write("wfsecret-planted-name", "").unwrap();
    std::fs::write(
        std::env::temp_dir().join("planted"),
        "wfsecret-planted-temp",
    )
    .unwrap();
    std::fs::write(root.join("home/planted"), "wfsecret-planted-home").unwrap();

    let v = stand_in(&root.join("planted"), ClientKind::Bwx, true, "works")
        .with_env("PLANTED", "wfsecret-planted-environment");
    let _ = v.entry("wfsecret-planted-argument");
}
