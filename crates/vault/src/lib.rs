//! Vault access through the `bwx` (or plain `rbw`) command-line client.
//!
//! The helper never talks to the server or holds vault keys. It runs the
//! client as a subprocess and reads its `--raw` JSON output:
//!
//! - `list --raw` for metadata (id, name, username, folder, URIs). The
//!   tested client versions don't include URI match types in this output,
//!   so the index marks them as unknown and the engine checks the real match
//!   types from `get --raw` once an item is picked.
//! - `get --raw <id>` for the picked login or card only.
//! - `code <id>` for TOTP.
//! - `add` and `edit -- <id>` to save a login. Passwords and notes go to the
//!   client's stdin only.
//!
//! Whether an entry can be edited comes from the client's local file (`store`).
//!
//! Client stdout is never logged. Stderr is only surfaced in error messages
//! for commands that neither print nor get secrets.

mod store;

use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use serde::{Deserialize, Deserializer};
use wardenfill_core::card::{CardIndex, CardMeta, CardSecret};
use wardenfill_core::matching::{LoginMeta, MatchType, SavedUri};
use wardenfill_core::save::notes_survive_edit;
use wardenfill_core::touchid::{Gate, TouchIdState};
use wardenfill_core::vault::{
    EditBlock, Entry, EntryField, LoginSecret, NewEntry, OldPassword, Vault, VaultError,
    VaultIndex, VaultStatus,
};
use zeroize::{Zeroize, Zeroizing};

/// Which client flavor is configured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientKind {
    Bwx,
    Rbw,
}

impl ClientKind {
    pub fn parse(s: &str) -> Self {
        if s.eq_ignore_ascii_case("rbw") {
            Self::Rbw
        } else {
            Self::Bwx
        }
    }

