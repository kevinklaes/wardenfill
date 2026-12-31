//! The behaviour of the login and card pickers, with no UI (spec: credential-fill, change
//! add-native-picker). The macOS panel draws this model and feeds it keys;
//! tests drive the same model with key sequences.
//!
//! Keys: type to search every login, ↑/↓ to move, Return to fill, ⌘1 to
//! copy the username, ⌘2 to copy the password, ⌘3 to fill the one-time
//! code (any row; the engine refuses a login without one), Escape to close. Clicking a row fills it.
//! In a list of cards no row is preselected, and ⌘1, ⌘2 and ⌘3 do nothing.

use crate::platform::{CardPickerRequest, PickerAction, PickerChoice, PickerItem, PickerRequest};

/// Most rows shown at once; the list scrolls to keep the selection visible.
pub const VISIBLE_ROWS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Return,
    Escape,
    Char(char),
    Backspace,
    /// ⌘1
    CopyUsername,
    /// ⌘2
    CopyPassword,
    /// ⌘3
    FillCode,
    /// Click on the visible row at this position (0 = top visible row).
    Click(usize),
}

#[derive(Debug, Clone)]
pub struct PickerModel {
    request: PickerRequest,
    /// Set for a list of cards; `request` then holds the cards as rows.
    cards: Option<CardPickerRequest>,
    query: String,
    rows: Vec<PickerItem>,
    selected: Option<usize>,
    top: usize,
}

impl PickerModel {
    pub fn new(request: PickerRequest) -> Self {
        let mut m = Self {
            rows: request.items.clone(),
            selected: request.preselect.filter(|&i| i < request.items.len()),
            request,
            cards: None,
            query: String::new(),
            top: 0,
        };
        m.scroll_to_selection();
        m
    }

    /// A list of cards, with the same rows, search and scrolling.
    pub fn for_cards(request: CardPickerRequest) -> Self {
        let items = request
            .cards
            .iter()
            .map(|c| PickerItem {
                id: c.id.clone(),
                name: c.name.clone(),
                // The row's second line.
                username: c.brand.clone(),
                matched: true,
                has_totp: false,
            })
            .collect();
        let mut m = Self::new(PickerRequest {
            host: request.tab_host.clone(),
            items,
            preselect: None,
            notes: request.shown_notes(),
            others: Vec::new(),
        });
        m.cards = Some(request);
        m
    }

    /// The list has cards, not logins.
    pub fn is_for_cards(&self) -> bool {
        self.cards.is_some()
    }

    pub fn title(&self) -> String {
        match &self.cards {
            Some(c) => c.title(),
            None => format!("Fill a login on {}", self.request.host),
        }
    }

    pub fn notes(&self) -> &[String] {
        &self.request.notes
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// Placeholder for the empty search field.
    pub fn search_hint(&self) -> &'static str {
        if self.is_for_cards() {
            "Search cards"
        } else {
            "Search all logins"
        }
    }

