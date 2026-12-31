//! Saving a login: one run from the look at the page to the look at what the
//! vault has afterwards (spec: login-save).
//!
//! What to do is decided by one function, once before the confirm and once
//! after a last sync right before the write. The vault is changed only if both
//! say the same, and at most once. What the user is told comes from reading
//! the entry back, never from the client's word. Only after a good look does a
//! generated password go into the page.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use log::{debug, info};
use zeroize::Zeroizing;

use super::{refusal, source_notes, Engine, FillOutcome};
use crate::context::{self, PageContext, Refusal, Target};
use crate::fill::{type_guarded, FocusGuard, StopReason};
use crate::loghash;
use crate::matching::{self, LoginMeta, MatchType, SavedUri};
use crate::page::PageUrl;
use crate::passgen;
use crate::platform::{FieldContent, FieldKind, FocusedElement, FocusedField, Picker, Platform};
use crate::save::{
    notes_survive_edit, Closed, Generate, NewPassword, SaveAnswer, SaveChoice, SaveConfirm,
    SaveEntry, SaveInput, SaveKind, SaveRequest, SaveTarget, SaveUi, TIME_LIMIT,
};
use crate::vault::{EditBlock, Entry, NewEntry, Vault, VaultError, VaultStatus};

/// Looks at the vault after a write, as long as they don't show what was
/// expected. The server also tells the client's agent about the change, and
/// while that writes the local file again, the client can read half of it.
const LOOKS: usize = 3;
const LOOK_AGAIN: Duration = Duration::from_millis(700);

/// How long the focus gets to arrive somewhere after Tab, and the pause
/// between two looks.
const TAB_ARRIVES: Duration = Duration::from_millis(500);
const LOOK_FOR_FOCUS: Duration = Duration::from_millis(40);

const SYNC_FAILED: &str = "Couldn't sync, so nothing was saved.";
const LOCKED: &str = "The vault was locked. Nothing was saved.";
const VAULT_CHANGED: &str = "The vault changed in the meantime. Nothing was saved.";
const PAGE_CHANGED: &str = "The page changed in the meantime. Nothing was saved.";

/// What went into the page after a login was saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageFill {
    /// Nothing, as the window said: the user typed the password, or the focus
    /// wasn't in a password field for a new one.
    NotMeant,
    /// The password, into its field and the one to repeat it.
    Both,
    /// The password, but nothing into a field after it.
    FirstOnly,
    /// The focus or the page changed, or the vault was locked. A part of the
    /// password can be in the field.
    Stopped,
}

impl PageFill {
    /// The whole notice. `saved` says what was saved, without a full stop.
    fn notice(self, saved: &str) -> String {
        let more = match self {
            Self::NotMeant | Self::Both => ".",
            Self::FirstOnly => {
                ". A field to repeat the password wasn't filled. If the page has one, click into it and press the hotkey."
            }
            Self::Stopped => {
                ", but filling stopped. Click into the field, empty it, and press the hotkey."
            }
        };
        format!("{saved}{more}")
    }
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveOutcome {
    /// A new login, read back as expected.
    Saved {
        id: String,
        host: String,
        page: PageFill,
    },
    /// A new password in a saved login, read back as expected.
    Updated {
        id: String,
        entry: String,
        page: PageFill,
    },
    /// The matching login has this password already. Nothing was written.
    Already { entry: String },
    /// The user cancelled. Nothing was written.
    Cancelled,
    /// Nothing was saved, and why.
    Refused(String),
    /// The client failed, and the vault is as it was.
    NotSaved,
    /// The entry was changed, but doesn't read back as expected.
    CheckEntry { entry: String },
    /// Nobody can tell whether it was saved. The entry, if it was an update.
    Uncertain { entry: Option<String> },
}

impl SaveOutcome {
    /// What the user is told. Nothing after a cancel.
    pub fn message(&self) -> Option<String> {
        Some(match self {
            Self::Saved { host, page, .. } => page.notice(&format!("Saved a new login for {host}")),
            Self::Updated { entry, page, .. } => {
                page.notice(&format!("Updated the password of \"{entry}\""))
            }
            Self::Already { entry } => {
                format!("Already saved: \"{entry}\" has this password. Nothing was changed.")
            }
            Self::Cancelled => return None,
            Self::Refused(why) => why.clone(),
            Self::NotSaved => "The vault client failed. Nothing was saved.".into(),
            Self::CheckEntry { entry } => format!(
                "Check \"{entry}\" in the web vault. After the update it isn't as expected."
            ),
            Self::Uncertain { entry: None } => {
                "The login may have been saved. Check the vault.".into()
            }
            Self::Uncertain { entry: Some(entry) } => {
                format!("The new password of \"{entry}\" may have been saved. Check the vault.")
            }
        })
    }