    /// The client's name in messages.
    fn name(self) -> &'static str {
        self.version_prefix().trim()
    }

    fn version_prefix(self) -> &'static str {
        match self {
            Self::Bwx => "bwx-cli ",
            Self::Rbw => "rbw ",
        }
    }

    /// Tested major.minor versions (VAULT-002).
    pub fn supported(self) -> &'static [(u32, u32)] {
        match self {
            Self::Bwx => &[(2, 3)],
            Self::Rbw => &[(1, 15)],
        }
    }

    /// Whether `edit` of this client keeps everything but the password. If a
    /// test shows that it doesn't, the answer here becomes `false`, and that
    /// client saves new logins only.
    pub fn can_update(self) -> bool {
        match self {
            Self::Bwx | Self::Rbw => true,
        }
    }

    pub fn supported_text(self) -> String {
        let name = self.name();
        self.supported()
            .iter()
            .map(|(a, b)| format!("{name} {a}.{b}.x"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The vault client as a subprocess.
#[derive(Debug, Clone)]
pub struct CliVault {
    kind: ClientKind,
    program: PathBuf,
    /// The client's version line once it passed the check, so each hotkey
    /// press doesn't start the client one extra time.
    checked: std::sync::Arc<std::sync::OnceLock<String>>,
    /// Extra environment for the client (tests point XDG dirs and profiles at
    /// a temp directory).
    env: Vec<(OsString, OsString)>,
    /// When the last successful sync began. Shared by all clones.
    synced: Arc<Mutex<Option<SystemTime>>>,
}

impl CliVault {
    pub fn new(kind: ClientKind, program: impl Into<PathBuf>) -> Self {
        Self {
            checked: Default::default(),
            kind,
            program: program.into(),
            env: Vec::new(),
            synced: Default::default(),
        }
    }

    pub fn with_env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    /// Extra environment passed to the client.
    pub fn envs(&self) -> &[(OsString, OsString)] {
        &self.env
    }

    pub fn program(&self) -> &std::path::Path {
        &self.program
    }

    pub fn kind(&self) -> ClientKind {
        self.kind
    }

    /// Finds the client: an explicit path as given, a bare name on PATH, in
    /// the usual Homebrew locations or in `~/.cargo/bin` (apps started from Finder get a minimal
    /// PATH that lacks them).
    pub fn resolved_program(&self) -> PathBuf {
        if self.program.components().count() > 1 {
            return self.program.clone();
        }
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".cargo/bin"));
        }
        dirs.into_iter()
            .map(|d| d.join(&self.program))
            .find(|p| p.is_file())
            .unwrap_or_else(|| self.program.clone())
    }

    fn command(&self) -> Command {
        let program = self.resolved_program();
        let mut c = Command::new(&program);
        // The client starts its agent by name from PATH; make sure the
        // agent next to the client binary is found first.
        if let Some(dir) = program.parent().filter(|d| !d.as_os_str().is_empty()) {
            let old = std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into());
            let mut dirs = vec![dir.to_path_buf()];
            dirs.extend(std::env::split_paths(&old));
            if let Ok(joined) = std::env::join_paths(dirs) {
                c.env("PATH", joined);
            }
        }
        c.envs(self.env.iter().map(|(k, v)| (k, v)));
        c.stdin(Stdio::null());
        c
    }

    fn run(&self, args: &[&str]) -> Result<Output, VaultError> {
        log::debug!("vault client: {}", args.first().copied().unwrap_or(""));
        self.command().args(args).output().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                VaultError::ClientMissing {
                    path: self.program.display().to_string(),
                }
            } else {
                VaultError::Client(e.to_string())
            }
        })
    }

    fn stderr_line(o: &Output) -> String {
        String::from_utf8_lossy(&o.stderr)
            .lines()
            .last()
            .unwrap_or("")
            .trim()
            .to_string()
    }

    /// Runs a command that saves something, once. `password` and `notes` go
    /// to its stdin, in the form in which its editor would give them back.
    /// What the client prints is thrown away.
    fn run_with_input(
        &self,
        args: &[&str],
        password: &str,
        notes: Option<&str>,
    ) -> Result<(), VaultError> {
        // The client takes the first line as the password.
        let one_line = !password.is_empty() && !password.contains(['\n', '\r']);
        if !one_line || args.iter().any(|a| a.contains(['\n', '\r', '\0'])) {
            return Err(VaultError::WriteFailed);
        }
        let notes = notes.unwrap_or_default();
        // Room for everything from the start: a text that grows leaves copies
        // behind.
        let mut input = Zeroizing::new(String::with_capacity(password.len() + notes.len() + 3));
        input.push_str(password);
        input.push('\n');
        if !notes.is_empty() {
            input.push('\n');
            input.push_str(notes);
            input.push('\n');
        }

        log::debug!("vault client: {}", args.first().copied().unwrap_or(""));
        let mut child = self
            .command()
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => VaultError::ClientMissing {
                    path: self.program.display().to_string(),
                },
                _ => VaultError::WriteFailed,
            })?;
        let mut stdin = child.stdin.take();
        let sent = match &mut stdin {
            Some(pipe) => pipe.write_all(input.as_bytes()),
            None => Err(std::io::ErrorKind::Other.into()),
        };
        // A client that doesn't read to the end isn't an error by itself; how
        // it ends counts. After any other error it must not take the first
        // half for the whole, so it is stopped before its stdin closes.
        let sent = match sent {
            Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => {
                let _ = child.kill();
                false
            }
            _ => true,
        };
        drop(stdin);
        match child.wait() {
            Ok(status) if sent && status.success() => Ok(()),
            _ => Err(VaultError::WriteFailed),
        }
    }

    /// A variable as the client sees it.
    fn client_var(&self, name: &str) -> Option<OsString> {
        self.env
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
            .or_else(|| std::env::var_os(name))
    }

    /// What the client's local file says about an entry, if the last sync
    /// wrote that file.
    fn facts(&self, id: &str) -> Option<store::Facts> {
        let synced = (*self.synced.lock().ok()?)?;
        let o = self.run(&["config", "show"]).ok()?;
        if !o.status.success() {
            return None;
        }
        let account = store::Account::parse(&o.stdout)?;
        let mac = cfg!(target_os = "macos");
        let path = store::path(self.kind, mac, &|name| self.client_var(name), &account)?;
        store::facts(&path, synced, id)
    }

    /// Runs `list --raw` once and parses what it prints.
    fn list_raw<T>(&self, parse: impl Fn(&[u8]) -> Result<T, VaultError>) -> Result<T, VaultError> {
        let o = self.run(&["list", "--raw"])?;
        if !o.status.success() {
            return Err(VaultError::Client(Self::stderr_line(&o)));
        }
        // Wiped, in case a client's list has more in it than names.
        let out = Zeroizing::new(o.stdout);
        parse(&out)
    }

    /// Checks the client exists and is a tested version (VAULT-001/002).
    pub fn check_version(&self) -> Result<String, VaultError> {
        if let Some(v) = self.checked.get() {
            return Ok(v.clone());
        }
        let v = self.check_version_now()?;
        let _ = self.checked.set(v.clone());
        Ok(v)
    }

    fn check_version_now(&self) -> Result<String, VaultError> {
        let o = self.run(&["--version"])?;
        let out = String::from_utf8_lossy(&o.stdout).trim().to_string();
        let ver = out
            .strip_prefix(self.kind.version_prefix())
            .ok_or_else(|| VaultError::UnsupportedVersion {
                found: out.clone(),
                supported: self.kind.supported_text(),
            })?;
        let mut parts = ver.split('.').map(|p| p.parse::<u32>().ok());
        let (maj, min) = match (parts.next().flatten(), parts.next().flatten()) {
            (Some(a), Some(b)) => (a, b),
            _ => {
                return Err(VaultError::UnsupportedVersion {
                    found: out,
                    supported: self.kind.supported_text(),
                })
            }
        };
        if !self.kind.supported().contains(&(maj, min)) {
            return Err(VaultError::UnsupportedVersion {
                found: out,
                supported: self.kind.supported_text(),
            });
        }
        Ok(out)
    }

    /// Writes one config value (`config set`), used by setup and tests.
    pub fn config_set(&self, key: &str, value: &str) -> Result<(), VaultError> {
        let o = self.run(&["config", "set", key, value])?;
        if o.status.success() {
            Ok(())
        } else {
            Err(VaultError::NotConfigured(Self::stderr_line(&o)))
        }
    }

    /// Stops the client's agent (tests).
    pub fn stop_agent(&self) {
        let _ = self.run(&["stop-agent"]);
    }

    /// `login`: needed once per profile before unlock.
    pub fn login(&self) -> Result<(), VaultError> {
        let o = self.run(&["login"])?;
        if o.status.success() {
            Ok(())
        } else {
            Err(classify_unlock_error(&Self::stderr_line(&o)))
        }
    }
}

