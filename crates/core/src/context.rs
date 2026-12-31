//! Working out which page the focused field belongs to (spec: browser-context).
//! Cards have stricter rules of their own: `card_place` and `resolve_card`.

use crate::page::PageUrl;
use crate::platform::{AppId, FieldKind, FocusedElement, ScriptUrl};
use crate::settings::Settings;

pub use crate::apps::{target_for, Browser, KnownApp, Target, BROWSERS};

/// Scheme of the pseudo-URL that stands for a native app's own login
/// fields: `macapp://<bundle-id>` (spec: native-apps).
pub const APP_SCHEME: &str = "macapp";

/// The page (or app) a fill is for, once all checks passed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageContext {
    pub app: AppId,
    pub target: Target,
    pub focus: FocusedElement,
    /// URL of the document holding the field, or `macapp://<bundle-id>`
    /// for a native app's own field.
    pub url: PageUrl,
    /// Only one source could read the URL (CTX-013, NATIVE-030); fill needs
    /// a confirm.
    pub single_source: bool,
    /// Plain http on loopback or an allowlisted host (CTX-030).
    pub not_encrypted: bool,
    /// AppleScript was refused: Automation for this browser is off (APP-011).
    pub automation_denied: bool,
}

impl PageContext {
    pub fn is_app(&self) -> bool {
        self.url.scheme() == APP_SCHEME
    }

    /// How the page is named to the user: the host, or "the Slack app".
    pub fn display_name(&self) -> String {
        if self.is_app() {
            format!("the {} app", self.target.name())
        } else {
            self.url.host()
        }
    }

    /// Web domains whose logins are offered (with a confirm) in a native app.
    pub fn app_domains(&self) -> &[String] {
        match &self.target {
            Target::App(a) if self.is_app() => &a.domains,
            _ => &[],
        }
    }
}

/// Why nothing will be filled. Every variant has a message for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    NoFrontmostApp,
    UnsupportedApp {
        name: String,
    },
    NotInWebContent,
    /// macOS keeps us from reading the app's focused field.
    ReadRefused {
        name: String,
        setting: &'static str,
    },
    NotATextField,
    NoUrl {
        automation_denied: bool,
        browser: String,
    },
    SourcesDisagree {
        ax_host: String,
        script_host: String,
    },
    CrossOrigin {
        frame_host: String,
        top_host: String,
    },
    Insecure {
        host: String,
    },
    BadUrl,
    /// Cards are for web pages in a browser only.
    CardNotInBrowser,
    /// The site of the page or of the card field's frame can't be told.
    CardHostUnknown,
    /// Between the page and the card field's frame is a frame of a third site.
    CardFrameBetween {
        host: String,
    },
    /// Logins are saved from web pages in a browser only.
    SaveNotInBrowser,
}

impl Refusal {
    pub fn message(&self) -> String {
        match self {
            Self::NoFrontmostApp => "No app is in front.".into(),
            Self::UnsupportedApp { name } => format!("{name} isn't supported yet. Nothing was filled."),
            Self::NotInWebContent => "Click into the login field on the page, then try again.".into(),
            Self::ReadRefused { name, setting } => format!(
                "macOS doesn't let wardenfill read the login field in {name}. Give wardenfill full access in {setting}, then reopen wardenfill and {name}."
            ),
            Self::NotATextField => "The focused element isn't a text or password field. Nothing was filled.".into(),
            Self::NoUrl { automation_denied: true, browser } => format!(
                "Couldn't read the page address: Automation for {browser} is off. Turn it on in System Settings > Privacy & Security > Automation."
            ),
            Self::NoUrl { automation_denied: false, browser } => format!(
                "Couldn't read the page address from {browser}, so nothing was filled."
            ),
            Self::SourcesDisagree { .. } => "The page couldn't be confirmed (the browser reported two different sites). Nothing was filled.".into(),
            Self::CrossOrigin { frame_host, top_host } => format!(
                "The login field belongs to {frame_host}, embedded in {top_host}. Filling into another site's frame is off, so nothing was filled."
            ),
            Self::Insecure { host } => format!("{host} isn't a secure (https) page, so nothing was filled."),
            Self::BadUrl => "The page address couldn't be read. Nothing was filled.".into(),
            Self::CardNotInBrowser => "Cards are filled in browsers only. Nothing was filled.".into(),
            Self::CardHostUnknown => "Couldn't tell which site this card field is from, so nothing was filled.".into(),
            Self::CardFrameBetween { host } => format!(
                "The card field is inside a frame from {host}, which is neither the page's site nor the field's. Nothing was filled."
            ),
            Self::SaveNotInBrowser => self.save_message(),
        }
    }