    /// For the log: nothing about the site or the login.
    fn kind(&self) -> &'static str {
        match self {
            Self::Saved { .. } => "saved",
            Self::Updated { .. } => "updated",
            Self::Already { .. } => "already-saved",
            Self::Cancelled => "cancelled",
            Self::Refused(_) => "refused",
            Self::NotSaved => "not-saved",
            Self::CheckEntry { .. } => "check-entry",
            Self::Uncertain { .. } => "uncertain",
        }
    }
}

fn refused(why: &str) -> SaveOutcome {
    SaveOutcome::Refused(why.into())
}

fn closed(why: Closed) -> SaveOutcome {
    match why {
        Closed::Cancelled => SaveOutcome::Cancelled,
        Closed::TimedOut => refused("The 5 minutes for saving are over. Nothing was saved."),
        Closed::Interrupted => {
            refused("Saving was stopped by a lock, sleep or change of user. Nothing was saved.")
        }
    }
}

/// Before each window and before the write: the run may still go on.
fn may_go_on(p: &dyn Platform, ui: &dyn SaveUi, until: Instant) -> Result<(), SaveOutcome> {
    if ui.interrupted() {
        Err(closed(Closed::Interrupted))
    } else if p.now() >= until {
        Err(closed(Closed::TimedOut))
    } else {
        Ok(())
    }
}

/// A login with the entered username that is saved for the page.
#[derive(PartialEq, Eq)]
struct Candidate {
    listed: LoginMeta,
    block: Option<EditBlock>,
    /// `None`: it can't be read, or mustn't be.
    entry: Option<Entry>,
}

/// What to do. The numbers are places in `Plan::candidates`.
#[derive(Debug, PartialEq, Eq)]
enum Action {
    New,
    /// Several logins match, and the user hasn't chosen one of them.
    Choose,
    /// It has this password already.
    Already(usize),
    Update(usize),
    NotEditable(usize, &'static str),
}

/// A decision with everything that it rests on. Two plans are equal only if
/// every candidate is the same in all its parts.
#[derive(PartialEq, Eq)]
struct Plan {
    /// By ID, so that another order of the list makes no difference.
    candidates: Vec<Candidate>,
    action: Action,
}

impl Plan {
    fn new(candidates: Vec<Candidate>, password: &str, chosen: Option<&SaveTarget>) -> Self {
        Self {
            action: decide(&candidates, password, chosen),
            candidates,
        }
    }

    fn name(&self, i: usize) -> String {
        self.candidates[i].listed.name.clone()
    }
}

/// The one place that decides between a new login, an update and nothing.
fn decide(candidates: &[Candidate], password: &str, chosen: Option<&SaveTarget>) -> Action {
    let i = match (chosen, candidates) {
        (Some(SaveTarget::New), _) | (None, []) => return Action::New,
        (Some(SaveTarget::Entry(id)), _) => {
            match candidates.iter().position(|c| c.listed.id == *id) {
                Some(i) => i,
                None => return Action::Choose,
            }
        }
        (None, [_]) => 0,
        (None, _) => return Action::Choose,
    };
    let has_it = candidates[i]
        .entry
        .as_ref()
        .and_then(|e| e.password.as_ref())
        .is_some_and(|p| p.as_str() == password);
    // First: an entry that can't be edited needs no second login if it has
    // the password already.
    if has_it {
        return Action::Already(i);
    }
    match why_not_editable(&candidates[i]) {
        Some(why) => Action::NotEditable(i, why),
        None => Action::Update(i),
    }
}

/// `None` only if nothing speaks against a change of the password.
fn why_not_editable(c: &Candidate) -> Option<&'static str> {
    Some(match (c.block, &c.entry) {
        (Some(EditBlock::OwnKey), _) => {
            "It has its own encryption key, which the vault client would drop. Then the entry couldn't be read any more."
        }
        (Some(EditBlock::AsksPassword), _) => {
            "It asks for the master password again, and the vault client would turn that off."
        }
        (Some(EditBlock::Organization), _) => "It belongs to an organization.",
        (Some(EditBlock::Client), _) => "This vault client would lose a part of it.",
        (Some(EditBlock::Unknown), _) => {
            "wardenfill can't tell whether a change would lose a part of it."
        }
        (None, None) => "wardenfill couldn't read all of it.",
        (None, Some(entry)) if !notes_survive_edit(entry.notes.as_ref().map(|n| n.as_str())) => {
            "The vault client would change its notes."
        }
        (None, Some(_)) => return None,
    })
}