fn classify_unlock_error(stderr: &str) -> VaultError {
    let l = stderr.to_ascii_lowercase();
    if l.contains("cancel") || l.contains("operation cancelled") || l.contains("no password") {
        VaultError::UnlockCancelled
    } else if l.contains("email") && l.contains("not set") {
        VaultError::NotConfigured(stderr.to_string())
    } else {
        VaultError::Client(stderr.to_string())
    }
}

#[derive(Deserialize)]
struct ListEntry {
    id: String,
    name: Option<String>,
    user: Option<String>,
    folder: Option<String>,
    #[serde(default)]
    uris: Option<Vec<ListUri>>,
    #[serde(rename = "type")]
    entry_type: Option<String>,
    /// Not in the tested versions' output.
    brand: Option<String>,
}

impl ListEntry {
    fn is_type(&self, name: &str) -> bool {
        self.entry_type
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case(name))
    }
}

/// `list --raw` gives plain strings in tested versions; accept objects too
/// in case a later version adds match types.
#[derive(Deserialize)]
#[serde(untagged)]
enum ListUri {
    Plain(String),
    WithMatch { uri: String, match_type: Option<u8> },
}

#[derive(Deserialize)]
struct GetEntry {
    data: GetData,
}

#[derive(Deserialize)]
struct GetData {
    username: Option<String>,
    password: Option<String>,
    totp: Option<String>,
    uris: Option<Vec<GetUri>>,
}

#[derive(Deserialize)]
struct GetUri {
    uri: String,
    match_type: Option<u8>,
}

impl Drop for GetData {
    fn drop(&mut self) {
        self.username.zeroize();
        self.password.zeroize();
        self.totp.zeroize();
    }
}

/// Text that is wiped on drop, also when parsing stops halfway.
#[derive(Deserialize)]
#[serde(transparent)]
struct Wiped(String);

impl Drop for Wiped {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl Wiped {
    /// The text without a copy.
    fn keep(mut self) -> Zeroizing<String> {
        Zeroizing::new(std::mem::take(&mut self.0))
    }

    /// The same; nothing if it is empty.
    fn take(self) -> Option<Zeroizing<String>> {
        Some(self.keep()).filter(|s| !s.is_empty())
    }
}

#[derive(Deserialize)]
struct GetCardEntry {
    data: GetCardData,
    #[serde(default)]
    fields: Option<Vec<CustomField>>,
}

/// With `nullable`, a value may be null but its key has to be there.
#[derive(Deserialize)]
struct GetCardData {
    #[serde(deserialize_with = "nullable")]
    number: Option<Wiped>,
    #[serde(deserialize_with = "nullable")]
    cardholder_name: Option<Wiped>,
    #[serde(deserialize_with = "nullable")]
    exp_month: Option<Wiped>,
    #[serde(deserialize_with = "nullable")]
    exp_year: Option<Wiped>,
    #[serde(deserialize_with = "nullable")]
    code: Option<Wiped>,
}

fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    Option::deserialize(d)
}

/// `get --raw` of a login with nothing left out. Every key has to be there:
/// what isn't understood here could get lost in a change without notice.
#[derive(Deserialize)]
struct FullEntry {
    id: String,
    name: String,
    #[serde(deserialize_with = "nullable")]
    folder: Option<String>,
    data: FullLogin,
    fields: Vec<FullField>,
    #[serde(deserialize_with = "nullable")]
    notes: Option<Wiped>,
    history: Vec<FullHistory>,
}

#[derive(Deserialize)]
struct FullLogin {
    #[serde(deserialize_with = "nullable")]
    username: Option<Wiped>,
    #[serde(deserialize_with = "nullable")]
    password: Option<Wiped>,
    #[serde(deserialize_with = "nullable")]
    totp: Option<Wiped>,
    /// Null if the client couldn't decrypt one of them, so that is an error.
    uris: Vec<FullUri>,
}

#[derive(Deserialize)]
struct FullUri {
    uri: String,
    #[serde(deserialize_with = "nullable")]
    match_type: Option<u8>,
}

#[derive(Deserialize)]
struct FullField {
    #[serde(deserialize_with = "nullable")]
    name: Option<Wiped>,
    #[serde(deserialize_with = "nullable")]
    value: Option<Wiped>,
    #[serde(rename = "type", deserialize_with = "nullable")]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct FullHistory {
    last_used_date: String,
    password: Wiped,
}

#[derive(Deserialize)]
struct CustomField {
    name: Option<String>,
    value: Option<Wiped>,
    #[serde(rename = "type")]
    field_type: Option<String>,
}

