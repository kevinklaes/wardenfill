//! The browsers and apps wardenfill fills into.
//!
//! Browsers are matched by page URL (spec: browser-context). Apps are matched
//! by their bundle id through `macapp://<bundle-id>` URIs saved on vault
//! items, with logins for the app's own web domains offered as suggestions
//! that need a confirm (spec: native-apps).
//!
//! Bundle ids come from the apps' current releases as far as known; the
//! `wardenfill probe` command prints the real one for any app, and users can
//! add apps in settings (`extra_apps`).

use serde::{Deserialize, Serialize};

/// A browser the helper knows how to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Browser {
    pub name: &'static str,
    pub bundle_ids: &'static [&'static str],
    /// AppleScript that returns the URL of the active tab of the front
    /// window, if the browser has one. Without it, the Accessibility URL of
    /// the field's document is the only source (Firefox family).
    pub url_script: Option<&'static str>,
}

const SAFARI_STYLE: Option<&str> = Some("URL of current tab of front window");
const CHROME_STYLE: Option<&str> = Some("URL of active tab of front window");

pub const BROWSERS: &[Browser] = &[
    Browser {
        name: "Orion",
        bundle_ids: &["com.kagi.kagimacOS", "com.kagi.kagimacOS.RC"],
        url_script: SAFARI_STYLE,
    },
    Browser {
        name: "Safari",
        bundle_ids: &["com.apple.Safari", "com.apple.SafariTechnologyPreview"],
        url_script: SAFARI_STYLE,
    },
    Browser {
        name: "Chrome",
        bundle_ids: &[
            "com.google.Chrome",
            "com.google.Chrome.beta",
            "com.google.Chrome.dev",
            "com.google.Chrome.canary",
        ],
        url_script: CHROME_STYLE,
    },
    Browser {
        name: "Chromium",
        bundle_ids: &["org.chromium.Chromium"],
        url_script: CHROME_STYLE,
    },
    Browser {
        name: "Brave",
        bundle_ids: &[
            "com.brave.Browser",
            "com.brave.Browser.beta",
            "com.brave.Browser.nightly",
        ],
        url_script: CHROME_STYLE,
    },
    Browser {
        name: "Edge",
        bundle_ids: &[
            "com.microsoft.edgemac",
            "com.microsoft.edgemac.Beta",
            "com.microsoft.edgemac.Dev",
        ],
        url_script: CHROME_STYLE,
    },
    Browser {
        name: "Arc",
        bundle_ids: &["company.thebrowser.Browser"],
        url_script: CHROME_STYLE,
    },
    Browser {
        name: "Vivaldi",
        bundle_ids: &["com.vivaldi.Vivaldi"],
        url_script: CHROME_STYLE,
    },
    Browser {
        name: "Opera",
        bundle_ids: &["com.operasoftware.Opera"],
        url_script: None,
    },
    Browser {
        name: "DuckDuckGo",
        bundle_ids: &["com.duckduckgo.macos.browser"],
        url_script: None,
    },
    Browser {
        name: "Firefox",
        bundle_ids: &[
            "org.mozilla.firefox",
            "org.mozilla.firefoxdeveloperedition",
            "org.mozilla.nightly",
        ],
        url_script: None,
    },
    Browser {
        name: "Zen",
        bundle_ids: &["app.zen-browser.zen"],
        url_script: None,
    },
    Browser {
        name: "LibreWolf",
        bundle_ids: &["io.gitlab.librewolf-community"],
        url_script: None,
    },
    Browser {
        name: "Floorp",
        bundle_ids: &["one.ablaze.floorp"],
        url_script: None,
    },
];

/// An app with its own login fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownApp {
    pub name: String,
    pub bundle_ids: Vec<String>,
    /// Web domains whose logins also work in the app (offered with a
    /// confirm when no `macapp://` login is saved).
    #[serde(default)]
    pub domains: Vec<String>,
}

const MICROSOFT: &[&str] = &[
    "microsoft.com",
    "live.com",
    "microsoftonline.com",
    "office.com",
];