    /// The same reasons when a login was to be saved. `message` speaks of
    /// filling.
    pub fn save_message(&self) -> String {
        match self {
            Self::NoFrontmostApp => "No app is in front, so nothing was saved.".into(),
            Self::UnsupportedApp { name } => {
                format!("{name} isn't a supported browser. Nothing was saved.")
            }
            Self::NotInWebContent | Self::NotATextField => {
                "Nothing was saved. Click into the page first, then try again.".into()
            }
            Self::ReadRefused { name, setting } => format!(
                "macOS doesn't let wardenfill read the page in {name}, so nothing was saved. Give wardenfill full access in {setting}, then reopen wardenfill and {name}."
            ),
            Self::NoUrl { automation_denied: true, browser } => format!(
                "Couldn't read the page address, so nothing was saved: Automation for {browser} is off. Turn it on in System Settings > Privacy & Security > Automation."
            ),
            Self::NoUrl { automation_denied: false, browser } => format!(
                "Couldn't read the page address from {browser}, so nothing was saved."
            ),
            Self::SourcesDisagree { .. } => "The page couldn't be confirmed (the browser reported two different sites). Nothing was saved.".into(),
            Self::CrossOrigin { frame_host, top_host } => format!(
                "This part of the page belongs to {frame_host}, embedded in {top_host}. Saving from another site's frame is off, so nothing was saved."
            ),
            Self::Insecure { host } => format!("{host} isn't a secure (https) page, so nothing was saved."),
            Self::BadUrl | Self::CardHostUnknown => {
                "The page address couldn't be read. Nothing was saved.".into()
            }
            Self::CardFrameBetween { host } => format!(
                "This part of the page is inside a frame from {host}. Nothing was saved."
            ),
            Self::SaveNotInBrowser | Self::CardNotInBrowser => {
                "Logins are saved from pages in a browser only. Nothing was saved.".into()
            }
        }
    }
}

fn parse_opt(s: &Option<String>) -> Result<Option<PageUrl>, Refusal> {
    match s {
        None => Ok(None),
        Some(s) if s.trim().is_empty() => Ok(None),
        Some(s) => PageUrl::parse(s).map(Some).map_err(|_| Refusal::BadUrl),
    }
}

/// Applies the browser-context and native-app rules. `script` is only
/// called for a browser that has an AppleScript URL source, once the focus
/// is in page content.
pub fn resolve(
    app: Option<AppId>,
    focus: Option<FocusedElement>,
    script: impl FnOnce(&Browser) -> ScriptUrl,
    settings: &Settings,
) -> Result<PageContext, Refusal> {
    let app = app.ok_or(Refusal::NoFrontmostApp)?;
    let target = target_for(&app.bundle_id, settings).ok_or_else(|| Refusal::UnsupportedApp {
        name: app.name.clone(),
    })?;
    match target {
        Target::Browser(b) => resolve_browser(app, b, focus, script, settings, true),
        Target::App(a) => resolve_app(app, a, focus, settings),
    }
}