impl CustomField {
    fn is_zip(&self) -> bool {
        let name = self.name.as_deref().unwrap_or("").trim();
        let named = ["ZIP", "ZIP code", "Postal code", "Postcode"]
            .iter()
            .any(|n| n.eq_ignore_ascii_case(name));
        named && matches!(self.field_type.as_deref(), None | Some("text" | "hidden"))
    }
}

fn parse_entries(json: &[u8]) -> Result<Vec<ListEntry>, VaultError> {
    // Without serde's message, which can quote a value.
    serde_json::from_slice(json).map_err(|_| VaultError::Client("unexpected list output".into()))
}

/// Parses `list --raw` output into login metadata. Non-login items are
/// skipped.
pub fn parse_list(json: &[u8]) -> Result<Vec<LoginMeta>, VaultError> {
    Ok(logins(parse_entries(json)?))
}

/// Parses `list --raw` output into logins and cards. Of a card only ID, name
/// and brand are kept. An entry without a type counts as a login; then the
/// client can't tell cards apart, and none are listed.
pub fn parse_list_all(json: &[u8], client: ClientKind) -> Result<VaultIndex, VaultError> {
    let entries = parse_entries(json)?;
    let all_typed = entries.iter().all(|e| e.entry_type.is_some());
    let (cards, others): (Vec<_>, Vec<_>) = entries.into_iter().partition(|e| e.is_type("card"));
    Ok(VaultIndex {
        logins: logins(others),
        cards: if all_typed {
            CardIndex::Listed(
                cards
                    .into_iter()
                    .map(|e| CardMeta {
                        id: e.id,
                        name: e.name.unwrap_or_default(),
                        brand: e.brand.filter(|b| !b.is_empty()),
                    })
                    .collect(),
            )
        } else {
            CardIndex::Unsupported {
                client: client.name().into(),
            }
        },
    })
}

fn logins(entries: Vec<ListEntry>) -> Vec<LoginMeta> {
    entries
        .into_iter()
        .filter(|e| e.entry_type.is_none() || e.is_type("login"))
        .map(|e| {
            let mut known = true;
            let uris = e
                .uris
                .unwrap_or_default()
                .into_iter()
                .map(|u| match u {
                    ListUri::Plain(uri) => {
                        known = false;
                        SavedUri {
                            uri,
                            match_type: None,
                        }
                    }
                    ListUri::WithMatch { uri, match_type } => SavedUri {
                        uri,
                        match_type: match_type.and_then(MatchType::from_api),
                    },
                })
                .collect();
            LoginMeta {
                id: e.id,
                name: e.name.unwrap_or_default(),
                username: e.user.filter(|u| !u.is_empty()),
                folder: e.folder,
                uris,
                has_totp: false,
                match_types_known: known,
            }
        })
        .collect()
}

/// Parses `get --raw` output into the secret parts of a login. The input
/// buffer is the caller's to wipe.
pub fn parse_get(json: &[u8]) -> Result<LoginSecret, VaultError> {
    let mut e: GetEntry = serde_json::from_slice(json)
        .map_err(|_| VaultError::Client("unexpected get output".into()))?;
    let d = &mut e.data;
    Ok(LoginSecret {
        username: d
            .username
            .take()
            .filter(|u| !u.is_empty())
            .map(Zeroizing::new),
        password: d
            .password
            .take()
            .filter(|p| !p.is_empty())
            .map(Zeroizing::new),
        has_totp: d.totp.as_ref().is_some_and(|t| !t.is_empty()),
        uris: d.uris.as_ref().map(|v| {
            v.iter()
                .map(|u| SavedUri {
                    uri: u.uri.clone(),
                    match_type: u.match_type.and_then(MatchType::from_api),
                })
                .collect()
        }),
    })
}

fn unreadable_entry() -> VaultError {
    VaultError::Client("couldn't read the entry".into())
}

/// Parses `get --raw` output of a login with everything in it. The input
/// buffer is the caller's to wipe. Another kind of entry is an error, and so
/// is anything that isn't known here.
pub fn parse_get_entry(json: &[u8]) -> Result<Entry, VaultError> {
    let e: FullEntry = serde_json::from_slice(json).map_err(|_| unreadable_entry())?;
    let uris = e
        .data
        .uris
        .into_iter()
        .map(|u| {
            let match_type = match u.match_type {
                Some(n) => Some(MatchType::from_api(n).ok_or_else(unreadable_entry)?),
                None => None,
            };
            Ok(SavedUri {
                uri: u.uri,
                match_type,
            })
        })
        .collect::<Result<_, VaultError>>()?;
    Ok(Entry {
        id: e.id,
        name: e.name,
        folder: e.folder,
        username: e.data.username.map(Wiped::keep),
        password: e.data.password.map(Wiped::keep),
        totp: e.data.totp.map(Wiped::keep),
        uris,
        notes: e.notes.and_then(Wiped::take),
        fields: e
            .fields
            .into_iter()
            .map(|f| EntryField {
                name: f.name.map(Wiped::keep),
                value: f.value.map(Wiped::keep),
                kind: f.kind,
            })
            .collect(),
        history: e
            .history
            .into_iter()
            .map(|h| OldPassword {
                last_used: h.last_used_date,
                password: h.password.keep(),
            })
            .collect(),
    })
}

