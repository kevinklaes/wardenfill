//! First picker: AppleScript `choose from list` and `display dialog`.
//!
//! This takes focus away from the browser while it's open; the engine gives
//! focus back and re-checks that the same field is focused before typing.
//! A non-activating native panel (spec spike 0.5) replaces it later.

use wardenfill_core::platform::{
    CardPickerRequest, Picker, PickerAction, PickerChoice, PickerRequest,
};

use crate::osascript::{self, quote, OsaError};

/// Row labels: "1. Name (username)". The number maps the answer back to the
/// item even when two rows read the same.
pub fn row_labels(req: &PickerRequest) -> Vec<String> {
    numbered(
        req.items
            .iter()
            .map(|i| (i.name.as_str(), i.username.as_deref())),
    )
}

/// The same for cards: "1. Name (brand)".
pub fn card_labels(req: &CardPickerRequest) -> Vec<String> {
    numbered(
        req.cards
            .iter()
            .map(|c| (c.name.as_str(), c.brand.as_deref())),
    )
}

fn numbered<'a>(rows: impl Iterator<Item = (&'a str, Option<&'a str>)>) -> Vec<String> {
    rows.enumerate()
        .map(|(i, (name, detail))| match detail {
            Some(d) => format!("{}. {name} ({d})", i + 1),
            None => format!("{}. {name}", i + 1),
        })
        .collect()
}

pub fn prompt(req: &PickerRequest) -> String {
    with_notes(format!("Fill a login on {}", req.host), &req.notes)
}

pub fn card_prompt(req: &CardPickerRequest) -> String {
    with_notes(req.title(), &req.shown_notes())
}

fn with_notes(mut p: String, notes: &[String]) -> String {
    for n in notes {
        p.push_str(" · ");
        p.push_str(n);
    }
    p
}

/// Builds the `choose from list` script.
pub fn choose_script(req: &PickerRequest) -> String {
    list_script(&row_labels(req), req.preselect, &prompt(req))
}

/// The same for cards. No row is the default, so "Fill" and Return do
/// nothing until the user selects one.
pub fn card_script(req: &CardPickerRequest) -> String {
    list_script(&card_labels(req), None, &card_prompt(req))
}

fn list_script(labels: &[String], preselect: Option<usize>, prompt: &str) -> String {
    let list = labels
        .iter()
        .map(|l| quote(l))
        .collect::<Vec<_>>()
        .join(", ");
    let default = match preselect {
        Some(i) if i < labels.len() => format!(" default items {{{}}}", quote(&labels[i])),
        _ => String::new(),
    };
    format!(
        "activate\nset r to choose from list {{{list}}} with title \"wardenfill\" with prompt {}{default} OK button name \"Fill\" cancel button name \"Cancel\"\nif r is false then return \"\"\nreturn item 1 of r",
        quote(prompt)
    )
}

/// Maps the chosen label back to an item index.
pub fn parse_choice(req: &PickerRequest, answer: &str) -> Option<usize> {
    parse_row(req.items.len(), answer)
}

fn parse_row(rows: usize, answer: &str) -> Option<usize> {
    let n: usize = answer.split('.').next()?.trim().parse().ok()?;
    (1..=rows).contains(&n).then(|| n - 1)
}

pub struct OsaPicker;

/// Says why there is nothing to pick.
fn show_empty(message: &str) {
    let _ = osascript::run(&format!(
        "activate\ndisplay dialog {} with title \"wardenfill\" buttons {{\"OK\"}} default button \"OK\"",
        quote(message)
    ));
}

/// Runs a list script. `None` if the user cancelled or it failed.
fn ask(script: &str) -> Option<String> {
    match osascript::run(script) {
        Ok(answer) => Some(answer),
        Err(OsaError::Cancelled) => None,
        Err(e) => {
            log::warn!("picker failed: {e:?}");
            None
        }
    }
}

impl Picker for OsaPicker {
    fn pick(&self, req: &PickerRequest) -> PickerChoice {
        if req.items.is_empty() {
            show_empty(&format!("No logins in the vault to fill on {}.", req.host));
            return PickerChoice::Cancelled;
        }
        match ask(&choose_script(req)).and_then(|a| parse_choice(req, &a)) {
            Some(i) => PickerChoice::Item {
                id: req.items[i].id.clone(),
                action: PickerAction::Fill,
            },
            None => PickerChoice::Cancelled,
        }
    }

    fn pick_card(&self, req: &CardPickerRequest) -> Option<String> {
        if req.cards.is_empty() {
            show_empty(req.empty_text());
            return None;
        }
        let answer = ask(&card_script(req))?;
        parse_row(req.cards.len(), &answer).map(|i| req.cards[i].id.clone())
    }

    fn confirm(&self, message: &str) -> bool {
        let script = format!(
            "activate\ndisplay dialog {} with title \"wardenfill\" buttons {{\"Cancel\", \"Fill\"}} default button \"Cancel\" cancel button \"Cancel\" with icon caution\nreturn button returned of result",
            quote(message)
        );
        matches!(osascript::run(&script).as_deref(), Ok("Fill"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wardenfill_core::card::CardMeta;
    use wardenfill_core::platform::PickerItem;

    fn req() -> PickerRequest {
        PickerRequest {
            host: "shop.example.net".into(),
            items: vec![
                PickerItem {
                    id: "a".into(),
                    name: "Shop".into(),
                    username: Some("me".into()),
                    matched: true,
                    has_totp: false,
                },
                PickerItem {
                    id: "b".into(),
                    name: "Shop".into(),
                    username: Some("me".into()),
                    matched: true,
                    has_totp: false,
                },
            ],
            preselect: Some(1),
            notes: vec!["Not encrypted".into()],
            others: vec![],
        }
    }

    #[test]
    fn duplicate_rows_map_back_by_number() {
        let r = req();
        let labels = row_labels(&r);
        assert_eq!(labels, ["1. Shop (me)", "2. Shop (me)"]);
        assert_eq!(parse_choice(&r, &labels[1]), Some(1));
        assert_eq!(parse_choice(&r, ""), None);
        assert_eq!(parse_choice(&r, "3. x"), None);
    }

    #[test]
    fn script_has_default_and_prompt() {
        let s = choose_script(&req());
        assert!(s.contains("default items {\"2. Shop (me)\"}"));
        assert!(s.contains("Fill a login on shop.example.net · Not encrypted"));
    }

    #[test]
    fn card_040_card_script_has_no_default_row() {
        let r = CardPickerRequest {
            tab_host: "shop.example.com".into(),
            frame_host: Some("pay.example.net".into()),
            cards: vec![
                CardMeta {
                    id: "a".into(),
                    name: "Everyday card".into(),
                    brand: Some("Visa".into()),
                },
                CardMeta {
                    id: "b".into(),
                    name: "Work card".into(),
                    brand: None,
                },
            ],
            ..Default::default()
        };
        let s = card_script(&r);
        assert!(s.contains("{\"1. Everyday card (Visa)\", \"2. Work card\"}"));
        assert!(!s.contains("default items"));
        assert!(s.contains("Fill a card on shop.example.com · Payment field from pay.example.net"));
        assert_eq!(parse_row(r.cards.len(), "2. Work card"), Some(1));
        assert_eq!(parse_row(r.cards.len(), ""), None);
    }
}
