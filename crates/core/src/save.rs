//! Saving a login: what the user is asked, and the check of an entry's notes
//! (spec: login-save). How the windows behave is in `save_model`.

use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use crate::platform::{FieldKind, FocusedField};

/// How long the user has from the moment the form opens, over all windows.
pub const TIME_LIMIT: Duration = Duration::from_secs(5 * 60);

/// Why generating is off while the focus is in a field for the password in
/// use now.
pub const CURRENT_PASSWORD_HINT: &str = "Click into the new password's field first.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordWay {
    Generate,
    /// Typed into wardenfill's own window.
    Type,
}

/// Whether the window may generate a password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Generate {
    /// `will_fill`: it is typed into the page after it was saved. If not, it
    /// is only saved, and the window says so.
    Allowed { will_fill: bool },
    /// Not now, with a hint what to do. Typing stays possible.
    Refused(&'static str),
}

/// What the form shows and offers at the start. Nothing secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveRequest {
    /// Host of the page (punycode for IDNs).
    pub host: String,
    /// Markers such as "Not encrypted" or "Site not confirmed".
    pub notes: Vec<String>,
    /// Usernames already saved for the site, to choose from.
    pub usernames: Vec<String>,
    /// The choice that is selected at the start.
    pub way: PasswordWay,
    pub generate: Generate,
}

impl SaveRequest {
    /// `field` is what had the focus at the start (`Platform::password_field`).
    pub fn new(
        host: String,
        notes: Vec<String>,
        saved_usernames: impl IntoIterator<Item = String>,
        field: Option<&FocusedField>,
    ) -> Self {
        let field = field.filter(|f| f.focus.in_web_content);
        let kind = field.map_or(FieldKind::Other, |f| f.focus.kind);
        let current =
            kind != FieldKind::Other && field.is_some_and(|f| f.hints.is_current_password());
        let will_fill = kind == FieldKind::Secure && !current;
        let mut usernames: Vec<String> = Vec::new();
        for name in saved_usernames {
            if !name.trim().is_empty() && !usernames.contains(&name) {
                usernames.push(name);
            }
        }
        Self {
            host,
            notes,
            usernames,
            way: if will_fill {
                PasswordWay::Generate
            } else {
                PasswordWay::Type
            },
            generate: if current {
                Generate::Refused(CURRENT_PASSWORD_HINT)
            } else {
                Generate::Allowed { will_fill }
            },
        }
    }
}

/// What the user entered in the form.
#[derive(Debug, PartialEq, Eq)]
pub struct SaveInput {
    /// Without spaces at its ends. `None`: a login without a username.
    pub username: Option<String>,
    pub password: NewPassword,
}

#[derive(PartialEq, Eq)]
pub enum NewPassword {
    /// To make with `passgen::generate`.
    Generate { length: usize, symbols: bool },
    /// Exactly as typed.
    Typed(Zeroizing<String>),
}

impl std::fmt::Debug for NewPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Generate { .. } => "Generate",
            Self::Typed(_) => "Typed(<redacted>)",
        })
    }
}

/// Why a window closed without an answer. Nothing is saved then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed {
    /// Cancel, Escape or the window's close button.
    Cancelled,
    /// `TIME_LIMIT` is over.
    TimedOut,
    /// Lock, sleep, screen lock or user switch.
    Interrupted,
}

/// The question which of several logins with this username is meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveChoice {
    pub host: String,
    pub username: Option<String>,
    pub entries: Vec<SaveEntry>,
}

/// One saved login in `SaveChoice`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveEntry {
    pub id: String,
    pub name: String,
    pub folder: Option<String>,
}

impl SaveChoice {
    pub fn title(&self) -> String {
        format!(
            "Several logins are saved for {}, {}. Which one gets the new password?",
            self.host,
            username_text(self.username.as_deref())
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveTarget {
    /// The entry with this ID.
    Entry(String),
    New,
}

/// What a confirm is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveKind {
    /// Before the form, when only one source could read the page's address.
    /// It allows no write.
    Site,
    New,
    Update {
        /// Name of the entry.
        entry: String,
        /// It has a password now, which goes into its history.
        had_password: bool,
        generated: bool,
    },
    /// The matching entry can't be edited without a loss, so a new login is
    /// offered instead.
    NotEditable {
        entry: String,
        /// Why, as a whole sentence. Fixed text: nothing read from the vault
        /// can get in here.
        why: &'static str,
    },
}

/// One question before something is saved. It has no place for a password or
/// its length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveConfirm {
    pub host: String,
    pub username: Option<String>,
    pub kind: SaveKind,
}

/// What the user agreed to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveAnswer {
    /// Go on with this site (`SaveKind::Site`).
    Continue,
    /// Save a new login, named `SaveConfirm::new_name`.
    New,
    /// Change the password of the entry.
    Update,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveButton {
    pub label: &'static str,
    /// `None` is Cancel.
    pub answer: Option<SaveAnswer>,
}

fn username_text(username: Option<&str>) -> String {
    match username {
        Some(name) => format!("username {name}"),
        None => "no username".into(),
    }
}

impl SaveConfirm {
    /// The name that a new login gets if the user agrees to one here.
    pub fn new_name(&self) -> String {
        match self.kind {
            SaveKind::NotEditable { .. } => format!("{} (new password)", self.host),
            _ => self.host.clone(),
        }
    }