/// The page a login is saved for: the same rules as `resolve`, in browsers
/// only. The focus has to be in the page, but not in a text field: after a
/// sign-in there may be none.
pub fn resolve_save(
    app: Option<AppId>,
    focus: Option<FocusedElement>,
    script: impl FnOnce(&Browser) -> ScriptUrl,
    settings: &Settings,
) -> Result<PageContext, Refusal> {
    let app = app.ok_or(Refusal::NoFrontmostApp)?;
    match target_for(&app.bundle_id, settings) {
        Some(Target::Browser(b)) => resolve_browser(app, b, focus, script, settings, false),
        Some(Target::App(_)) => Err(Refusal::SaveNotInBrowser),
        None => Err(Refusal::UnsupportedApp { name: app.name }),
    }
}

fn check_frames(doc: &Option<PageUrl>, top: &Option<PageUrl>) -> Result<(), Refusal> {
    // CTX-020/021: the field's document against the top-level document.
    if let (Some(d), Some(t)) = (doc, top) {
        if d.host() != t.host() {
            return Err(Refusal::CrossOrigin {
                frame_host: d.host(),
                top_host: t.host(),
            });
        }
    }
    Ok(())
}

fn check_scheme(url: &PageUrl, settings: &Settings) -> Result<bool, Refusal> {
    // CTX-030 / MATCH-014: https only, with exceptions.
    match url.scheme() {
        "https" => Ok(false),
        "http" if url.is_loopback() || settings.http_allowed(url) => Ok(true),
        _ => Err(Refusal::Insecure { host: url.host() }),
    }
}

/// `needs_field`: the focus has to be in a text or password field.
fn resolve_browser(
    app: AppId,
    browser: &'static Browser,
    focus: Option<FocusedElement>,
    script: impl FnOnce(&Browser) -> ScriptUrl,
    settings: &Settings,
    needs_field: bool,
) -> Result<PageContext, Refusal> {
    let focus = focus.ok_or(Refusal::NotInWebContent)?;
    if !focus.in_web_content {
        return Err(Refusal::NotInWebContent);
    }
    if needs_field && focus.kind == FieldKind::Other {
        return Err(Refusal::NotATextField);
    }

    let doc = parse_opt(&focus.document_url)?;
    let top = parse_opt(&focus.top_document_url)?;
    check_frames(&doc, &top)?;

    let (url, single_source, automation_denied) = if browser.url_script.is_none() {
        // CTX-040: no AppleScript source (Firefox family). The URL of the
        // document that holds the field is the only and sufficient source.
        match &doc {
            Some(d) => (d.clone(), false, false),
            None => {
                return Err(Refusal::NoUrl {
                    automation_denied: false,
                    browser: browser.name.to_string(),
                })
            }
        }
    } else {
        let script_result = script(browser);
        let (script_url, automation_denied) = match &script_result {
            ScriptUrl::Url(s) => (PageUrl::parse(s).ok(), false),
            ScriptUrl::PermissionDenied => (None, true),
            ScriptUrl::Unavailable(_) => (None, false),
        };
        // The top-level host from Accessibility, falling back to the document.
        let ax_top = top.clone().or_else(|| doc.clone());
        match (&doc, &ax_top, &script_url) {
            (Some(d), Some(t), Some(s)) => {
                if t.host() != s.host() {
                    return Err(Refusal::SourcesDisagree {
                        ax_host: t.host(),
                        script_host: s.host(),
                    });
                }
                (d.clone(), false, automation_denied)
            }
            (Some(d), _, None) => (d.clone(), true, automation_denied),
            (None, _, Some(s)) => (s.clone(), true, automation_denied),
            (None, _, None) | (Some(_), None, Some(_)) => {
                return Err(Refusal::NoUrl {
                    automation_denied,
                    browser: browser.name.to_string(),
                })
            }
        }
    };

    let not_encrypted = check_scheme(&url, settings)?;
    Ok(PageContext {
        app,
        target: Target::Browser(browser),
        focus,
        url,
        single_source,
        not_encrypted,
        automation_denied,
    })
}