/// Parses `get --raw` output of a card entry. The input buffer is the
/// caller's to wipe. Output of another shape means that this client can't
/// read cards.
pub fn parse_get_card(json: &[u8], client: ClientKind) -> Result<CardSecret, VaultError> {
    let entry: GetCardEntry = serde_json::from_slice(json).map_err(|e| {
        if e.is_data() {
            VaultError::CardsUnsupported {
                client: client.name().into(),
            }
        } else {
            VaultError::Client("unexpected get output".into())
        }
    })?;

    let mut zip: Option<Zeroizing<String>> = None;
    let mut zip_ambiguous = false;
    for field in entry.fields.unwrap_or_default() {
        if !field.is_zip() {
            continue;
        }
        let Some(value) = field.value.and_then(Wiped::take) else {
            continue;
        };
        if value.trim().is_empty() {
            continue;
        }
        match &zip {
            Some(first) => zip_ambiguous |= first.trim() != value.trim(),
            None => zip = Some(value),
        }
    }
    if zip_ambiguous {
        zip = None;
    }

    let d = entry.data;
    Ok(CardSecret {
        number: d.number.and_then(Wiped::take),
        name: d.cardholder_name.and_then(Wiped::take),
        exp_month: d.exp_month.and_then(Wiped::take),
        exp_year: d.exp_year.and_then(Wiped::take),
        code: d.code.and_then(Wiped::take),
        zip,
        zip_ambiguous,
    })
}

impl Vault for CliVault {
    fn status(&self) -> Result<VaultStatus, VaultError> {
        self.check_version()?;
        let o = self.run(&["unlocked"])?;
        Ok(if o.status.success() {
            VaultStatus::Unlocked
        } else {
            VaultStatus::Locked
        })
    }

    fn unlock(&self) -> Result<(), VaultError> {
        let o = self.run(&["unlock"])?;
        if o.status.success() {
            Ok(())
        } else {
            Err(classify_unlock_error(&Self::stderr_line(&o)))
        }
    }

    fn lock(&self) -> Result<(), VaultError> {
        let o = self.run(&["lock"])?;
        if o.status.success() {
            Ok(())
        } else {
            Err(VaultError::Client(Self::stderr_line(&o)))
        }
    }

    fn sync(&self) -> Result<(), VaultError> {
        let began = SystemTime::now();
        let o = self.run(&["sync"])?;
        if o.status.success() {
            if let Ok(mut synced) = self.synced.lock() {
                *synced = Some(began);
            }
            Ok(())
        } else {
            Err(VaultError::Client(Self::stderr_line(&o)))
        }
    }

    fn list(&self) -> Result<Vec<LoginMeta>, VaultError> {
        self.list_raw(parse_list)
    }

    fn list_all(&self) -> Result<VaultIndex, VaultError> {
        self.list_raw(|json| parse_list_all(json, self.kind))
    }

    fn card(&self, id: &str) -> Result<CardSecret, VaultError> {
        let o = self.run(&["get", "--raw", id])?;
        let out = Zeroizing::new(o.stdout);
        if o.status.success() {
            return parse_get_card(&out, self.kind);
        }
        // Fixed texts: what the client says here is never passed on.
        let not_found = String::from_utf8_lossy(&o.stderr)
            .to_ascii_lowercase()
            .contains("couldn't find entry");
        Err(if not_found {
            VaultError::NotFound
        } else {
            VaultError::Client("couldn't read the card".into())
        })
    }

    fn secret(&self, id: &str) -> Result<LoginSecret, VaultError> {
        let mut o = self.run(&["get", "--raw", id])?;
        let result = if o.status.success() {
            parse_get(&o.stdout)
        } else {
            // stderr of a failed get carries no secret.
            Err(
                if Self::stderr_line(&o)
                    .to_ascii_lowercase()
                    .contains("couldn't find")
                {
                    VaultError::NotFound
                } else {
                    VaultError::Client(Self::stderr_line(&o))
                },
            )
        };
        o.stdout.zeroize();
        result
    }

    fn totp(&self, id: &str) -> Result<Zeroizing<String>, VaultError> {
        let mut o = self.run(&["code", id])?;
        if !o.status.success() {
            o.stdout.zeroize();
            return Err(VaultError::Client(Self::stderr_line(&o)));
        }
        let code = Zeroizing::new(String::from_utf8_lossy(&o.stdout).trim().to_string());
        o.stdout.zeroize();
        Ok(code)
    }

    fn edit_block(&self, id: &str) -> Option<EditBlock> {
        store::block(self.kind.can_update(), self.facts(id))
    }

