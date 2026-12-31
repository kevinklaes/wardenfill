//! The parts that "Fill a card field" offers, in the menu and as
//! `wardenfill fill --card PART`.

use wardenfill_core::card::CardPart;

/// Name on the command line, text in the menu, part. The ZIP isn't here: it
/// is only filled as part of a card.
pub const PARTS: [(&str, &str, CardPart); 6] = [
    ("number", "Card number", CardPart::Number),
    ("name", "Name on card", CardPart::Name),
    ("expiry", "Expiry date", CardPart::Expiry),
    ("expiry-month", "Expiry month", CardPart::ExpiryMonth),
    ("expiry-year", "Expiry year", CardPart::ExpiryYear),
    ("security-code", "Security code", CardPart::SecurityCode),
];

const MENU_PREFIX: &str = "card:";

pub fn menu_id(name: &str) -> String {
    format!("{MENU_PREFIX}{name}")
}

pub fn from_menu_id(id: &str) -> Option<CardPart> {
    by_name(id.strip_prefix(MENU_PREFIX)?)
}

fn by_name(name: &str) -> Option<CardPart> {
    PARTS.iter().find(|p| p.0 == name).map(|p| p.2)
}

/// The part after `--card`, or `None` without that option. A part that is
/// missing or unknown is an error, so that it never becomes a login fill.
pub fn card_arg(args: &[String]) -> Result<Option<CardPart>, String> {
    let Some(i) = args.iter().position(|a| a == "--card") else {
        return Ok(None);
    };
    let name = args.get(i + 1).map(String::as_str).unwrap_or_default();
    by_name(name).map(Some).ok_or_else(|| {
        let names: Vec<&str> = PARTS.iter().map(|p| p.0).collect();
        format!(
            "usage: wardenfill fill --card PART, with one of: {}",
            names.join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn the_menu_and_the_command_line_offer_the_same_parts_without_the_zip() {
        for (name, _, part) in PARTS {
            assert_eq!(from_menu_id(&menu_id(name)), Some(part));
            assert_eq!(
                card_arg(&args(&format!("fill --card {name} --delay 2"))),
                Ok(Some(part))
            );
        }
        assert!(PARTS.iter().all(|p| p.2 != CardPart::Zip));
        assert_eq!(from_menu_id("lock"), None);
        assert_eq!(from_menu_id("number"), None);
    }

    #[test]
    fn a_wrong_card_part_is_an_error_and_not_a_login_fill() {
        assert_eq!(card_arg(&args("fill --delay 2")), Ok(None));
        for line in ["fill --card", "fill --card zip", "fill --card --delay 2"] {
            let e = card_arg(&args(line)).unwrap_err();
            assert!(e.contains("security-code"), "{e}");
        }
    }
}