    pub fn rows(&self) -> &[PickerItem] {
        &self.rows
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected_item(&self) -> Option<&PickerItem> {
        self.selected.and_then(|i| self.rows.get(i))
    }

    /// Index of the first visible row, and the visible rows.
    pub fn visible(&self) -> (usize, &[PickerItem]) {
        let end = (self.top + VISIBLE_ROWS).min(self.rows.len());
        (self.top, &self.rows[self.top..end])
    }

    /// One line per row: name, and the username (or a card's brand) when
    /// there is one.
    pub fn row_text(item: &PickerItem) -> (String, String) {
        let detail = match (&item.username, item.matched) {
            (Some(u), true) => u.clone(),
            (Some(u), false) => format!("{u} · not saved for this site"),
            (None, true) => String::new(),
            (None, false) => "not saved for this site".into(),
        };
        (item.name.clone(), detail)
    }

    /// What the keyboard can do now, for the panel's bottom line.
    pub fn hints(&self) -> String {
        let Some(item) = self.selected_item() else {
            return if self.rows.is_empty() {
                if let Some(c) = &self.cards {
                    if c.cards.is_empty() {
                        format!("{} · esc close", c.empty_text())
                    } else {
                        "No card matches · esc close".into()
                    }
                } else if self.query.is_empty() {
                    "No logins in the vault · esc close".into()
                } else {
                    "No login matches · esc close".into()
                }
            } else {
                "↑↓ choose · esc close".into()
            };
        };
        let _ = item;
        "↩ or click fills · esc closes".into()
    }

    /// Feeds one key. Returns the user's choice once the picker should close.
    pub fn key(&mut self, key: Key) -> Option<PickerChoice> {
        match key {
            Key::Escape => return Some(PickerChoice::Cancelled),
            Key::Up => {
                self.selected = match self.selected {
                    Some(0) | None if !self.rows.is_empty() => Some(0),
                    Some(i) => Some(i - 1),
                    None => None,
                };
            }
            Key::Down => {
                self.selected = match self.selected {
                    None if !self.rows.is_empty() => Some(0),
                    Some(i) if i + 1 < self.rows.len() => Some(i + 1),
                    s => s,
                };
            }
            Key::Char(c) if !c.is_control() => {
                self.query.push(c);
                self.refilter();
            }
            Key::Char(_) => {}
            Key::Backspace => {
                if self.query.pop().is_some() {
                    self.refilter();
                }
            }
            Key::Return => return self.choose(PickerAction::Fill),
            Key::CopyUsername => return self.choose(PickerAction::CopyUsername),
            Key::CopyPassword => return self.choose(PickerAction::CopyPassword),
            // The vault list doesn't say which logins have a code, so this
            // is offered on every row; the engine checks the item.
            Key::FillCode => return self.choose(PickerAction::FillCode),
            Key::Click(pos) => {
                let i = self.top + pos;
                if i < self.rows.len() {
                    self.selected = Some(i);
                    return self.choose(PickerAction::Fill);
                }
            }
        }
        self.scroll_to_selection();
        None
    }

    /// Replaces the search text (the panel's search box reports its whole
    /// text on each change).
    pub fn set_query(&mut self, text: &str) {
        if text != self.query {
            self.query = text.to_string();
            self.refilter();
        }
    }

    fn choose(&self, action: PickerAction) -> Option<PickerChoice> {
        if self.is_for_cards() && action != PickerAction::Fill {
            return None;
        }
        self.selected_item().map(|i| PickerChoice::Item {
            id: i.id.clone(),
            action,
        })
    }

    fn scroll_to_selection(&mut self) {
        let Some(s) = self.selected else {
            self.top = 0;
            return;
        };
        if s < self.top {
            self.top = s;
        } else if s >= self.top + VISIBLE_ROWS {
            self.top = s + 1 - VISIBLE_ROWS;
        }
    }

    /// Empty search: the rows the engine listed, with its preselection.
    /// Otherwise: every login (listed first, then the rest by name) whose
    /// name or username contains each word typed, first row selected.
    fn refilter(&mut self) {
        let words: Vec<String> = self
            .query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        if words.is_empty() {
            self.rows = self.request.items.clone();
            self.selected = self.request.preselect.filter(|&i| i < self.rows.len());
        } else {
            let hit = |i: &PickerItem| {
                let hay = format!(
                    "{} {}",
                    i.name.to_lowercase(),
                    i.username.as_deref().unwrap_or("").to_lowercase()
                );
                words.iter().all(|w| hay.contains(w.as_str()))
            };
            self.rows = self
                .request
                .items
                .iter()
                .chain(self.request.others.iter())
                .filter(|i| hit(i))
                .cloned()
                .collect();
            self.selected = (!self.rows.is_empty()).then_some(0);
        }
        self.top = 0;
        self.scroll_to_selection();
    }
}

/// A picker that answers from a key sequence through the model: what the
/// panel does, without the panel. Used by tests and by the Mac test runner.
pub struct KeyScriptPicker {
    pub keys: Vec<Key>,
    pub confirm_answer: bool,
}

impl KeyScriptPicker {
    fn run(&self, mut m: PickerModel) -> PickerChoice {
        for k in &self.keys {
            if let Some(c) = m.key(k.clone()) {
                return c;
            }
        }
        PickerChoice::Cancelled
    }
}

impl crate::platform::Picker for KeyScriptPicker {
    fn pick(&self, request: &PickerRequest) -> PickerChoice {
        self.run(PickerModel::new(request.clone()))
    }

    fn pick_card(&self, request: &CardPickerRequest) -> Option<String> {
        self.run(PickerModel::for_cards(request.clone())).filled()
    }