/// Usernames count as the same without letter case and spaces at the ends,
/// and an empty one is none.
fn same_username(a: Option<&str>, b: Option<&str>) -> bool {
    let plain = |name: Option<&str>| name.unwrap_or_default().trim().to_lowercase();
    plain(a) == plain(b)
}

/// The address is a regular expression rather than a real one.
fn looks_like_pattern(uri: &str) -> bool {
    uri.contains(['^', '$', '*', '+', '(', ')', '{', '}', '|', '\\'])
        || PageUrl::parse_saved(uri).is_err()
}

/// Whether the login can be one for the page, as far as the list says. A list
/// without match types can't match a regular expression that it doesn't know
/// as one, so an address that looks like one is tried as one.
fn may_match(page: &PageUrl, login: &LoginMeta) -> bool {
    matching::login_matches(page, login).is_some()
        || (!login.match_types_known
            && login.uris.iter().any(|saved| {
                let pattern = SavedUri {
                    uri: saved.uri.clone(),
                    match_type: Some(MatchType::RegularExpression),
                };
                looks_like_pattern(&saved.uri) && matching::uri_matches(page, &pattern).is_some()
            }))
}

/// What goes to the vault.
enum Change<'a> {
    New(NewEntry),
    Update {
        old: &'a Entry,
        password: &'a Zeroizing<String>,
    },
}

/// What a look at the vault after the write says.
enum Found {
    /// The entry with this ID is as expected.
    Good(String),
    /// Everything is as before.
    Unchanged,
    /// The entry is there, but not as expected.
    Different,
    /// The look isn't possible, or doesn't tell.
    Unknown,
}

/// The new login as it should be: its name, username, password and address.
fn is_as_added(now: &Entry, new: &NewEntry) -> bool {
    let username = now.username.as_ref().map_or("", |u| u.as_str());
    now.name == new.name
        && username == new.username.as_deref().unwrap_or_default()
        && now.password.as_ref() == Some(&new.password)
        && matches!(&now.uris[..], [uri] if uri.uri == new.origin && uri.match_type.is_none())
}

/// The entry has the new password, the one before is first in its history,
/// and all the rest is as it was. The dates in the history don't count: the
/// server may write them in another form.
fn is_as_updated(now: &Entry, old: &Entry, password: &Zeroizing<String>) -> bool {
    let history = now.history.iter().map(|h| &h.password);
    let expected = old
        .password
        .iter()
        .chain(old.history.iter().map(|h| &h.password));
    now.password.as_ref() == Some(password)
        && history.eq(expected)
        && now.id == old.id
        && now.name == old.name
        && now.folder == old.folder
        && now.username == old.username
        && now.totp == old.totp
        && now.uris == old.uris
        && now.notes == old.notes
        && now.fields == old.fields
}

/// The field is a password field of the page, and not for the password in use
/// now. One that shows its text is no password field.
fn is_for_new_password(field: &FocusedField) -> bool {
    field.focus.in_web_content
        && field.focus.kind == FieldKind::Secure
        && !field.hints.is_current_password()
}

/// Whether a field is on the page of the start, in the same tab. An address
/// that could be read then has to be readable now: it could be another
/// site's frame.
fn is_on_page(start: &FocusedElement, now: &FocusedElement) -> bool {
    let origin = |f: &FocusedElement| {
        let url = PageUrl::parse(f.document_url.as_deref()?).ok()?;
        Some(url.origin())
    };
    start.page_token.is_some() && start.page_token == now.page_token && origin(start) == origin(now)
}

/// Whether it is still the page that the user saw at the start.
fn is_same_page(start: &PageContext, now: &PageContext) -> bool {
    start.app.bundle_id == now.app.bundle_id
        && start.app.pid == now.app.pid
        && start.url.origin() == now.url.origin()
        // An address that both sources confirmed needs both again.
        && (start.single_source || !now.single_source)
}