fn resolve_app(
    app: AppId,
    known: KnownApp,
    focus: Option<FocusedElement>,
    settings: &Settings,
) -> Result<PageContext, Refusal> {
    let focus = focus.ok_or(Refusal::NotATextField)?;
    if focus.kind == FieldKind::Other {
        return Err(Refusal::NotATextField);
    }
    let doc = parse_opt(&focus.document_url)?;
    let top = parse_opt(&focus.top_document_url)?;

    // NATIVE-030: a login page shown inside the app (an embedded web view)
    // is matched by its own URL, with the frame and https rules. Only
    // Accessibility reports it, so the fill needs a confirm.
    if focus.in_web_content {
        if let Some(d) = &doc {
            check_frames(&doc, &top)?;
            let not_encrypted = check_scheme(d, settings)?;
            return Ok(PageContext {
                app,
                target: Target::App(known),
                url: d.clone(),
                focus,
                single_source: true,
                not_encrypted,
                automation_denied: false,
            });
        }
    }

    let url = PageUrl::parse(&format!(
        "{APP_SCHEME}://{}",
        app.bundle_id.to_ascii_lowercase()
    ))
    .map_err(|_| Refusal::BadUrl)?;
    Ok(PageContext {
        app,
        target: Target::App(known),
        url,
        focus,
        single_source: false,
        not_encrypted: false,
        automation_denied: false,
    })
}

/// Where a card field is: the sites of the tab and of the field's own frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardPlace {
    /// The top-level page.
    pub tab: PageUrl,
    /// The document that holds the field; the page itself if it isn't in a
    /// frame.
    pub frame: PageUrl,
    /// Identity of the page, so that another tab with the same site differs.
    pub page_token: u64,
}

/// The only place that works out the two sites of a card field, from
/// Accessibility alone. Anything that can't be read is a refusal, and the
/// http allowlist doesn't count.
pub fn card_place(focus: &FocusedElement) -> Result<CardPlace, Refusal> {
    let parse = |url: &Option<String>| {
        url.as_deref()
            .and_then(|u| PageUrl::parse(u).ok())
            .ok_or(Refusal::CardHostUnknown)
    };
    let frame = parse(&focus.document_url)?;
    let tab = parse(&focus.top_document_url)?;
    let page_token = focus.page_token.ok_or(Refusal::CardHostUnknown)?;
    // Without the whole way up, the "tab" can be a frame of another site.
    if !focus.reached_window || focus.web_area_urls.is_empty() {
        return Err(Refusal::CardHostUnknown);
    }
    let areas = focus
        .web_area_urls
        .iter()
        .map(parse)
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(third) = areas
        .iter()
        .find(|a| a.host() != tab.host() && a.host() != frame.host())
    {
        return Err(Refusal::CardFrameBetween { host: third.host() });
    }
    for url in [&tab, &frame].into_iter().chain(&areas) {
        let secure = url.is_https() || (url.scheme() == "http" && url.is_loopback());
        if !secure {
            return Err(Refusal::Insecure { host: url.host() });
        }
    }
    Ok(CardPlace {
        tab,
        frame,
        page_token,
    })
}

/// The card field a press is for, once all checks passed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardContext {
    pub app: AppId,
    pub browser: &'static Browser,
    pub focus: FocusedElement,
    pub place: CardPlace,
    /// The browser has AppleScript but gave no address (CTX-013); fill needs
    /// a confirm.
    pub single_source: bool,
    /// AppleScript was refused: Automation for this browser is off (APP-011).
    pub automation_denied: bool,
}

