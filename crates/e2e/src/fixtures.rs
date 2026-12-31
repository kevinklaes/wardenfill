//! The standard fixture vault. Every secret carries a recognizable marker
//! (`wfsecret-`, `wfnote-`, `wfcard-`) so tests can search memory and logs for leaks.

use std::collections::BTreeMap;

use crate::seed::{Account, NewCard, NewField, NewLogin};

pub const PASSWORD: &str = "correct horse battery staple wf";

/// TOTP secret of the "bank" item (RFC 6238 test style, base32).
pub const BANK_TOTP_SECRET: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

pub struct LoginFixture {
    pub key: &'static str,
    pub name: &'static str,
    pub username: Option<&'static str>,
    pub password: Option<&'static str>,
    pub totp: Option<&'static str>,
    pub notes: Option<&'static str>,
    pub uris: &'static [(&'static str, Option<u8>)],
}

/// Match type values as the Bitwarden API uses them.
pub mod mt {
    pub const DOMAIN: Option<u8> = Some(0);
    pub const HOST: Option<u8> = Some(1);
    pub const STARTS_WITH: Option<u8> = Some(2);
    pub const EXACT: Option<u8> = Some(3);
    pub const REGEX: Option<u8> = Some(4);
    pub const NEVER: Option<u8> = Some(5);
    pub const DEFAULT: Option<u8> = None;
}

pub const LOGINS: &[LoginFixture] = &[
    LoginFixture {
        key: "google",
        name: "Google",
        username: Some("alice@example.test"),
        password: Some("wfsecret-google-yz@ü"),
        totp: None,
        notes: Some("wfnote-google"),
        uris: &[("https://google.com", mt::DEFAULT)],
    },
    LoginFixture {
        key: "ghpages",
        name: "Alice's pages",
        username: Some("alice"),
        password: Some("wfsecret-ghpages"),
        totp: None,
        notes: None,
        uris: &[("https://alice.github.io", mt::DOMAIN)],
    },
    LoginFixture {
        key: "nas",
        name: "NAS",
        username: Some("admin"),
        password: Some("wfsecret-nas"),
        totp: None,
        notes: None,
        uris: &[("https://nas.local:5001", mt::HOST)],
    },
    LoginFixture {
        key: "exact",
        name: "Example exact",
        username: Some("exact-user"),
        password: Some("wfsecret-exact"),
        totp: None,
        notes: None,
        uris: &[("https://example.com/login", mt::EXACT)],
    },
    LoginFixture {
        key: "regex",
        name: "Example SSO",
        username: Some("sso-user"),
        password: Some("wfsecret-regex"),
        totp: None,
        notes: None,
        uris: &[(r"^https://.*\.example\.com/", mt::REGEX)],
    },
    LoginFixture {
        key: "starts",
        name: "Docs portal",
        username: Some("docs-user"),
        password: Some("wfsecret-starts"),
        totp: None,
        notes: None,
        uris: &[("https://portal.example.org/docs", mt::STARTS_WITH)],
    },
    LoginFixture {
        key: "never",
        name: "Never here",
        username: Some("never-user"),
        password: Some("wfsecret-never"),
        totp: None,
        notes: None,
        uris: &[("https://never.example.org", mt::NEVER)],
    },
    LoginFixture {
        key: "bank",
        name: "Bank",
        username: Some("alice-bank"),
        password: Some("wfsecret-bank"),
        totp: Some("otpauth://totp/Bank:alice?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=Bank"),
        notes: Some("wfnote-bank"),
        uris: &[("https://bank.com", mt::DEFAULT)],
    },
    LoginFixture {
        key: "apple",
        name: "Apple",
        username: Some("alice@apple.test"),
        password: Some("wfsecret-apple"),
        totp: None,
        notes: None,
        uris: &[("https://apple.com", mt::DEFAULT)],
    },
    LoginFixture {
        key: "shop_a",
        name: "Shop (personal)",
        username: Some("alice-personal"),
        password: Some("wfsecret-shop-a"),
        totp: None,
        notes: None,
        uris: &[("https://shop.example.net", mt::DEFAULT)],
    },
    LoginFixture {
        key: "shop_b",
        name: "Shop (work)",
        username: Some("alice-work"),
        password: Some("wfsecret-shop-b"),
        totp: None,
        notes: None,
        uris: &[("https://shop.example.net", mt::DEFAULT)],
    },
    LoginFixture {
        key: "twostep",
        name: "Two step",
        username: Some("twostep-user"),
        password: Some("wfsecret-twostep"),
        totp: None,
        notes: None,
        uris: &[("https://twostep.example", mt::DEFAULT)],
    },
    LoginFixture {
        key: "router",
        name: "Router",
        username: Some("router-admin"),
        password: Some("wfsecret-router"),
        totp: None,
        notes: None,
        uris: &[("http://router.lan", mt::DEFAULT)],
    },
    LoginFixture {
        key: "local",
        name: "Local fixture site",
        username: Some("local-user"),
        password: Some("wfsecret-local"),
        totp: None,
        notes: None,
        uris: &[("http://localhost:8765", mt::HOST)],
    },
    LoginFixture {
        key: "local_totp",
        name: "Local fixture with code",
        username: Some("local-otp-user"),
        password: Some("wfsecret-local-otp"),
        totp: Some("otpauth://totp/Local:otp?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=Local"),
        notes: None,
        uris: &[("http://localhost:8765", mt::HOST)],
    },
    LoginFixture {
        // FILL-030/031: characters that move between keyboard layouts.
        key: "local_keyboards",
        name: "Local fixture, other keyboards",
        username: Some("local-kbd-user"),
        password: Some("yz@ü-wfsecret"),
        totp: None,
        notes: None,
        uris: &[("http://localhost:8765", mt::HOST)],
    },
    // The HTTPS test site (e2e/fixture-site/site.json, "login"). Its picker
    // names don't contain "fixture": the Mac suite searches for that word.
    LoginFixture {
        key: "https",
        name: "HTTPS test site",
        username: Some("https-user"),
        password: Some("wfsecret-https"),
        totp: None,
        notes: None,
        uris: &[("https://login.wardenfill.test", mt::DEFAULT)],
    },
    LoginFixture {
        key: "https_totp",
        name: "HTTPS test with code",
        username: Some("https-otp-user"),
        password: Some("wfsecret-https-otp"),
        totp: Some("otpauth://totp/HTTPS:otp?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=HTTPS"),
        notes: None,
        uris: &[("https://login.wardenfill.test", mt::DEFAULT)],
    },
    LoginFixture {
        key: "https_keyboards",
        name: "HTTPS test, other keyboards",
        username: Some("https-kbd-user"),
        password: Some("yz@ü-wfsecret-https"),
        totp: None,
        notes: None,
        uris: &[("https://login.wardenfill.test", mt::DEFAULT)],
    },
    LoginFixture {
        key: "slack_app",
        name: "Slack (app)",
        username: Some("alice@slack.test"),
        password: Some("wfsecret-slack-app"),
        totp: None,
        notes: None,
        uris: &[("macapp://com.tinyspeck.slackmacgap", mt::DEFAULT)],
    },
    LoginFixture {
        key: "discord_web",
        name: "Discord",
        username: Some("alice#discord"),
        password: Some("wfsecret-discord"),
        totp: None,
        notes: None,
        uris: &[("https://discord.com", mt::DEFAULT)],
    },
    LoginFixture {
        key: "zoom_ios",
        name: "Zoom",
        username: Some("alice@zoom.test"),
        password: Some("wfsecret-zoom"),
        totp: None,
        notes: None,
        uris: &[("iosapp://us.zoom.xos", mt::DEFAULT)],
    },
    LoginFixture {
        key: "never_app",
        name: "Dropbox (never)",
        username: Some("never-app"),
        password: Some("wfsecret-never-app"),
        totp: None,
        notes: None,
        uris: &[("macapp://com.getdropbox.dropbox", mt::NEVER)],
    },
];