/// Common Mac apps with logins (about two dozen; picked for breadth, not
/// ranked). Terminals, system password prompts and password managers are
/// left out on purpose (see the native-apps spec).
const APPS: &[(&str, &[&str], &[&str])] = &[
    ("Slack", &["com.tinyspeck.slackmacgap"], &["slack.com"]),
    ("Discord", &["com.hnc.Discord"], &["discord.com"]),
    (
        "Microsoft Teams",
        &["com.microsoft.teams2", "com.microsoft.teams"],
        MICROSOFT,
    ),
    ("Microsoft Outlook", &["com.microsoft.Outlook"], MICROSOFT),
    (
        "Microsoft Office",
        &[
            "com.microsoft.Word",
            "com.microsoft.Excel",
            "com.microsoft.Powerpoint",
            "com.microsoft.onenote.mac",
        ],
        MICROSOFT,
    ),
    ("OneDrive", &["com.microsoft.OneDrive"], MICROSOFT),
    ("Windows App", &["com.microsoft.rdc.macos"], &[]),
    ("Zoom", &["us.zoom.xos"], &["zoom.us"]),
    ("Webex", &["Cisco-Systems.Spark"], &["webex.com"]),
    ("Spotify", &["com.spotify.client"], &["spotify.com"]),
    (
        "Steam",
        &["com.valvesoftware.steam"],
        &["steampowered.com", "steamcommunity.com"],
    ),
    (
        "Battle.net",
        &["net.battle.app"],
        &["battle.net", "blizzard.com"],
    ),
    (
        "Epic Games Launcher",
        &["com.epicgames.EpicGamesLauncher"],
        &["epicgames.com"],
    ),
    ("Dropbox", &["com.getdropbox.dropbox"], &["dropbox.com"]),
    ("Notion", &["notion.id"], &["notion.so", "notion.com"]),
    ("Figma", &["com.figma.Desktop"], &["figma.com"]),
    ("Linear", &["com.linear"], &["linear.app"]),
    ("Obsidian", &["md.obsidian"], &["obsidian.md"]),
    (
        "Visual Studio Code",
        &["com.microsoft.VSCode"],
        &["github.com"],
    ),
    (
        "GitHub Desktop",
        &["com.github.GitHubClient"],
        &["github.com"],
    ),
    ("Docker Desktop", &["com.docker.docker"], &["docker.com"]),
    ("Postman", &["com.postmanlabs.mac"], &["postman.com"]),
    (
        "Adobe Creative Cloud",
        &["com.adobe.acc.AdobeCreativeCloud"],
        &["adobe.com"],
    ),
    (
        "Telegram",
        &["ru.keepcoder.Telegram", "org.telegram.desktop"],
        &["telegram.org"],
    ),
    ("WhatsApp", &["net.whatsapp.WhatsApp"], &["whatsapp.com"]),
    (
        "Tailscale",
        &["io.tailscale.ipn.macsys", "io.tailscale.ipn.macos"],
        &["tailscale.com"],
    ),
    ("Cyberduck", &["ch.sudo.cyberduck"], &[]),
    ("Transmit", &["com.panic.transmit"], &[]),
    ("FileZilla", &["org.filezilla-project.filezilla"], &[]),
    ("Thunderbird", &["org.mozilla.thunderbird"], &[]),
];

pub fn known_apps() -> Vec<KnownApp> {
    APPS.iter()
        .map(|(n, ids, d)| KnownApp {
            name: n.to_string(),
            bundle_ids: ids.iter().map(|s| s.to_string()).collect(),
            domains: d.iter().map(|s| s.to_string()).collect(),
        })
        .collect()
}

/// What the frontmost app is to wardenfill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Browser(&'static Browser),
    App(KnownApp),
}

impl Target {
    pub fn name(&self) -> &str {
        match self {
            Self::Browser(b) => b.name,
            Self::App(a) => &a.name,
        }
    }
}

fn eq_id(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

pub fn target_for(bundle_id: &str, settings: &crate::settings::Settings) -> Option<Target> {
    if settings.disabled_apps.iter().any(|d| eq_id(d, bundle_id)) {
        return None;
    }
    if let Some(b) = BROWSERS
        .iter()
        .find(|b| b.bundle_ids.iter().any(|id| eq_id(id, bundle_id)))
    {
        return Some(Target::Browser(b));
    }
    settings
        .extra_apps
        .iter()
        .cloned()
        .chain(known_apps())
        .find(|a| a.bundle_ids.iter().any(|id| eq_id(id, bundle_id)))
        .map(Target::App)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn bundle_ids_are_unique() {
        let mut seen = HashSet::new();
        for b in BROWSERS {
            for id in b.bundle_ids {
                assert!(seen.insert(id.to_lowercase()), "{id} twice");
            }
        }
        for a in known_apps() {
            for id in &a.bundle_ids {
                assert!(seen.insert(id.to_lowercase()), "{id} twice");
            }
        }
    }
}