/// Presses Tab once. `true` if the focus is then in an empty field to repeat
/// the password, and `guard` stands for that field from here on.
fn tab_to_repeat(p: &dyn Platform, start: &FocusedElement, guard: &mut FocusGuard) -> bool {
    p.press_tab();
    let pressed = p.now();
    while p.focused_element().is_none_or(|f| f.token == start.token) {
        if p.now().duration_since(pressed) >= TAB_ARRIVES {
            return false;
        }
        p.sleep(LOOK_FOR_FOCUS);
    }
    // First that it is a password field at all: nothing else is asked about
    // its content.
    if guard.advance_to_password(p).is_err() {
        return false;
    }
    let Some(field) = p.password_field() else {
        return false;
    };
    is_for_new_password(&field)
        && field.content == FieldContent::Empty
        && is_on_page(start, &field.focus)
        // The guard and this look mean the same field.
        && guard.check(p).is_ok_and(|now| now.token == field.focus.token)
}

impl Engine {
    /// Handles "Save a login...": saves the login of the page in front as a
    /// new entry, or its password in a saved one, and then types a generated
    /// password into the page. Shows one notice, or none if
    /// the user cancelled.
    pub fn on_save(
        &mut self,
        p: &dyn Platform,
        vault: &dyn Vault,
        picker: &dyn Picker,
        ui: &dyn SaveUi,
    ) -> SaveOutcome {
        let out = self
            .save_login(p, vault, picker, ui)
            .unwrap_or_else(|out| out);
        if let Some(message) = out.message() {
            p.notify(&message);
        }
        info!("save outcome: {}", out.kind());
        out
    }

