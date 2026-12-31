//! URL matching acceptance table (spec: url-matching). The table in
//! `data/matching.json` lists (saved URI, match type, page URL, expected),
//! including phishing lookalikes. These rules are what the engine applies
//! before typing, with the item's real match types.

use serde::Deserialize;
use wardenfill_core::matching::{login_matches, LoginMeta, MatchType, SavedUri};
use wardenfill_core::page::PageUrl;

#[derive(Deserialize)]
struct Case {
    id: String,
    uri: String,
    #[serde(rename = "match")]
    match_type: Option<u8>,
    page: String,
    expect: bool,
}

fn cases() -> Vec<Case> {
    serde_json::from_str(include_str!("data/matching.json")).expect("matching.json")
}

fn check(prefix: &str) {
    let mut n = 0;
    for c in cases().into_iter().filter(|c| c.id.starts_with(prefix)) {
        n += 1;
        let login = LoginMeta {
            id: "x".into(),
            name: "x".into(),
            username: None,
            folder: None,
            uris: vec![SavedUri {
                uri: c.uri.clone(),
                match_type: c.match_type.and_then(MatchType::from_api),
            }],
            has_totp: false,
            match_types_known: true,
        };
        let got = PageUrl::parse(&c.page)
            .map(|p| login_matches(&p, &login).is_some())
            .unwrap_or(false);
        assert_eq!(
            got, c.expect,
            "{}: {} ({:?}) on {}",
            c.id, c.uri, c.match_type, c.page
        );
    }
    assert!(n > 0, "no cases for {prefix}");
}

#[test]
fn match_001_base_domain() {
    check("MATCH-001")
}
#[test]
fn match_002_base_domain_does_not_cross_public_suffixes() {
    check("MATCH-002")
}
#[test]
fn match_003_host_with_port() {
    check("MATCH-003")
}
#[test]
fn match_004_exact() {
    check("MATCH-004")
}
#[test]
fn match_005_regex_case_insensitive() {
    check("MATCH-005")
}
#[test]
fn match_006_never() {
    check("MATCH-006")
}
#[test]
fn match_010_lookalike_subdomain() {
    check("MATCH-010")
}
#[test]
fn match_011_host_in_query_string() {
    check("MATCH-011")
}
#[test]
fn match_012_userinfo_trick() {
    check("MATCH-012")
}
#[test]
fn match_013_homograph() {
    check("MATCH-013")
}
#[test]
fn phishing_corpus() {
    check("phishing")
}
#[test]
fn starts_with_rules() {
    check("starts-with")
}

#[test]
fn match_013_homograph_shown_in_punycode() {
    let p = PageUrl::parse("https://\u{0430}pple.com/").unwrap();
    assert!(p.host().starts_with("xn--"), "{}", p.host());
}

#[test]
fn match_040_app_uri_matches_bundle_id() {
    check("MATCH-040")
}
#[test]
fn match_041_app_uri_rules_and_lookalikes() {
    check("MATCH-041")
}