/// Applies the rules for cards. `script` is only called for a browser that
/// has an AppleScript URL source, once Accessibility gave both sites. It can
/// contradict the tab's site, but never fills in a missing one.
pub fn resolve_card(
    app: Option<AppId>,
    focus: Option<FocusedElement>,
    script: impl FnOnce(&Browser) -> ScriptUrl,
    settings: &Settings,
) -> Result<CardContext, Refusal> {
    let app = app.ok_or(Refusal::NoFrontmostApp)?;
    let browser = match target_for(&app.bundle_id, settings) {
        Some(Target::Browser(b)) => b,
        Some(Target::App(_)) => return Err(Refusal::CardNotInBrowser),
        None => return Err(Refusal::UnsupportedApp { name: app.name }),
    };
    let focus = focus
        .filter(|f| f.in_web_content)
        .ok_or(Refusal::NotInWebContent)?;
    if focus.kind == FieldKind::Other {
        return Err(Refusal::NotATextField);
    }
    let place = card_place(&focus)?;

    let (mut single_source, mut automation_denied) = (false, false);
    if browser.url_script.is_some() {
        let answer = script(browser);
        automation_denied = answer == ScriptUrl::PermissionDenied;
        let url = match answer {
            ScriptUrl::Url(s) => PageUrl::parse(&s).ok(),
            ScriptUrl::PermissionDenied | ScriptUrl::Unavailable(_) => None,
        };
        match url {
            Some(u) if u.host() != place.tab.host() => {
                return Err(Refusal::SourcesDisagree {
                    ax_host: place.tab.host(),
                    script_host: u.host(),
                })
            }
            Some(_) => {}
            None => single_source = true,
        }
    }
    Ok(CardContext {
        app,
        browser,
        focus,
        place,
        single_source,
        automation_denied,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOP: &str = "https://shop.example.com/pay";
    const PAY: &str = "https://pay.example.net/number";

    /// A card field with these web areas around it, innermost first.
    fn field(areas: &[&str]) -> FocusedElement {
        let urls: Vec<Option<String>> = areas.iter().map(|u| Some(u.to_string())).collect();
        FocusedElement {
            token: 1,
            window_token: 2,
            kind: FieldKind::Text,
            in_web_content: true,
            document_url: urls.first().cloned().flatten(),
            top_document_url: urls.last().cloned().flatten(),
            looks_like_otp: false,
            web_area_urls: urls,
            reached_window: true,
            page_token: Some(3),
            dropdown: false,
        }
    }

    fn app(bundle_id: &str) -> Option<AppId> {
        Some(AppId {
            bundle_id: bundle_id.into(),
            pid: 1,
            name: "Some App".into(),
        })
    }

    fn insecure(host: &str) -> Result<CardPlace, Refusal> {
        Err(Refusal::Insecure { host: host.into() })
    }

    const ORION: &str = "com.kagi.kagimacOS";
    const FIREFOX: &str = "org.mozilla.firefox";

    fn page(url: &str) -> impl FnOnce(&Browser) -> ScriptUrl + '_ {
        move |_| ScriptUrl::Url(url.into())
    }

    fn no_script(_: &Browser) -> ScriptUrl {
        panic!("AppleScript was asked")
    }

    #[test]
    fn card_place_has_both_hosts() {
        let on_page = card_place(&field(&[SHOP])).unwrap();
        assert_eq!(on_page.tab.host(), "shop.example.com");
        assert_eq!(on_page.frame.host(), "shop.example.com");
        assert_eq!(on_page.page_token, 3);

        let in_frame = card_place(&field(&[PAY, SHOP])).unwrap();
        assert_eq!(in_frame.tab.host(), "shop.example.com");
        assert_eq!(in_frame.frame.host(), "pay.example.net");
    }

    #[test]
    fn card_052_a_missing_host_is_refused() {
        let unknown = Err(Refusal::CardHostUnknown);
        for bad in ["about:blank", "data:text/html,x", "", "not an address"] {
            assert_eq!(card_place(&field(&[bad, SHOP])), unknown, "frame {bad:?}");
            assert_eq!(card_place(&field(&[PAY, bad])), unknown, "tab {bad:?}");
            assert_eq!(
                card_place(&field(&[PAY, bad, SHOP])),
                unknown,
                "between {bad:?}"
            );
        }
        let mut f = field(&[PAY, SHOP]);
        f.document_url = None;
        assert_eq!(card_place(&f), unknown);
        let mut f = field(&[PAY, SHOP]);
        f.top_document_url = None;
        assert_eq!(card_place(&f), unknown);
        let mut f = field(&[PAY, SHOP, SHOP]);
        f.web_area_urls[1] = None;
        assert_eq!(card_place(&f), unknown);
        let mut f = field(&[SHOP]);
        f.web_area_urls.clear();
        assert_eq!(card_place(&f), unknown);
        let mut f = field(&[SHOP]);
        f.page_token = None;
        assert_eq!(card_place(&f), unknown);
    }

    #[test]
    fn card_052_a_walk_that_ends_early_is_refused() {
        // Looks like a page of its own, but could be a frame.
        let mut f = field(&[PAY]);
        f.reached_window = false;
        assert_eq!(card_place(&f), Err(Refusal::CardHostUnknown));
    }

    #[test]
    fn card_055_a_third_host_in_between_is_refused() {
        let ads = "https://ads.example.org/";
        assert_eq!(
            card_place(&field(&[PAY, ads, SHOP])),
            Err(Refusal::CardFrameBetween {
                host: "ads.example.org".into()
            })
        );
        // The page's or the frame's own host in between is fine.
        assert!(card_place(&field(&[PAY, PAY, SHOP, SHOP])).is_ok());
        // The page's site around and inside a foreign frame isn't.
        assert!(matches!(
            card_place(&field(&[SHOP, ads, SHOP])),
            Err(Refusal::CardFrameBetween { .. })
        ));
    }

    #[test]
    fn card_060_http_is_refused() {
        let (http_shop, http_pay) = ("http://shop.example.com/", "http://pay.example.net/");
        assert_eq!(
            card_place(&field(&[http_shop])),
            insecure("shop.example.com")
        );
        assert_eq!(
            card_place(&field(&[http_pay, SHOP])),
            insecure("pay.example.net")
        );
        assert_eq!(
            card_place(&field(&[PAY, http_shop])),
            insecure("shop.example.com")
        );
        assert_eq!(
            card_place(&field(&[PAY, http_pay, SHOP])),
            insecure("pay.example.net")
        );
    }

    #[test]
    fn card_060_the_http_allowlist_does_not_count() {
        let settings = Settings {
            http_allowlist: vec!["router.lan".into()],
            ..Default::default()
        };
        let url = "http://router.lan/";
        let focus = || Some(field(&[url]));
        assert!(resolve(app(ORION), focus(), page(url), &settings).is_ok());
        assert_eq!(
            resolve_card(app(ORION), focus(), no_script, &settings),
            Err(Refusal::Insecure {
                host: "router.lan".into()
            })
        );
    }

    #[test]
    fn card_061_loopback_is_allowed() {
        for url in [
            "http://localhost:8080/",
            "http://127.0.0.1/",
            "http://[::1]:80/",
        ] {
            assert!(card_place(&field(&[url])).is_ok(), "{url}");
        }
    }

    #[test]
    fn card_053_applescript_checks_the_tab_host() {
        let s = Settings::default();
        let focus = || Some(field(&[PAY, SHOP]));

        let ok = resolve_card(app(ORION), focus(), page(SHOP), &s).unwrap();
        assert!(!ok.single_source);
        assert_eq!(ok.place.frame.host(), "pay.example.net");

        // The frame's host isn't the tab's, also if AppleScript says so.
        assert_eq!(
            resolve_card(app(ORION), focus(), page(PAY), &s),
            Err(Refusal::SourcesDisagree {
                ax_host: "shop.example.com".into(),
                script_host: "pay.example.net".into()
            })
        );

        let denied =
            resolve_card(app(ORION), focus(), |_| ScriptUrl::PermissionDenied, &s).unwrap();
        assert!(denied.single_source && denied.automation_denied);
        let silent = resolve_card(
            app(ORION),
            focus(),
            |_| ScriptUrl::Unavailable("no window".into()),
            &s,
        )
        .unwrap();
        assert!(silent.single_source && !silent.automation_denied);

        // Firefox has no AppleScript, so there is nothing to compare.
        let firefox = resolve_card(app(FIREFOX), focus(), no_script, &s).unwrap();
        assert!(!firefox.single_source);
    }

    #[test]
    fn card_052_applescript_never_fills_in_a_host() {
        let mut f = field(&[SHOP]);
        f.document_url = None;
        f.top_document_url = None;
        f.web_area_urls = vec![None];
        assert_eq!(
            resolve_card(app(ORION), Some(f), no_script, &Settings::default()),
            Err(Refusal::CardHostUnknown)
        );
    }

    #[test]
    fn resolve_card_needs_a_text_field_on_a_page_in_a_browser() {
        let s = Settings::default();
        let run = |bundle: &str, focus: Option<FocusedElement>, s: &Settings| {
            resolve_card(app(bundle), focus, no_script, s).unwrap_err()
        };
        let native = crate::apps::known_apps()[0].bundle_ids[0].clone();
        assert_eq!(
            run(&native, Some(field(&[SHOP])), &s),
            Refusal::CardNotInBrowser
        );
        let unsupported = Refusal::UnsupportedApp {
            name: "Some App".into(),
        };
        assert_eq!(
            run("com.example.unknown", Some(field(&[SHOP])), &s),
            unsupported
        );
        // A browser that the user turned off stays off for cards.
        let off = Settings {
            disabled_apps: vec![ORION.into()],
            ..Default::default()
        };
        assert_eq!(run(ORION, Some(field(&[SHOP])), &off), unsupported);

        assert_eq!(run(ORION, None, &s), Refusal::NotInWebContent);
        let mut address_bar = field(&[SHOP]);
        address_bar.in_web_content = false;
        assert_eq!(run(ORION, Some(address_bar), &s), Refusal::NotInWebContent);
        let mut button = field(&[SHOP]);
        button.kind = FieldKind::Other;
        assert_eq!(run(ORION, Some(button), &s), Refusal::NotATextField);
    }

    fn save(
        bundle: &str,
        focus: Option<FocusedElement>,
        script: ScriptUrl,
        s: &Settings,
    ) -> Result<PageContext, Refusal> {
        resolve_save(app(bundle), focus, |_| script, s)
    }

    fn at(url: &str) -> ScriptUrl {
        ScriptUrl::Url(url.into())
    }

    /// The focus is on the page itself, as after a sign-in.
    fn no_field(areas: &[&str]) -> FocusedElement {
        FocusedElement {
            kind: FieldKind::Other,
            ..field(areas)
        }
    }

    #[test]
    fn saving_needs_no_text_field_and_filling_still_does() {
        let s = Settings::default();
        let ctx = save(ORION, Some(no_field(&[SHOP])), at(SHOP), &s).unwrap();
        assert_eq!(ctx.url.host(), "shop.example.com");
        assert!(!ctx.single_source && !ctx.not_encrypted);
        assert_eq!(
            resolve(app(ORION), Some(no_field(&[SHOP])), no_script, &s),
            Err(Refusal::NotATextField)
        );

        let mut address_bar = field(&[SHOP]);
        address_bar.in_web_content = false;
        for outside in [None, Some(address_bar)] {
            assert_eq!(
                save(ORION, outside, at(SHOP), &s),
                Err(Refusal::NotInWebContent)
            );
        }
    }

    #[test]
    fn saving_uses_the_page_rules_of_filling() {
        let s = Settings {
            http_allowlist: vec!["router.lan".into()],
            ..Default::default()
        };
        let evil = "https://shop.example.com.evil.test/";
        let gone = || ScriptUrl::Unavailable("no window".into());
        let mut unreadable = field(&[SHOP]);
        unreadable.document_url = None;
        unreadable.top_document_url = None;
        for (bundle, focus, script) in [
            (ORION, field(&[SHOP]), at(SHOP)),
            (ORION, field(&[SHOP]), at(evil)),
            (ORION, field(&[SHOP]), gone()),
            (ORION, field(&[SHOP]), ScriptUrl::PermissionDenied),
            (ORION, field(&[PAY, SHOP]), at(SHOP)),
            (ORION, unreadable.clone(), at(SHOP)),
            (ORION, unreadable.clone(), gone()),
            (ORION, unreadable.clone(), ScriptUrl::PermissionDenied),
            (FIREFOX, field(&[SHOP]), gone()),
            (FIREFOX, unreadable, gone()),
            ("com.example.unknown", field(&[SHOP]), at(SHOP)),
        ] {
            let filled = resolve(app(bundle), Some(focus.clone()), |_| script.clone(), &s);
            let saved = save(bundle, Some(focus.clone()), script.clone(), &s);
            assert_eq!(saved, filled, "{bundle} {focus:?} {script:?}");
        }
        for (url, expected) in [
            ("http://shop.example.com/", None),
            ("http://router.lan/", Some(true)),
            ("http://localhost:8080/", Some(true)),
            ("http://[::1]:8080/", Some(true)),
            (SHOP, Some(false)),
        ] {
            let ctx = save(ORION, Some(no_field(&[url])), at(url), &s);
            match expected {
                Some(not_encrypted) => assert_eq!(ctx.unwrap().not_encrypted, not_encrypted),
                None => assert!(matches!(ctx, Err(Refusal::Insecure { .. })), "{url}"),
            }
        }
    }

    #[test]
    fn saving_is_for_browsers_only() {
        let native = crate::apps::known_apps()[0].bundle_ids[0].clone();
        let mut own_field = field(&[SHOP]);
        own_field.in_web_content = false;
        // A page inside the app counts as the app.
        for focus in [Some(field(&[SHOP])), Some(own_field), None] {
            assert_eq!(
                resolve_save(app(&native), focus, no_script, &Settings::default()),
                Err(Refusal::SaveNotInBrowser)
            );
        }
        assert_eq!(
            resolve_save(None, None, no_script, &Settings::default()),
            Err(Refusal::NoFrontmostApp)
        );
    }

    #[test]
    fn every_reason_says_that_nothing_was_saved() {
        let (name, host) = ("Orion".to_string(), "shop.example.com".to_string());
        for reason in [
            Refusal::NoFrontmostApp,
            Refusal::UnsupportedApp { name: name.clone() },
            Refusal::NotInWebContent,
            Refusal::ReadRefused {
                name: name.clone(),
                setting: "System Settings",
            },
            Refusal::NotATextField,
            Refusal::NoUrl {
                automation_denied: true,
                browser: name.clone(),
            },
            Refusal::NoUrl {
                automation_denied: false,
                browser: name,
            },
            Refusal::SourcesDisagree {
                ax_host: host.clone(),
                script_host: "example.net".into(),
            },
            Refusal::CrossOrigin {
                frame_host: "example.net".into(),
                top_host: host.clone(),
            },
            Refusal::Insecure { host: host.clone() },
            Refusal::BadUrl,
            Refusal::CardNotInBrowser,
            Refusal::CardHostUnknown,
            Refusal::CardFrameBetween { host },
            Refusal::SaveNotInBrowser,
        ] {
            let text = reason.save_message();
            assert!(text.to_lowercase().contains("nothing was saved"), "{text}");
            assert!(!text.replace("wardenfill", "").contains("fill"), "{text}");
        }
    }
}