    pub fn question(&self) -> String {
        let username = username_text(self.username.as_deref());
        match &self.kind {
            SaveKind::Site => format!(
                "The site couldn't be confirmed from the page itself. Save a login for {} anyway?",
                self.host
            ),
            SaveKind::New | SaveKind::NotEditable { .. } => {
                format!("Save a new login for {}, {username}?", self.host)
            }
            SaveKind::Update { entry, .. } => {
                format!(
                    "Change the password of \"{entry}\" ({}, {username})?",
                    self.host
                )
            }
        }
    }

    /// What to know before answering, one sentence or two each.
    pub fn warnings(&self) -> Vec<String> {
        match &self.kind {
            SaveKind::Site | SaveKind::New => Vec::new(),
            SaveKind::Update {
                had_password,
                generated,
                ..
            } => {
                let mut out = Vec::new();
                if *generated {
                    out.push("Fill the current password on the page first. Afterwards the hotkey fills the new one.".to_owned());
                }
                if *had_password {
                    out.push("The old password stays in the entry's history.".to_owned());
                }
                out.push("A passkey in the entry, and its own \"autofill on page load\" setting, would be removed. wardenfill can't see whether there are any.".to_owned());
                out
            }
            SaveKind::NotEditable { entry, why } => vec![
                format!("\"{entry}\" can't be changed safely. {why}"),
                format!(
                    "A new login \"{}\" is saved instead. \"{entry}\" stays as it is, and you can delete it in the web vault.",
                    self.new_name()
                ),
            ],
        }
    }

    /// Cancel comes first and is the default.
    pub fn buttons(&self) -> Vec<SaveButton> {
        let button = |label, answer| SaveButton {
            label,
            answer: Some(answer),
        };
        let mut out = vec![SaveButton {
            label: "Cancel",
            answer: None,
        }];
        match self.kind {
            SaveKind::Site => out.push(button("Continue", SaveAnswer::Continue)),
            SaveKind::New => out.push(button("Save", SaveAnswer::New)),
            SaveKind::Update { .. } => {
                out.push(button("Update", SaveAnswer::Update));
                out.push(button("Save as a new login", SaveAnswer::New));
            }
            SaveKind::NotEditable { .. } => {
                out.push(button("Save as a new login", SaveAnswer::New));
            }
        }
        out
    }
}

/// wardenfill's own window for saving. Every question closes by itself when
/// `until` is reached or `interrupted` becomes true; `save_model` has the
/// behaviour.
pub trait SaveUi {
    fn form(&self, request: &SaveRequest, until: Instant) -> Result<SaveInput, Closed>;
    fn choose(&self, choice: &SaveChoice, until: Instant) -> Result<SaveTarget, Closed>;
    fn confirm(&self, confirm: &SaveConfirm, until: Instant) -> Result<SaveAnswer, Closed>;
    /// The vault was locked, or the Mac slept, locked its screen or changed
    /// the user, since the user asked to save. It never becomes false again.
    fn interrupted(&self) -> bool;
}

/// Whether an entry's notes come back unchanged from the clients' `edit`,
/// which takes them as the text after the first line. No notes and empty
/// notes count as the same.
pub fn notes_survive_edit(notes: Option<&str>) -> bool {
    let notes = notes.unwrap_or_default();
    after_edit(notes).as_str() == notes
}

/// What `edit` makes of the notes: the same steps as `parse_editor` in the
/// source of `bwx-cli` 2.3.1 and `rbw` 1.15.0.
fn after_edit(notes: &str) -> Zeroizing<String> {
    // One more for the line break after the last line.
    let mut out = Zeroizing::new(String::with_capacity(notes.len() + 1));
    for line in notes
        .lines()
        .skip_while(|line| line.is_empty())
        .filter(|line| !line.starts_with('#'))
    {
        out.push_str(line);
        out.push('\n');
    }
    while out.ends_with('\n') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn confirm(username: Option<&str>, kind: SaveKind) -> SaveConfirm {
        SaveConfirm {
            host: "shop.example.com".into(),
            username: username.map(str::to_owned),
            kind,
        }
    }

    fn update(had_password: bool, generated: bool) -> SaveKind {
        SaveKind::Update {
            entry: "My shop".into(),
            had_password,
            generated,
        }
    }

    fn labels(c: &SaveConfirm) -> Vec<&'static str> {
        c.buttons().iter().map(|b| b.label).collect()
    }