    /// The error is an end before the write.
    fn save_login(
        &mut self,
        p: &dyn Platform,
        vault: &dyn Vault,
        picker: &dyn Picker,
        ui: &dyn SaveUi,
    ) -> Result<SaveOutcome, SaveOutcome> {
        let page = self.page_to_save(p, vault, picker, ui)?;
        // What is in the field is never asked for, only whether there is
        // something.
        let field = p
            .password_field()
            .filter(|f| f.focus.token == page.focus.token);
        let host = page.url.host();
        debug!(
            "save host={} single_source={}",
            loghash::host(&host),
            page.single_source
        );
        if page.single_source {
            let until = p.now() + TIME_LIMIT;
            may_go_on(p, ui, until)?;
            let confirm = SaveConfirm {
                host: host.clone(),
                username: None,
                kind: SaveKind::Site,
            };
            ui.confirm(&confirm, until).map_err(closed)?;
        }
        self.sync_for_save(vault)?;

        let request = self.save_request(&page, field.as_ref());
        // What the window says about filling is what happens.
        let guard = (request.generate == Generate::Allowed { will_fill: true })
            .then(|| FocusGuard::new(&page));
        // Over all windows from here on.
        let until = p.now() + TIME_LIMIT;
        may_go_on(p, ui, until)?;
        let SaveInput { username, password } = ui.form(&request, until).map_err(closed)?;
        let (password, generated) = match password {
            NewPassword::Typed(password) => (password, false),
            NewPassword::Generate { length, symbols } => {
                let made = passgen::generate(length, symbols)
                    .map_err(|e| SaveOutcome::Refused(format!("{e} Nothing was saved.")))?;
                (made, true)
            }
        };

        // The client can have locked itself while the form was open. Reading
        // an entry would then open its unlock dialog.
        if !matches!(vault.status(), Ok(VaultStatus::Unlocked)) {
            return Err(refused(LOCKED));
        }
        let mut chosen = None;
        let candidates = self.candidates(vault, &page.url, username.as_deref());
        let mut plan = Plan::new(candidates, &password, None);
        if plan.action == Action::Choose {
            may_go_on(p, ui, until)?;
            let choice = SaveChoice {
                host: host.clone(),
                username: username.clone(),
                entries: plan
                    .candidates
                    .iter()
                    .map(|c| SaveEntry {
                        id: c.listed.id.clone(),
                        name: c.listed.name.clone(),
                        folder: c.listed.folder.clone(),
                    })
                    .collect(),
            };
            chosen = Some(ui.choose(&choice, until).map_err(closed)?);
            plan = Plan::new(plan.candidates, &password, chosen.as_ref());
        }

        let kind = match plan.action {
            Action::New => SaveKind::New,
            Action::Already(i) => {
                return Ok(SaveOutcome::Already {
                    entry: plan.name(i),
                })
            }
            Action::Update(i) => SaveKind::Update {
                entry: plan.name(i),
                had_password: plan.candidates[i]
                    .entry
                    .as_ref()
                    .and_then(|e| e.password.as_ref())
                    .is_some_and(|p| !p.is_empty()),
                generated,
            },
            Action::NotEditable(i, why) => SaveKind::NotEditable {
                entry: plan.name(i),
                why,
            },
            // The chosen one isn't in the list that was shown.
            Action::Choose => return Err(SaveOutcome::Cancelled),
        };
        let confirm = SaveConfirm {
            host: host.clone(),
            username: username.clone(),
            kind,
        };
        may_go_on(p, ui, until)?;
        let answer = ui.confirm(&confirm, until).map_err(closed)?;

        self.sync_for_save(vault)?;
        let candidates = self.candidates(vault, &page.url, username.as_deref());
        if Plan::new(candidates, &password, chosen.as_ref()) != plan {
            return Err(refused(VAULT_CHANGED));
        }
        let change = match (answer, &plan.action) {
            (SaveAnswer::New, _) => Change::New(NewEntry {
                name: confirm.new_name(),
                username,
                password: password.clone(),
                origin: page.url.origin(),
            }),
            (SaveAnswer::Update, Action::Update(i)) => match &plan.candidates[*i].entry {
                Some(old) => Change::Update {
                    old,
                    password: &password,
                },
                None => return Err(SaveOutcome::Cancelled),
            },
            // The confirm has no such button.
            _ => return Err(SaveOutcome::Cancelled),
        };

        p.return_to(&page.app);
        p.sleep(self.settings.focus_settle());
        if !is_same_page(&page, &self.read_page(p)?) {
            return Err(refused(PAGE_CHANGED));
        }
        may_go_on(p, ui, until)?;

        let before: HashSet<String> = self
            .index
            .iter()
            .flatten()
            .map(|login| login.id.clone())
            .collect();
        // The only write of a run, whatever comes of it.
        let written = match &change {
            Change::New(new) => vault.add_login(new),
            Change::Update { old, password } => {
                vault.set_password(&old.id, password, old.notes.as_ref().map(|n| n.as_str()))
            }
        };
        let found = self.look(p, vault, &change, &before, written.is_err());
        let entry = match &change {
            Change::New(_) => None,
            Change::Update { old, .. } => Some(old.name.clone()),
        };
        let mut filled = PageFill::NotMeant;
        if let (Found::Good(_), true, Some(guard)) = (&found, generated, guard) {
            filled = self.type_saved(p, ui, &page.focus, guard, &password);
            debug!("saved password into the page: {filled:?}");
        }
        Ok(match (found, entry) {
            (Found::Good(id), None) => SaveOutcome::Saved {
                id,
                host,
                page: filled,
            },
            (Found::Good(id), Some(entry)) => SaveOutcome::Updated {
                id,
                entry,
                page: filled,
            },
            (Found::Unchanged, _) => SaveOutcome::NotSaved,
            (Found::Different, Some(entry)) => SaveOutcome::CheckEntry { entry },
            (Found::Different | Found::Unknown, entry) => SaveOutcome::Uncertain { entry },
        })
    }

    /// Types a generated password that was just saved: into the field that
    /// had the focus at the start, and into an empty field to repeat it right
    /// after that one. `guard` is from the start, so nothing is typed if
    /// anything moved since. Return is never pressed.
    fn type_saved(
        &self,
        p: &dyn Platform,
        ui: &dyn SaveUi,
        start: &FocusedElement,
        mut guard: FocusGuard,
        password: &str,
    ) -> PageFill {
        // The page can have started to show the field's text.
        let still_there = p
            .password_field()
            .is_some_and(|f| f.focus.token == start.token && is_for_new_password(&f));
        if ui.interrupted() || !still_there || self.type_whole(p, &guard, password).is_err() {
            return PageFill::Stopped;
        }
        if !tab_to_repeat(p, start, &mut guard) || ui.interrupted() {
            return PageFill::FirstOnly;
        }
        match self.type_whole(p, &guard, password) {
            Ok(()) => PageFill::Both,
            Err(_) => PageFill::Stopped,
        }
    }

    /// `Ok` only if the focus is still in the field after the last character.
    fn type_whole(
        &self,
        p: &dyn Platform,
        guard: &FocusGuard,
        password: &str,
    ) -> Result<(), StopReason> {
        type_guarded(p, guard, password, &self.settings)?;
        guard.check(p).map(|_| ())
    }