pub struct CardFixture {
    pub key: &'static str,
    pub name: &'static str,
    pub cardholder: Option<&'static str>,
    pub brand: Option<&'static str>,
    /// Invented: no card company uses numbers that start with 9999.
    pub number: &'static str,
    /// The number as it is typed.
    pub digits: &'static str,
    pub exp_month: Option<&'static str>,
    pub exp_year: Option<&'static str>,
    pub code: Option<&'static str>,
    /// Custom fields: name, value and type as the Bitwarden API numbers it.
    pub fields: &'static [(&'static str, &'static str, u8)],
    /// The value of the custom field that holds the billing ZIP.
    pub zip: Option<&'static str>,
}

/// Custom field types as the Bitwarden API uses them.
pub mod field_type {
    pub const TEXT: u8 = 0;
    pub const HIDDEN: u8 = 1;
    pub const BOOLEAN: u8 = 2;
    pub const LINKED: u8 = 3;
}

/// A login with something in every part, for the tests of saving. It isn't on
/// the standard server (`seed_standard`). Its notes come back unchanged from
/// the clients' `edit`.
pub const FULL_LOGIN: NewLogin<'static> = NewLogin {
    name: "Full entry",
    username: Some("full-user@example.test"),
    password: Some("wfsecret-full-old"),
    totp: Some("otpauth://totp/Full:user?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=Full"),
    notes: Some("wfnote-full, first line\n\n  indented, with ü and a # inside\nlast line"),
    uris: &[
        ("https://full.example.com", mt::HOST),
        (r"^https://full\.example\.(net|org)/", mt::REGEX),
    ],
};

/// One custom field of every type, for `FULL_LOGIN`.
pub const FULL_FIELDS: &[NewField<'static>] = &[
    NewField {
        name: "Customer number",
        value: Some("wfnote-field-text"),
        ty: field_type::TEXT,
        linked_id: None,
    },
    NewField {
        name: "PIN",
        value: Some("wfsecret-field-hidden"),
        ty: field_type::HIDDEN,
        linked_id: None,
    },
    NewField {
        name: "Newsletter",
        value: Some("true"),
        ty: field_type::BOOLEAN,
        linked_id: None,
    },
    NewField {
        name: "Shows the username",
        value: None,
        ty: field_type::LINKED,
        linked_id: Some(100),
    },
];