    #[test]
    fn a_new_login_names_the_site_and_the_username() {
        let c = confirm(Some("alice@example.com"), SaveKind::New);
        assert_eq!(
            c.question(),
            "Save a new login for shop.example.com, username alice@example.com?"
        );
        assert!(c.warnings().is_empty());
        assert_eq!(labels(&c), ["Cancel", "Save"]);
        assert_eq!(c.new_name(), "shop.example.com");

        let c = confirm(None, SaveKind::New);
        assert_eq!(
            c.question(),
            "Save a new login for shop.example.com, no username?"
        );
    }

    #[test]
    fn an_update_names_the_entry_and_what_it_would_lose() {
        let c = confirm(Some("alice"), update(true, false));
        assert_eq!(
            c.question(),
            "Change the password of \"My shop\" (shop.example.com, username alice)?"
        );
        let warnings = c.warnings().join(" ");
        assert!(warnings.contains("old password stays in the entry's history"));
        assert!(warnings.contains("passkey"));
        assert!(warnings.contains("autofill on page load"));
        assert!(!warnings.contains("current password"));
        assert_eq!(labels(&c), ["Cancel", "Update", "Save as a new login"]);
        assert_eq!(c.new_name(), "shop.example.com");

        // Nothing goes into the history if there was no password.
        let warnings = confirm(None, update(false, false)).warnings().join(" ");
        assert!(!warnings.contains("history"));
        assert!(warnings.contains("passkey"));

        let warnings = confirm(None, update(true, true)).warnings();
        assert!(warnings[0].starts_with("Fill the current password on the page first."));
    }

    #[test]
    fn an_entry_that_cannot_be_edited_gets_a_new_login_beside_it() {
        let c = confirm(
            Some("alice"),
            SaveKind::NotEditable {
                entry: "My shop".into(),
                why: "It has its own encryption key.",
            },
        );
        assert_eq!(
            c.question(),
            "Save a new login for shop.example.com, username alice?"
        );
        let warnings = c.warnings().join(" ");
        assert!(warnings.contains("It has its own encryption key."));
        assert!(warnings.contains("\"shop.example.com (new password)\""));
        assert!(warnings.contains("delete it in the web vault"));
        assert_eq!(c.new_name(), "shop.example.com (new password)");
        assert_eq!(labels(&c), ["Cancel", "Save as a new login"]);
    }

    #[test]
    fn only_an_update_can_be_answered_with_update() {
        for (kind, answers) in [
            (SaveKind::Site, vec![SaveAnswer::Continue]),
            (SaveKind::New, vec![SaveAnswer::New]),
            (
                update(true, true),
                vec![SaveAnswer::Update, SaveAnswer::New],
            ),
            (
                SaveKind::NotEditable {
                    entry: "My shop".into(),
                    why: "Why.",
                },
                vec![SaveAnswer::New],
            ),
        ] {
            let c = confirm(None, kind);
            let buttons = c.buttons();
            assert_eq!(buttons[0].answer, None, "Cancel comes first");
            let given: Vec<_> = buttons[1..].iter().filter_map(|b| b.answer).collect();
            assert_eq!(given, answers);
            assert!(c.question().contains("shop.example.com"));
        }
    }

    #[test]
    fn several_logins_are_asked_about_with_site_and_username() {
        let mut choice = SaveChoice {
            host: "shop.example.com".into(),
            username: Some("alice".into()),
            entries: Vec::new(),
        };
        assert!(choice.title().contains("shop.example.com, username alice"));
        choice.username = None;
        assert!(choice.title().contains("shop.example.com, no username"));
    }

    #[test]
    fn debug_shows_no_password() {
        let input = SaveInput {
            username: Some("alice".into()),
            password: NewPassword::Typed(Zeroizing::new("wfsecret-typed".into())),
        };
        assert!(!format!("{input:?}").contains("wfsecret"));
    }

    #[test]
    fn notes_that_edit_keeps() {
        for notes in [
            None,
            Some(""),
            Some("one line"),
            Some("two\nlines"),
            Some("a gap\n\nin the middle"),
            Some(" # not at the start of the line"),
            Some("  spaces at the ends  "),
            Some("a tab\tand ünïcödé"),
        ] {
            assert!(notes_survive_edit(notes), "{notes:?}");
        }
    }

    #[test]
    fn notes_that_edit_would_change() {
        for notes in [
            "# recovery codes",
            "codes:\n# 1234\n5678",
            "\nblank first",
            "blank last\n",
            "two blank last\n\n",
            "\n",
            "windows\r\nline breaks",
        ] {
            assert!(!notes_survive_edit(Some(notes)), "{notes:?}");
        }
    }
}