    /// The page in front, after all checks that need no answer about the
    /// login. Unlocks the vault if a browser is in front.
    fn page_to_save(
        &mut self,
        p: &dyn Platform,
        vault: &dyn Vault,
        picker: &dyn Picker,
        ui: &dyn SaveUi,
    ) -> Result<PageContext, SaveOutcome> {
        if !p.accessibility_trusted() {
            return Err(SaveOutcome::Refused(format!(
                "Nothing was saved. wardenfill needs Accessibility permission to read the page. Turn it on in {}.",
                p.permission_setting()
            )));
        }
        // Before an unlock, which would be for nothing.
        let not_here = match p.frontmost_app() {
            None => Some(Refusal::NoFrontmostApp),
            Some(app) => match context::target_for(&app.bundle_id, &self.settings) {
                Some(Target::Browser(_)) => None,
                Some(Target::App(_)) => Some(Refusal::SaveNotInBrowser),
                None => Some(Refusal::UnsupportedApp { name: app.name }),
            },
        };
        if let Some(r) = not_here {
            return Err(SaveOutcome::Refused(r.save_message()));
        }
        // The vault can have been locked since the user asked to save.
        if ui.interrupted() {
            return Err(closed(Closed::Interrupted));
        }
        self.ensure_unlocked(vault).map_err(|e| match e {
            VaultError::UnlockCancelled => refused(LOCKED),
            e => SaveOutcome::Refused(format!(
                "{}. Nothing was saved.",
                e.to_string().trim_end_matches('.')
            )),
        })?;

        let page = self.read_page(p)?;
        self.check_signer(p, picker, &page.app, page.target.name(), "saved")
            .map_err(|out| match out {
                FillOutcome::Refused(why) => SaveOutcome::Refused(why),
                _ => SaveOutcome::Cancelled,
            })?;
        Ok(page)
    }

    fn read_page(&self, p: &dyn Platform) -> Result<PageContext, SaveOutcome> {
        let (app, focus) = self.read_focus(p, false);
        let name = app.as_ref().map(|a| a.name.clone());
        context::resolve_save(app, focus, |b| p.script_tab_url(b), &self.settings)
            .map_err(|r| SaveOutcome::Refused(refusal(p, r, name).save_message()))
    }

    /// A sync with the vault open afterwards. The client syncs while locked
    /// too, and the next command would then open its unlock dialog.
    fn sync_for_save(&mut self, vault: &dyn Vault) -> Result<(), SaveOutcome> {
        match self.sync_and_index(vault) {
            Ok(VaultStatus::Unlocked) => Ok(()),
            Ok(VaultStatus::Locked) => Err(refused(LOCKED)),
            Err(_) => Err(refused(SYNC_FAILED)),
        }
    }

    fn save_request(&self, page: &PageContext, field: Option<&FocusedField>) -> SaveRequest {
        let all = self.index.as_deref().unwrap_or(&[]);
        let usernames = matching::rank(&page.url, all, &self.recent)
            .into_iter()
            .filter_map(|m| self.login(&m.id)?.username.clone());
        let mut notes = Vec::new();
        if page.not_encrypted {
            notes.push("Not encrypted".to_owned());
        }
        notes.extend(source_notes(
            page.single_source,
            page.automation_denied,
            page.target.name(),
        ));
        SaveRequest::new(page.url.host(), notes, usernames, field)
    }

    /// The logins with this username that are saved for the page, by their
    /// real match types. One that can't be read stays in.
    fn candidates(
        &self,
        vault: &dyn Vault,
        page: &PageUrl,
        username: Option<&str>,
    ) -> Vec<Candidate> {
        let mut out: Vec<Candidate> = self
            .index
            .iter()
            .flatten()
            .filter(|l| same_username(l.username.as_deref(), username) && may_match(page, l))
            .filter_map(|listed| {
                let block = vault.edit_block(&listed.id);
                let entry = match block {
                    // Reading it would open the client's password dialog.
                    Some(EditBlock::AsksPassword) => None,
                    _ => vault.entry(&listed.id).ok(),
                };
                let for_page = entry.as_ref().is_none_or(|e| {
                    e.uris
                        .iter()
                        .any(|uri| matching::uri_matches(page, uri).is_some())
                });
                for_page.then(|| Candidate {
                    listed: listed.clone(),
                    block,
                    entry,
                })
            })
            .collect();
        out.sort_by(|a, b| a.listed.id.cmp(&b.listed.id));
        out
    }

