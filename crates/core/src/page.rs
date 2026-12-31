//! Parsed page URLs.
//!
//! Only the parsed host is ever used for host and base-domain decisions, so
//! text in userinfo, path, query or fragment can't influence a match
//! (MATCH-010…012). Hosts are kept in their ASCII (punycode) form after IDNA
//! normalization, so a homograph never equals the real domain (MATCH-013).

use std::net::IpAddr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageUrl {
    url: url::Url,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PageUrlError {
    #[error("the address could not be parsed")]
    Unparseable,
    #[error("the address has no host")]
    NoHost,
}

impl PageUrl {
    /// Parses a URL as reported by a browser. Strings without a scheme are
    /// not accepted here: a browser always reports one.
    pub fn parse(s: &str) -> Result<Self, PageUrlError> {
        let url = url::Url::parse(s.trim()).map_err(|_| PageUrlError::Unparseable)?;
        if url.host_str().is_none_or(str::is_empty) {
            return Err(PageUrlError::NoHost);
        }
        Ok(Self { url })
    }

    /// Parses a URI saved on a vault item. Bitwarden lets people save bare
    /// hosts such as `bank.com`; those are read as `http://bank.com` (the
    /// scheme is irrelevant for host and base-domain matching).
    pub fn parse_saved(s: &str) -> Result<Self, PageUrlError> {
        let s = s.trim();
        if s.contains("://") {
            Self::parse(s)
        } else {
            Self::parse(&format!("http://{s}"))
        }
    }

    pub fn as_str(&self) -> &str {
        self.url.as_str()
    }

    pub fn scheme(&self) -> &str {
        self.url.scheme()
    }

    /// ASCII host, lowercased, punycode for IDNs, without brackets for IPv6.
    pub fn host(&self) -> String {
        match self.url.host() {
            Some(url::Host::Ipv6(a)) => a.to_string(),
            Some(h) => h.to_string(),
            None => String::new(),
        }
    }

    /// Host plus explicit or default port, as Bitwarden's host match compares
    /// them.
    pub fn host_and_port(&self) -> String {
        match self.url.port_or_known_default() {
            Some(p) => format!("{}:{}", self.host(), p),
            None => self.host(),
        }
    }

    /// Scheme, host, and the port if it isn't the usual one: what is saved
    /// as a new login's address. Path, query, fragment and user part are
    /// left out. Only for http and https; other schemes give `null`.
    pub fn origin(&self) -> String {
        self.url.origin().ascii_serialization()
    }

    pub fn is_ip(&self) -> bool {
        self.host().parse::<IpAddr>().is_ok()
    }

    pub fn is_loopback(&self) -> bool {
        let h = self.host();
        if h == "localhost" || h.ends_with(".localhost") {
            return true;
        }
        h.parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
    }

    pub fn is_https(&self) -> bool {
        self.scheme() == "https"
    }

    /// The registrable domain ("base domain") using the bundled Public
    /// Suffix List. IP addresses and hosts without a registrable domain
    /// (such as `localhost`) are their own base domain.
    pub fn base_domain(&self) -> String {
        let host = self.host();
        if self.is_ip() {
            return host;
        }
        match psl::domain_str(&host) {
            Some(d) => d.to_string(),
            None => host,
        }
    }

    /// The host is an IDN (punycode) label somewhere; the picker shows such
    /// hosts in punycode, which `host()` already is.
    pub fn has_punycode(&self) -> bool {
        self.host().split('.').any(|l| l.starts_with("xn--"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn userinfo_is_not_host() {
        let p = PageUrl::parse("https://bank.com@evil.io/").unwrap();
        assert_eq!(p.host(), "evil.io");
    }

    #[test]
    fn idn_is_punycode() {
        let p = PageUrl::parse("https://аpple.com/").unwrap(); // Cyrillic а
        assert!(p.host().starts_with("xn--"));
        assert!(p.has_punycode());
    }

    #[test]
    fn base_domain_psl() {
        assert_eq!(
            PageUrl::parse("https://a.b.example.co.uk")
                .unwrap()
                .base_domain(),
            "example.co.uk"
        );
        assert_eq!(
            PageUrl::parse("https://alice.github.io")
                .unwrap()
                .base_domain(),
            "alice.github.io"
        );
        assert_eq!(
            PageUrl::parse("http://localhost:8080")
                .unwrap()
                .base_domain(),
            "localhost"
        );
        assert_eq!(
            PageUrl::parse("http://192.168.1.2:80")
                .unwrap()
                .base_domain(),
            "192.168.1.2"
        );
    }

    #[test]
    fn save_060_the_saved_address_is_the_origin() {
        for (page, saved) in [
            (
                "https://shop.example.com:8443/join?token=abc#x",
                "https://shop.example.com:8443",
            ),
            ("https://shop.example.com", "https://shop.example.com"),
            ("https://shop.example.com/", "https://shop.example.com"),
            (
                "https://shop.example.com/a/b;c=d",
                "https://shop.example.com",
            ),
            (
                "https://shop.example.com?next=/x",
                "https://shop.example.com",
            ),
            ("https://shop.example.com#top", "https://shop.example.com"),
            // The usual port of the scheme, and the other scheme's.
            ("https://shop.example.com:443/x", "https://shop.example.com"),
            ("http://localhost:80/x", "http://localhost"),
            ("http://localhost:443/x", "http://localhost:443"),
            ("http://localhost:8080/x", "http://localhost:8080"),
            // User part, also one that looks like a host.
            ("https://alice:pw@example.com/x", "https://example.com"),
            ("https://bank.example.com@evil.test/x", "https://evil.test"),
            ("https://192.0.2.7:8443/x", "https://192.0.2.7:8443"),
            ("https://[2001:DB8::1]/x", "https://[2001:db8::1]"),
            ("http://[::1]:8080/x", "http://[::1]:8080"),
            ("https://SHOP.Example.com/x", "https://shop.example.com"),
            ("https://bücher.example/x", "https://xn--bcher-kva.example"),
            // A Cyrillic letter stays visible.
            ("https://аpple.com/x", "https://xn--pple-43d.com"),
        ] {
            let origin = PageUrl::parse(page).unwrap().origin();
            assert_eq!(origin, saved, "{page}");
            // The saved address reads back as the same site.
            let back = PageUrl::parse_saved(&origin).unwrap();
            assert_eq!(
                back.host_and_port(),
                PageUrl::parse(page).unwrap().host_and_port()
            );
        }
    }

    #[test]
    fn saved_bare_host() {
        assert_eq!(PageUrl::parse_saved("bank.com").unwrap().host(), "bank.com");
    }
}
