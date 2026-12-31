//! Bitwarden URI match rules (spec: url-matching).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::page::PageUrl;

/// Bitwarden's URI match types, with the numeric values the API uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MatchType {
    Domain = 0,
    Host = 1,
    StartsWith = 2,
    Exact = 3,
    RegularExpression = 4,
    Never = 5,
}

impl MatchType {
    pub fn from_api(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::Domain,
            1 => Self::Host,
            2 => Self::StartsWith,
            3 => Self::Exact,
            4 => Self::RegularExpression,
            5 => Self::Never,
            _ => return None,
        })
    }

    /// Higher is stronger (MATCH-020 ordering: exact, host, base domain,
    /// starts with, regex).
    fn strength(self) -> u8 {
        match self {
            Self::Exact => 5,
            Self::Host => 4,
            Self::Domain => 3,
            Self::StartsWith => 2,
            Self::RegularExpression => 1,
            Self::Never => 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedUri {
    pub uri: String,
    /// `None` means the account default, which is base domain.
    pub match_type: Option<MatchType>,
}

/// Non-secret metadata about one login, as held in the helper's index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginMeta {
    pub id: String,
    pub name: String,
    pub username: Option<String>,
    pub folder: Option<String>,
    pub uris: Vec<SavedUri>,
    pub has_totp: bool,
    /// `false` when the vault client's metadata listing doesn't include URI
    /// match types. Every URI is then treated as base domain for the picker
    /// list, and the real match types are checked when the picked item's
    /// secret is fetched, before anything is typed.
    #[serde(default = "yes")]
    pub match_types_known: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub id: String,
    pub match_type: MatchType,
}

/// The bundle id in a saved app URI (`macapp://<id>`, or `iosapp://<id>`,
/// which Bitwarden uses for the same app on iOS), lowercased.
pub fn saved_app_id(uri: &str) -> Option<String> {
    let u = uri.trim();
    let lower = u.to_ascii_lowercase();
    for prefix in ["macapp://", "iosapp://"] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let id = rest.trim_end_matches('/');
            return (!id.is_empty()).then(|| id.to_string());
        }
    }
    None
}

/// Does one saved URI match the page? Returns the effective match type when
/// it does.
pub fn uri_matches(page: &PageUrl, saved: &SavedUri) -> Option<MatchType> {
    let mt = saved.match_type.unwrap_or(MatchType::Domain);
    // Native apps (spec: native-apps) only match app URIs, and web pages
    // never match app URIs.
    let page_app = page.scheme() == crate::context::APP_SCHEME;
    let saved_app = saved_app_id(&saved.uri);
    if page_app {
        let ok = match mt {
            MatchType::Never => false,
            MatchType::RegularExpression => regex::RegexBuilder::new(&saved.uri)
                .case_insensitive(true)
                .size_limit(1 << 20)
                .build()
                .is_ok_and(|re| re.is_match(page.as_str())),
            // A prefix of the bundle id stops at a dot: com.microsoft covers
            // com.microsoft.teams2 but not com.microsoftevil.
            MatchType::StartsWith => saved_app.is_some_and(|id| {
                let host = page.host();
                host == id || host.starts_with(&format!("{id}."))
            }),
            _ => saved_app.is_some_and(|id| page.host() == id),
        };
        return ok.then_some(mt);
    }
    if saved_app.is_some() {
        return None;
    }
    let ok = match mt {
        MatchType::Never => false,
        MatchType::Domain => match PageUrl::parse_saved(&saved.uri) {
            Ok(s) => s.base_domain() == page.base_domain(),
            Err(_) => false,
        },
        MatchType::Host => match PageUrl::parse_saved(&saved.uri) {
            Ok(s) => s.host_and_port() == page.host_and_port(),
            Err(_) => false,
        },
        MatchType::StartsWith => {
            let s = normalize_saved(&saved.uri);
            page.as_str().starts_with(&s)
        }
        MatchType::Exact => normalize_saved(&saved.uri) == page.as_str(),
        MatchType::RegularExpression => match regex::RegexBuilder::new(&saved.uri)
            .case_insensitive(true)
            .size_limit(1 << 20)
            .build()
        {
            Ok(re) => re.is_match(page.as_str()),
            Err(_) => false,
        },
    };
    ok.then_some(mt)
}

/// For starts-with and exact matching, compare against the URL in the same
/// normalized form the page URL is in (lowercased scheme and host, trailing
/// slash on a bare origin). Saved strings that don't parse are compared as
/// written.
fn normalize_saved(s: &str) -> String {
    match url::Url::parse(s.trim()) {
        Ok(u) => u.to_string(),
        Err(_) => s.trim().to_string(),
    }
}

/// The strongest matching URI of a login, if any.
pub fn login_matches(page: &PageUrl, login: &LoginMeta) -> Option<MatchType> {
    login
        .uris
        .iter()
        .filter_map(|u| uri_matches(page, u))
        .max_by_key(|m| m.strength())
}

/// Matching logins, strongest first, then most recently used (MATCH-020).
pub fn rank(page: &PageUrl, logins: &[LoginMeta], recent: &RecentUse) -> Vec<Match> {
    let mut out: Vec<(Match, u8, u64)> = logins
        .iter()
        .filter_map(|l| {
            login_matches(page, l).map(|mt| {
                (
                    Match {
                        id: l.id.clone(),
                        match_type: mt,
                    },
                    mt.strength(),
                    recent.last_used(&l.id),
                )
            })
        })
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then(a.0.id.cmp(&b.0.id)));
    out.into_iter().map(|(m, _, _)| m).collect()
}

/// Last use of each item on this Mac. Holds item ids and a logical clock
/// only; no hosts, usernames or secrets.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct RecentUse {
    clock: u64,
    last: HashMap<String, u64>,
}

impl RecentUse {
    pub fn touch(&mut self, id: &str) {
        self.clock += 1;
        self.last.insert(id.to_string(), self.clock);
    }

    pub fn last_used(&self, id: &str) -> u64 {
        self.last.get(id).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(id: &str, uri: &str, mt: Option<MatchType>) -> LoginMeta {
        LoginMeta {
            id: id.into(),
            name: id.into(),
            username: None,
            folder: None,
            uris: vec![SavedUri {
                uri: uri.into(),
                match_type: mt,
            }],
            has_totp: false,
            match_types_known: true,
        }
    }

    #[test]
    fn invalid_regex_never_matches() {
        let p = PageUrl::parse("https://example.com/").unwrap();
        assert!(login_matches(&p, &login("a", "(", Some(MatchType::RegularExpression))).is_none());
    }

    #[test]
    fn exact_matches_after_normalization() {
        let p = PageUrl::parse("https://Example.com").unwrap();
        assert!(login_matches(
            &p,
            &login("a", "https://example.com", Some(MatchType::Exact))
        )
        .is_some());
    }
}