    /// Looks at what the vault has after the write, and builds the index
    /// again, so that a new login is in the picker at once. `failed`: the
    /// client reported an error, which doesn't mean that nothing was saved.
    fn look(
        &mut self,
        p: &dyn Platform,
        vault: &dyn Vault,
        change: &Change,
        before: &HashSet<String>,
        failed: bool,
    ) -> Found {
        // After a success the client has synced by itself.
        if failed && self.sync_client(vault).is_err() {
            return Found::Unknown;
        }
        let mut found = Found::Unknown;
        for look in 0..LOOKS {
            if look > 0 {
                p.sleep(LOOK_AGAIN);
            }
            // Never an unlock from here.
            if !matches!(vault.status(), Ok(VaultStatus::Unlocked)) {
                return Found::Unknown;
            }
            found = match (self.build_index(vault), change) {
                (Err(_), _) => Found::Unknown,
                (Ok(()), Change::New(new)) => self.look_for_new(vault, new, before, failed),
                (Ok(()), Change::Update { old, password }) => {
                    self.look_at_updated(vault, old, password, failed)
                }
            };
            if matches!(found, Found::Good(_) | Found::Unchanged) {
                break;
            }
        }
        found
    }

    fn look_for_new(
        &self,
        vault: &dyn Vault,
        new: &NewEntry,
        before: &HashSet<String>,
        failed: bool,
    ) -> Found {
        let username = new.username.as_deref().unwrap_or_default();
        let added: Vec<&str> = self
            .index
            .iter()
            .flatten()
            .filter(|l| !before.contains(&l.id))
            .filter(|l| l.name == new.name && l.username.as_deref().unwrap_or_default() == username)
            .map(|l| l.id.as_str())
            // Not ours, and reading it would open the client's dialog.
            .filter(|id| vault.edit_block(id) != Some(EditBlock::AsksPassword))
            .collect();
        let good: Vec<&str> = added
            .iter()
            .copied()
            .filter(|id| vault.entry(id).is_ok_and(|now| is_as_added(&now, new)))
            .collect();
        match good[..] {
            [id] => Found::Good(id.into()),
            [] if added.is_empty() && failed => Found::Unchanged,
            _ => Found::Unknown,
        }
    }