    fn entry(&self, id: &str) -> Result<Entry, VaultError> {
        log::debug!("vault client: get");
        // With warnings on, whatever the user's settings are: the client
        // leaves out a part that it can't decrypt, and only a warning tells.
        let o = self
            .command()
            .env("RUST_LOG", "warn")
            .args(["get", "--raw", "--", id])
            .output()
            .map_err(|_| unreadable_entry())?;
        let out = Zeroizing::new(o.stdout);
        // Fixed texts: what the client says here is never passed on.
        let said = String::from_utf8_lossy(&o.stderr).to_ascii_lowercase();
        if !o.status.success() {
            return Err(if said.contains("couldn't find entry") {
                VaultError::NotFound
            } else {
                unreadable_entry()
            });
        }
        if said.contains("failed to decrypt") {
            return Err(unreadable_entry());
        }
        let entry = parse_get_entry(&out)?;
        // The client also takes the ID for a name.
        if entry.id.eq_ignore_ascii_case(id) {
            Ok(entry)
        } else {
            Err(VaultError::NotFound)
        }
    }

    fn add_login(&self, entry: &NewEntry) -> Result<(), VaultError> {
        let mut args = vec!["add", "--uri", &entry.origin, "--", &entry.name];
        args.extend(entry.username.as_deref().filter(|u| !u.is_empty()));
        self.run_with_input(&args, &entry.password, None)
    }

    fn set_password(
        &self,
        id: &str,
        password: &str,
        notes: Option<&str>,
    ) -> Result<(), VaultError> {
        // The caller has asked both before. Asked again here, so that no way
        // leads to `edit` without the proof.
        if !notes_survive_edit(notes) || self.edit_block(id).is_some() {
            return Err(VaultError::WriteFailed);
        }
        self.run_with_input(&["edit", "--", id], password, notes)
    }

    fn touch_id(&self) -> Result<TouchIdState, VaultError> {
        if self.kind == ClientKind::Rbw {
            return Ok(TouchIdState::Unsupported(
                "rbw has no Touch ID; bwx-cli does".into(),
            ));
        }
        let mut o = self.run(&["touchid", "status"])?;
        // `touchid status` talks to bwx's agent but, unlike unlock, doesn't
        // start it. When no agent runs the vault is locked anyway, so
        // `lock` (which does start it) changes nothing else.
        if !o.status.success()
            && String::from_utf8_lossy(&o.stderr).contains("failed to connect to bwx-agent")
        {
            self.lock()?;
            o = self.run(&["touchid", "status"])?;
        }
        if !o.status.success() {
            let err = String::from_utf8_lossy(&o.stderr);
            if err.contains("unrecognized subcommand") {
                return Ok(TouchIdState::Unsupported(
                    "this bwx build has no Touch ID; it's macOS only".into(),
                ));
            }
            return Err(VaultError::Client(Self::stderr_line(&o)));
        }
        parse_touchid_status(&String::from_utf8_lossy(&o.stdout))
    }

    fn enroll_touch_id(&self) -> Result<(), VaultError> {
        let o = self.run(&["touchid", "enroll"])?;
        if o.status.success() {
            Ok(())
        } else {
            Err(VaultError::Client(Self::stderr_line(&o)))
        }
    }

    fn set_touch_id_gate(&self, gate: Gate) -> Result<(), VaultError> {
        self.config_set("touchid_gate", gate.as_str())
    }
}

/// Parses `bwx touchid status`: `enrolled: yes|no` and `gate: off|signing|all`.
pub fn parse_touchid_status(out: &str) -> Result<TouchIdState, VaultError> {
    let field = |name: &str| {
        out.lines()
            .find_map(|l| l.trim().strip_prefix(name)?.trim().strip_prefix(':'))
            .map(str::trim)
    };
    let enrolled = match field("enrolled") {
        Some("yes") => true,
        Some("no") => false,
        _ => {
            return Err(VaultError::Client(format!(
                "couldn't read `touchid status`: {}",
                out.trim()
            )))
        }
    };
    let gate = field("gate").and_then(Gate::parse).ok_or_else(|| {
        VaultError::Client(format!("couldn't read `touchid status`: {}", out.trim()))
    })?;
    Ok(TouchIdState::Status { enrolled, gate })
}