/// The password before the one in `FULL_LOGIN`.
pub const FULL_HISTORY: &[(&str, &str)] = &[("2026-01-02T03:04:05.000000Z", "wfsecret-full-older")];

/// The cards on the seeded server and in `MemVault`.
pub const CARDS: &[CardFixture] = &[
    CardFixture {
        key: "card_everyday",
        name: "Everyday card",
        cardholder: Some("wfcard-Alice Everyday"),
        brand: Some("Other"),
        number: "9999 1234 5678 9012",
        digits: "9999123456789012",
        exp_month: Some("3"),
        exp_year: Some("2029"),
        code: Some("917"),
        fields: &[
            ("Card PIN", "wfsecret-card-pin", field_type::HIDDEN),
            ("postal CODE", "00501", field_type::TEXT),
        ],
        zip: Some("00501"),
    },
    CardFixture {
        key: "card_work",
        name: "Work card",
        cardholder: Some("wfcard-Alice Work"),
        brand: None,
        number: "9999888877776666",
        digits: "9999888877776666",
        exp_month: Some("12"),
        exp_year: Some("31"),
        code: None,
        fields: &[],
        zip: None,
    },
];

/// Only in `MemVault`. Its code has letters, so a search for leaks can't hit
/// a random number.
pub const LETTER_CODE_CARD: CardFixture = CardFixture {
    key: "card_letters",
    name: "Letters card",
    cardholder: Some("wfcard-Alice Letters"),
    brand: None,
    number: "9999 4444 3333 2222",
    digits: "9999444433332222",
    exp_month: Some("07"),
    exp_year: Some("2030"),
    code: Some("wfcvc"),
    fields: &[("ZIP", "99950", field_type::TEXT)],
    zip: Some("99950"),
};

/// Every invented card, the one that is only in `MemVault` included.
pub fn all_cards() -> impl Iterator<Item = &'static CardFixture> {
    CARDS.iter().chain([&LETTER_CODE_CARD])
}

pub fn card_fixture(key: &str) -> &'static CardFixture {
    all_cards()
        .find(|c| c.key == key)
        .unwrap_or_else(|| panic!("no card fixture {key}"))
}

pub const NOTE_TEXT: &str = "wfnote-secure-note-body";

pub struct Seeded {
    pub account: Account,
    /// Fixture key → item id.
    pub ids: BTreeMap<String, String>,
}

impl Seeded {
    pub fn id(&self, key: &str) -> &str {
        self.ids
            .get(key)
            .map(String::as_str)
            .unwrap_or_else(|| panic!("no fixture {key}"))
    }
}

pub fn fixture(key: &str) -> &'static LoginFixture {
    LOGINS
        .iter()
        .find(|l| l.key == key)
        .unwrap_or_else(|| panic!("no fixture {key}"))
}

/// Every secret string in the fixture vault (passwords, notes, TOTP secret,
/// card data). Card numbers are in it as saved and as typed. The
/// three-digit code and the ZIPs aren't: they would turn up by chance.
pub fn all_secrets() -> Vec<&'static str> {
    let mut v: Vec<&str> = LOGINS.iter().filter_map(|l| l.password).collect();
    v.extend(LOGINS.iter().filter_map(|l| l.notes));
    v.push(BANK_TOTP_SECRET);
    v.push(NOTE_TEXT);
    for c in all_cards() {
        v.extend([c.number, c.digits]);
        v.extend(c.cardholder);
    }
    v.extend(LETTER_CODE_CARD.code);
    v.push("wfsecret-card-pin");
    v
}

pub fn unique_email() -> String {
    format!("wf-{:016x}@example.test", rand::random::<u64>())
}

pub fn seed_standard(server: &str, email: &str, password: &str) -> Result<Seeded, String> {
    let account = Account::register(server, email, password)?;
    let mut ids = BTreeMap::new();
    for l in LOGINS {
        let id = account.add_login(&NewLogin {
            name: l.name,
            username: l.username,
            password: l.password,
            totp: l.totp,
            notes: l.notes,
            uris: l.uris,
        })?;
        ids.insert(l.key.to_string(), id);
    }
    for c in CARDS {
        let id = account.add_card(&NewCard {
            name: c.name,
            cardholder: c.cardholder,
            brand: c.brand,
            number: Some(c.number),
            exp_month: c.exp_month,
            exp_year: c.exp_year,
            code: c.code,
            fields: c.fields,
        })?;
        ids.insert(c.key.to_string(), id);
    }
    ids.insert("note".into(), account.add_note("Secure note", NOTE_TEXT)?);
    Ok(Seeded { account, ids })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_of_the_full_login_survive_an_edit() {
        assert!(wardenfill_core::save::notes_survive_edit(FULL_LOGIN.notes));
    }
}