    fn look_at_updated(
        &self,
        vault: &dyn Vault,
        old: &Entry,
        password: &Zeroizing<String>,
        failed: bool,
    ) -> Found {
        // The client would take the ID of an entry that is gone for a name.
        if self.login(&old.id).is_none() {
            return Found::Unknown;
        }
        if vault.edit_block(&old.id) == Some(EditBlock::AsksPassword) {
            return Found::Different;
        }
        match vault.entry(&old.id) {
            Err(_) => Found::Unknown,
            Ok(now) if is_as_updated(&now, old, password) => Found::Good(now.id.clone()),
            Ok(now) if failed && now == *old => Found::Unchanged,
            Ok(_) => Found::Different,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXACT: Option<MatchType> = Some(MatchType::Exact);

    fn login(id: &str, uri: &str) -> LoginMeta {
        LoginMeta {
            id: id.into(),
            name: format!("Entry {id}"),
            username: Some("alice".into()),
            folder: None,
            uris: vec![SavedUri {
                uri: uri.into(),
                match_type: None,
            }],
            has_totp: false,
            match_types_known: false,
        }
    }

    fn secret(s: &str) -> Zeroizing<String> {
        Zeroizing::new(format!("wfsecret-{s}"))
    }

    fn candidate(id: &str, block: Option<EditBlock>) -> Candidate {
        let listed = login(id, "https://shop.example.com");
        Candidate {
            entry: Some(Entry {
                id: id.into(),
                name: listed.name.clone(),
                folder: None,
                username: Some(Zeroizing::new("alice".into())),
                password: Some(secret("old")),
                totp: None,
                uris: listed.uris.clone(),
                notes: None,
                fields: Vec::new(),
                history: Vec::new(),
            }),
            listed,
            block,
        }
    }

    #[test]
    fn save_decides_between_new_update_and_nothing() {
        let new = secret("new");
        let old = secret("old");
        let own_key = Some(EditBlock::OwnKey);
        assert_eq!(decide(&[], &new, None), Action::New);
        let one = [candidate("a", None)];
        assert_eq!(decide(&one, &new, None), Action::Update(0));
        assert_eq!(decide(&one, &old, None), Action::Already(0));
        assert_eq!(
            decide(&[candidate("a", own_key)], &old, None),
            Action::Already(0)
        );
        assert!(matches!(
            decide(&[candidate("a", own_key)], &new, None),
            Action::NotEditable(0, why) if why.contains("encryption key")
        ));

        let two = [candidate("a", None), candidate("b", own_key)];
        let entry = |id: &str| SaveTarget::Entry(id.into());
        assert_eq!(decide(&two, &new, None), Action::Choose);
        assert_eq!(decide(&two, &new, Some(&entry("a"))), Action::Update(0));
        assert!(matches!(
            decide(&two, &new, Some(&entry("b"))),
            Action::NotEditable(1, _)
        ));
        assert_eq!(decide(&two, &new, Some(&SaveTarget::New)), Action::New);
        // The chosen one is gone.
        assert_eq!(decide(&two, &new, Some(&entry("c"))), Action::Choose);
    }

    #[test]
    fn save_edits_only_an_entry_that_was_read() {
        let mut c = candidate("a", None);
        assert_eq!(why_not_editable(&c), None);
        c.entry.as_mut().unwrap().notes = Some(Zeroizing::new("# codes".into()));
        assert!(why_not_editable(&c).unwrap().contains("notes"));
        c.entry = None;
        assert!(why_not_editable(&c).is_some());
        for block in [
            EditBlock::OwnKey,
            EditBlock::AsksPassword,
            EditBlock::Organization,
            EditBlock::Client,
            EditBlock::Unknown,
        ] {
            assert!(why_not_editable(&candidate("a", Some(block))).is_some());
        }
    }

    #[test]
    fn save_plans_differ_when_any_part_of_a_candidate_does() {
        let plan = |change: fn(&mut Candidate)| {
            let mut c = candidate("a", None);
            change(&mut c);
            Plan::new(vec![c], "wfsecret-new", None)
        };
        assert!(plan(|_| ()) == plan(|_| ()));
        let changes: [fn(&mut Candidate); 5] = [
            |c| c.listed.folder = Some("Home".into()),
            |c| c.block = Some(EditBlock::Unknown),
            |c| c.entry = None,
            |c| c.entry.as_mut().unwrap().password = None,
            |c| c.entry.as_mut().unwrap().uris[0].match_type = EXACT,
        ];
        for change in changes {
            assert!(plan(change) != plan(|_| ()));
        }
    }

    #[test]
    fn save_compares_usernames_without_case_and_spaces() {
        assert!(same_username(
            Some(" Alice@Example.com "),
            Some("alice@example.com")
        ));
        assert!(same_username(Some("JÜRGEN"), Some("jürgen")));
        assert!(same_username(None, Some(" ")));
        assert!(!same_username(None, Some("alice")));
        assert!(!same_username(Some("alice"), Some("alice2")));
    }

    #[test]
    fn save_tries_an_address_that_looks_like_a_pattern_as_one() {
        let page = PageUrl::parse("https://login.example.com/join").unwrap();
        for (uri, may) in [
            ("https://example.com", true),
            (r"^https://.*\.example\.com/", true),
            (r"https://(login|www)\.example\.com/.*", true),
            (r"^https://.*\.example\.org/", false),
            ("https://other.example.org", false),
            // As a pattern this would match, but it isn't one.
            ("https://login.example.co", false),
        ] {
            assert_eq!(may_match(&page, &login("a", uri)), may, "{uri}");
        }
        // A list with match types needs no guess.
        let mut known = login("a", r"^https://.*\.example\.com/");
        known.match_types_known = true;
        assert!(!may_match(&page, &known));
    }

    #[test]
    fn save_messages_say_whether_something_was_saved() {
        let entry = || "My shop".to_string();
        for (out, says) in [
            (
                SaveOutcome::Uncertain { entry: None },
                "may have been saved. Check the vault.",
            ),
            (
                SaveOutcome::Uncertain {
                    entry: Some(entry()),
                },
                "\"My shop\" may have been saved. Check the vault.",
            ),
            (
                SaveOutcome::CheckEntry { entry: entry() },
                "Check \"My shop\" in the web vault.",
            ),
            (SaveOutcome::Already { entry: entry() }, "Already saved"),
            (SaveOutcome::NotSaved, "Nothing was saved."),
            (closed(Closed::TimedOut), "Nothing was saved."),
            (closed(Closed::Interrupted), "Nothing was saved."),
        ] {
            assert!(out.message().unwrap().contains(says), "{out:?}");
        }
        assert_eq!(closed(Closed::Cancelled).message(), None);
    }
}