/// Writes a small pinentry program that answers with a fixed password. For
/// tests only: the password ends up in a file.
pub fn write_test_pinentry(path: &std::path::Path, password: Option<&str>) -> std::io::Result<()> {
    let getpin = match password {
        Some(p) => format!("echo \"D {}\"; echo OK", p.replace('"', "\\\"")),
        None => "echo \"ERR 83886179 Operation cancelled <Pinentry>\"".to_string(),
    };
    let script = format!(
        "#!/bin/sh\necho \"OK Pleased to meet you\"\nwhile IFS= read -r line; do\n  case \"$line\" in\n    GETPIN*) {getpin} ;;\n    BYE*) echo OK; exit 0 ;;\n    *) echo OK ;;\n  esac\ndone\n"
    );
    let mut f = std::fs::File::create(path)?;
    f.write_all(script.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod save_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touchid_status_parses() {
        assert_eq!(
            parse_touchid_status("enrolled: yes\ngate: signing\nkeychain_label: bwx-touchid-1\n")
                .unwrap(),
            TouchIdState::Status {
                enrolled: true,
                gate: Gate::Signing
            }
        );
        assert_eq!(
            parse_touchid_status("enrolled: no\ngate: off\n").unwrap(),
            TouchIdState::Status {
                enrolled: false,
                gate: Gate::Off
            }
        );
        assert!(parse_touchid_status("something else").is_err());
    }

    #[test]
    fn list_without_match_types() {
        let j = br#"[{"id":"1","name":"A","user":"u","folder":null,"uris":["https://a.com"],"type":"Login"},
                     {"id":"2","name":"Note","user":null,"folder":null,"uris":null,"type":"Note"}]"#;
        let l = parse_list(j).unwrap();
        assert_eq!(l.len(), 1);
        assert!(!l[0].match_types_known);
        assert_eq!(l[0].uris[0].uri, "https://a.com");
    }

    #[test]
    fn list_with_match_types() {
        let j = br#"[{"id":"1","name":"A","user":"u","folder":null,"uris":[{"uri":"https://a.com","match_type":1}],"type":"Login"}]"#;
        let l = parse_list(j).unwrap();
        assert!(l[0].match_types_known);
        assert_eq!(l[0].uris[0].match_type, Some(MatchType::Host));
    }

    #[test]
    fn get_parses() {
        let j = br#"{"id":"1","folder":null,"name":"A","data":{"username":"u","password":"p","totp":"otpauth://x","uris":[{"uri":"https://a.com","match_type":3}]},"fields":[],"notes":null,"history":[]}"#;
        let s = parse_get(j).unwrap();
        assert_eq!(s.password.as_deref().map(String::as_str), Some("p"));
        assert!(s.has_totp);
        assert_eq!(s.uris.unwrap()[0].match_type, Some(MatchType::Exact));
    }

    fn text(v: &Option<Zeroizing<String>>) -> Option<&str> {
        v.as_ref().map(|s| s.as_str())
    }

    #[test]
    fn card_003_entry_without_a_type_is_a_login_and_never_a_card() {
        let j = br#"[{"id":"1","name":"A","user":"u","folder":null,"uris":null},
                     {"id":"2","name":"B","user":null,"folder":null,"uris":null,"type":null},
                     {"id":"3","name":"C","user":null,"folder":null,"uris":null,"type":"Card"}]"#;
        for (kind, name) in [(ClientKind::Bwx, "bwx-cli"), (ClientKind::Rbw, "rbw")] {
            let index = parse_list_all(j, kind).unwrap();
            let ids: Vec<&str> = index.logins.iter().map(|l| l.id.as_str()).collect();
            assert_eq!(ids, ["1", "2"]);
            assert_eq!(
                index.cards,
                CardIndex::Unsupported {
                    client: name.into()
                }
            );
        }
    }

    #[test]
    fn card_102_card_details_in_a_list_are_dropped() {
        let j = br#"[{"id":"1","name":"Shop","user":"u","folder":null,"uris":[],"type":"Login"},
                     {"id":"2","name":"Everyday","user":"NAME ON CARD","folder":"F",
                      "uris":["https://a.com"],"type":"cARD","brand":"Other",
                      "number":"9999 1111","code":"abc","data":{"exp_year":"2029"}},
                     {"id":"3","name":"Plain","user":null,"folder":null,"uris":null,"type":"Card","brand":""},
                     {"id":"4","name":"Note","user":null,"folder":null,"uris":null,"type":"Note"}]"#;
        let index = parse_list_all(j, ClientKind::Bwx).unwrap();
        assert_eq!(index.logins.len(), 1);
        assert_eq!(index.logins[0].id, "1");
        let card = |id: &str, name: &str, brand: Option<&str>| CardMeta {
            id: id.into(),
            name: name.into(),
            brand: brand.map(Into::into),
        };
        assert_eq!(
            index.cards,
            CardIndex::Listed(vec![
                card("2", "Everyday", Some("Other")),
                card("3", "Plain", None)
            ])
        );
        // `list` keeps its meaning: logins only.
        assert_eq!(parse_list(j).unwrap().len(), 1);
    }

    #[test]
    fn no_entries_means_no_cards_not_unsupported() {
        let index = parse_list_all(b"[]", ClientKind::Rbw).unwrap();
        assert_eq!(index.cards, CardIndex::Listed(Vec::new()));
    }

    #[test]
    fn parse_errors_quote_nothing_from_the_output() {
        let list = br#"[{"id":"1","name":"A","type":"Card","uris":"9999 1111"}]"#;
        let e = parse_list(list).unwrap_err().to_string();
        assert!(!e.contains("9999"), "{e}");
        let e = parse_list_all(list, ClientKind::Bwx).unwrap_err();
        assert!(!e.to_string().contains("9999"), "{e}");
        for get in [
            br#"{"data":"9999 1111"}"#.as_slice(),
            br#"{"data":{"number":"9999 1111"#,
        ] {
            let e = parse_get_card(get, ClientKind::Bwx).unwrap_err();
            assert!(!e.to_string().contains("9999"), "{e}");
        }
    }

    /// `get --raw` of a card with these custom fields.
    fn card_json(fields: &str) -> Vec<u8> {
        format!(
            r#"{{"id":"2","folder":null,"name":"Everyday","data":{{"cardholder_name":"A B","number":"9999 1111","brand":null,"exp_month":"3","exp_year":"2029","code":null}},"fields":{fields},"notes":null,"history":[]}}"#
        )
        .into_bytes()
    }

    #[test]
    fn card_parts_are_read_as_saved() {
        let c = parse_get_card(&card_json("[]"), ClientKind::Bwx).unwrap();
        assert_eq!(text(&c.number), Some("9999 1111"));
        assert_eq!(text(&c.name), Some("A B"));
        assert_eq!(text(&c.exp_month), Some("3"));
        assert_eq!(text(&c.exp_year), Some("2029"));
        assert_eq!(text(&c.code), None);
        assert_eq!(text(&c.zip), None);
        assert!(!c.zip_ambiguous);
    }

    #[test]
    fn card_111_output_without_the_card_keys_names_the_client() {
        let full = String::from_utf8(card_json("[]")).unwrap();
        for key in ["number", "exp_month", "exp_year", "code", "cardholder_name"] {
            let j = full.replace(&format!("\"{key}\""), "\"other\"");
            assert_ne!(j, full);
            let e = parse_get_card(j.as_bytes(), ClientKind::Rbw).unwrap_err();
            assert_eq!(
                e,
                VaultError::CardsUnsupported {
                    client: "rbw".into()
                },
                "{key}"
            );
            assert!(e.to_string().contains("rbw"), "{e}");
        }
        // A login isn't read as a card either.
        let login = br#"{"data":{"username":"u","password":"p","totp":null,"uris":[]}}"#;
        let e = parse_get_card(login, ClientKind::Bwx).unwrap_err();
        assert!(e.to_string().contains("bwx-cli"), "{e}");
    }

    #[test]
    fn card_130_zip_from_its_custom_field() {
        let zip = |fields: &str| {
            let c = parse_get_card(&card_json(fields), ClientKind::Bwx).unwrap();
            (text(&c.zip).map(str::to_string), c.zip_ambiguous)
        };
        let found = (Some("00501".to_string()), false);
        let none = (None, false);

        for name in [
            "ZIP",
            "zip",
            "ZIP code",
            "Zip Code",
            "Postal code",
            "postal CODE",
            "Postcode",
            "POSTCODE",
            " zip ",
        ] {
            for ty in [r#""text""#, r#""hidden""#, "null"] {
                let f = format!(r#"[{{"name":"{name}","value":"00501","type":{ty}}}]"#);
                assert_eq!(zip(&f), found, "{f}");
            }
        }
        for (name, value, ty) in [
            ("ZIP", "true", "boolean"),
            ("ZIP", "00501", "linked"),
            ("Shipping ZIP", "00501", "text"),
            ("PIN", "00501", "hidden"),
            ("ZIP", " ", "text"),
        ] {
            let f = format!(r#"[{{"name":"{name}","value":"{value}","type":"{ty}"}}]"#);
            assert_eq!(zip(&f), none, "{f}");
        }
        assert_eq!(zip("null"), none);
        assert_eq!(zip(r#"[{"name":null,"value":null,"type":null}]"#), none);

        let two = |a: &str, b: &str| {
            zip(&format!(
                r#"[{{"name":"ZIP","value":"{a}","type":"text"}},{{"name":"Postcode","value":"{b}","type":"text"}}]"#
            ))
        };
        assert_eq!(two("00501", "00502"), (None, true));
        assert_eq!(two("00501", "00501"), found);
        assert_eq!(two("", "00501"), found);

        // An output without `fields` has no ZIP; that isn't an error.
        let j = String::from_utf8(card_json("[]"))
            .unwrap()
            .replace(r#""fields":[],"#, "");
        assert!(!j.contains("fields"));
        let c = parse_get_card(j.as_bytes(), ClientKind::Bwx).unwrap();
        assert_eq!(text(&c.zip), None);
    }

    /// A client that prints `stdout` and `stderr` and ends with `status`.
    #[cfg(unix)]
    fn stand_in(dir: &std::path::Path, stdout: &str, stderr: &str, status: i32) -> CliVault {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(dir.join("out"), stdout).unwrap();
        std::fs::write(dir.join("err"), stderr).unwrap();
        let program = dir.join("bwx");
        let script = format!(
            "#!/bin/sh\ncat '{0}/out'\ncat '{0}/err' >&2\nexit {status}\n",
            dir.display()
        );
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        CliVault::new(ClientKind::Bwx, program)
    }

    #[cfg(unix)]
    #[test]
    fn failed_card_fetch_never_repeats_the_client() {
        let dir = std::env::temp_dir().join(format!("wf-card-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let v = stand_in(&dir, "9999 1111", "failed: 9999 1111", 1);
        let failed = v.card("2").unwrap_err();
        let v = stand_in(&dir, "", "bwx get: couldn't find entry for '2'", 1);
        let gone = v.card("2").unwrap_err();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(failed, VaultError::Client("couldn't read the card".into()));
        assert_eq!(gone, VaultError::NotFound);
    }
}