    fn confirm(&self, _message: &str) -> bool {
        self.confirm_answer
    }
}

/// Parses a key script such as `"down down ret"` or `"type:git ret"`:
/// words `up`, `down`, `ret`, `esc`, `bs`, `cmd1`, `cmd2`, `cmd3`,
/// `click:N`, and `type:TEXT` for each character of TEXT.
pub fn parse_key_script(s: &str) -> Result<Vec<Key>, String> {
    let mut keys = Vec::new();
    for w in s.split_whitespace() {
        match w {
            "up" => keys.push(Key::Up),
            "down" => keys.push(Key::Down),
            "ret" => keys.push(Key::Return),
            "esc" => keys.push(Key::Escape),
            "bs" => keys.push(Key::Backspace),
            "cmd1" => keys.push(Key::CopyUsername),
            "cmd2" => keys.push(Key::CopyPassword),
            "cmd3" => keys.push(Key::FillCode),
            _ => {
                if let Some(t) = w.strip_prefix("type:") {
                    keys.extend(t.chars().map(|c| {
                        if c == '_' {
                            Key::Char(' ')
                        } else {
                            Key::Char(c)
                        }
                    }));
                } else if let Some(n) = w.strip_prefix("click:") {
                    keys.push(Key::Click(n.parse().map_err(|_| format!("bad key {w:?}"))?));
                } else {
                    return Err(format!("unknown key {w:?}"));
                }
            }
        }
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::CardMeta;
    use crate::platform::Picker;

    fn card(id: &str, name: &str, brand: Option<&str>) -> CardMeta {
        CardMeta {
            id: id.into(),
            name: name.into(),
            brand: brand.map(str::to_string),
        }
    }

    fn request(cards: Vec<CardMeta>) -> CardPickerRequest {
        CardPickerRequest {
            tab_host: "shop.example.com".into(),
            cards,
            ..Default::default()
        }
    }

    #[test]
    fn card_040_no_row_is_preselected_and_return_alone_does_nothing() {
        let mut m = PickerModel::for_cards(request(vec![card("a", "Everyday card", None)]));
        assert_eq!(m.selected(), None);
        assert_eq!(m.key(Key::Return), None);
        assert_eq!(m.selected(), None, "Return selects nothing either");

        // A search selects its first hit; clearing it selects nothing again.
        m.key(Key::Char('e'));
        assert_eq!(m.selected(), Some(0));
        m.key(Key::Backspace);
        assert_eq!(m.selected(), None);
        assert_eq!(m.key(Key::Return), None);
        m.set_query(" ");
        assert_eq!(m.key(Key::Return), None, "a space is no search");
    }

    #[test]
    fn card_041_title_rows_and_notes() {
        let mut r = request(vec![
            card("a", "Everyday card", Some("Visa")),
            card("b", "Work card", None),
        ]);
        let m = PickerModel::for_cards(r.clone());
        assert_eq!(m.title(), "Fill a card on shop.example.com");
        assert_eq!(m.search_hint(), "Search cards");
        assert!(m.notes().is_empty());
        let rows: Vec<_> = m.rows().iter().map(PickerModel::row_text).collect();
        assert_eq!(
            rows,
            [
                ("Everyday card".to_string(), "Visa".to_string()),
                ("Work card".to_string(), String::new()),
            ]
        );

        r.frame_host = Some("pay.example.net".into());
        r.notes = vec!["Site not confirmed".into()];
        assert_eq!(
            PickerModel::for_cards(r).notes(),
            ["Payment field from pay.example.net", "Site not confirmed"]
        );
    }

    #[test]
    fn card_103_copy_and_code_keys_do_nothing_for_cards() {
        let mut m = PickerModel::for_cards(request(vec![card("a", "Everyday card", None)]));
        m.key(Key::Down);
        assert_eq!(m.selected(), Some(0));
        for k in [Key::CopyUsername, Key::CopyPassword, Key::FillCode] {
            assert_eq!(m.key(k.clone()), None, "{k:?}");
        }
        assert_eq!(
            m.key(Key::Return).and_then(PickerChoice::filled).as_deref(),
            Some("a")
        );
    }

    #[test]
    fn an_empty_card_list_says_why() {
        let mut r = request(vec![]);
        let mut m = PickerModel::for_cards(r.clone());
        assert_eq!(m.hints(), "No cards in the vault · esc close");
        assert_eq!(m.key(Key::Down), None);
        assert_eq!(m.key(Key::Return), None);

        r.empty_reason = Some("bwx can't list or read card entries".into());
        let mut m = PickerModel::for_cards(r);
        m.set_query("work");
        assert_eq!(
            m.hints(),
            "bwx can't list or read card entries · esc close",
            "also while searching"
        );

        let mut m = PickerModel::for_cards(request(vec![card("a", "Everyday card", None)]));
        m.set_query("work");
        assert_eq!(m.hints(), "No card matches · esc close");
    }

    #[test]
    fn a_key_script_picks_a_card_or_nothing() {
        let r = request(vec![
            card("a", "Everyday card", None),
            card("b", "Work card", None),
        ]);
        for (script, picked) in [
            ("ret", None),
            ("down ret", Some("a")),
            ("down down ret", Some("b")),
            ("type:work ret", Some("b")),
            ("click:1", Some("b")),
            ("click:2", None),
            ("down cmd1 cmd2 cmd3", None),
            ("down esc", None),
        ] {
            let p = KeyScriptPicker {
                keys: parse_key_script(script).unwrap(),
                confirm_answer: true,
            };
            assert_eq!(p.pick_card(&r).as_deref(), picked, "{script}");
        }
    }
}
