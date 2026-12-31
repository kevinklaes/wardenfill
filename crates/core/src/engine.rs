//! The hotkey → context → match → pick → fill flow.

use std::time::{Duration, Instant};

use log::{debug, info};
use zeroize::Zeroizing;

use crate::card::{CardIndex, CardPart, CardReport};
use crate::context::{self, PageContext, Target};
use crate::fill::{type_guarded, FocusGuard, StopReason};
use crate::loghash;
use crate::matching::{self, LoginMeta, RecentUse};
use crate::platform::{
    describe_pin, AppId, FieldKind, FocusedElement, Picker, PickerAction, PickerChoice, PickerItem,
    PickerRequest, Platform,
};
use crate::settings::Settings;
use crate::totp;
use crate::vault::{LoginSecret, Vault, VaultError, VaultStatus};

mod cards;
mod save;
use cards::{CardPick, Path};
pub use save::{PageFill, SaveOutcome};

/// How long the two-step and one-time-code memory lasts (FILL-012, TOTP-010).
pub const FOLLOW_UP_WINDOW: Duration = Duration::from_secs(120);
/// How long copied usernames and passwords stay on the clipboard (FILL-040).
pub const COPY_CLEAR: Duration = Duration::from_secs(15);
/// How long a copied TOTP code stays on the clipboard (Q6, TOTP-002).
pub const TOTP_CLEAR: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FillOutcome {
    /// Username and/or password typed.
    Filled {
        id: String,
        username: bool,
        password: bool,
        submitted: bool,
    },
    /// Two-step login: username typed, password left for the next press.
    UsernameOnly {
        id: String,
    },
    CodeFilled {
        id: String,
    },
    Copied {
        id: String,
    },
    /// A card was picked and fetched. The report says what was typed, which
    /// can be nothing.
    Card {
        id: String,
        report: CardReport,
    },
    Cancelled,
    Refused(String),
    Stopped(String),
    Failed(String),
}

/// What started a fill.
#[derive(Debug, Clone, Copy)]
enum Trigger {
    Hotkey,
    /// The user said which card part the focused field is for.
    Card(CardPart),
}

#[derive(Debug, Clone)]
struct LastFill {
    id: String,
    base_domain: String,
    at: Instant,
    password_pending: bool,
    has_totp: bool,
}

#[derive(Default)]
pub struct Engine {
    pub settings: Settings,
    index: Option<Vec<LoginMeta>>,
    /// Set and dropped together with `index`.
    cards: Option<CardIndex>,
    card_pick: Option<CardPick>,
    recent: RecentUse,
    last_fill: Option<LastFill>,
    last_sync: Option<std::time::SystemTime>,
    /// Signer of each app the user allowed, by bundle id (NATIVE-020).
    pins: std::collections::BTreeMap<String, String>,
    pins_changed: bool,
}

/// How long a browser gets to show the focused field, and the pause between
/// two looks.
const FIELD_WAIT: Duration = Duration::from_millis(1500);
const FIELD_RETRY: Duration = Duration::from_millis(100);

/// "No field" has a different cure when macOS is what hides it.
fn refusal(p: &dyn Platform, r: context::Refusal, app: Option<String>) -> context::Refusal {
    use context::Refusal::{NotATextField, NotInWebContent, ReadRefused};
    match (r, app) {
        (NotInWebContent | NotATextField, Some(name)) if p.focus_read_refused() => ReadRefused {
            name,
            setting: p.permission_setting(),
        },
        (r, _) => r,
    }
}

impl Engine {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            ..Default::default()
        }
    }

    pub fn index_len(&self) -> Option<usize> {
        self.index.as_ref().map(Vec::len)
    }

    pub fn last_sync(&self) -> Option<std::time::SystemTime> {
        self.last_sync
    }

    pub fn recent(&self) -> &RecentUse {
        &self.recent
    }

    pub fn set_recent(&mut self, r: RecentUse) {
        self.recent = r;
    }

    pub fn pins(&self) -> &std::collections::BTreeMap<String, String> {
        &self.pins
    }

    pub fn set_pins(&mut self, pins: std::collections::BTreeMap<String, String>) {
        self.pins = pins;
    }

    /// Trusts an app's signer without asking (tests, migration).
    pub fn pin_signer(&mut self, bundle_id: &str, pin: &str) {
        self.pins
            .insert(bundle_id.to_ascii_lowercase(), pin.to_string());
    }

    /// True once after the pins changed, so the app knows to save them.
    pub fn take_pins_changed(&mut self) -> bool {
        std::mem::take(&mut self.pins_changed)
    }

    /// NATIVE-020…022: the app must be signed with an identity, and by the
    /// same signer as when the user first allowed it. `done` is what didn't
    /// happen if not: "filled" or "saved".
    fn check_signer(
        &mut self,
        p: &dyn Platform,
        picker: &dyn Picker,
        app: &AppId,
        name: &str,
        done: &str,
    ) -> Result<(), FillOutcome> {
        let key = app.bundle_id.to_ascii_lowercase();
        let signer = p.app_signer(app);
        let Some(pin) = signer.pin() else {
            return Err(FillOutcome::Refused(format!(
                "{name} isn't signed by an identified developer (signer: {}), so nothing was {done}.",
                signer.describe()
            )));
        };
        match self.pins.get(&key) {
            Some(known) if *known == pin => Ok(()),
            Some(known) => Err(FillOutcome::Refused(format!(
                "{name} is now signed by {} instead of {}. Nothing was {done}. If you just updated or reinstalled it on purpose, remove its entry from pins.json in the settings folder.",
                signer.describe(),
                describe_pin(known)
            ))),
            None => {
                if picker.confirm(&format!(
                    "First fill into {name}. It's signed by {}. Allow wardenfill to fill into {name} from now on?",
                    signer.describe()
                )) {
                    self.pins.insert(key, pin);
                    self.pins_changed = true;
                    Ok(())
                } else {
                    Err(FillOutcome::Cancelled)
                }
            }
        }
    }

    /// Drops the index and follow-up memory (VAULT-022/023).
    pub fn forget(&mut self) {
        self.index = None;
        self.cards = None;
        self.last_fill = None;
        self.forget_card();
    }

    /// Drops the remembered card pick only, for a sleep or screen lock that
    /// doesn't lock the vault.
    pub fn forget_card(&mut self) {
        self.card_pick = None;
    }

    /// Locks the vault and drops the index (menu Lock, sleep, screen lock).
    pub fn lock(&mut self, vault: &dyn Vault) -> Result<(), VaultError> {
        self.forget();
        vault.lock()
    }

    /// `bwx sync`, then rebuild the index. On failure the old index stays
    /// usable (VAULT-031).
    pub fn sync(&mut self, vault: &dyn Vault) -> Result<(), VaultError> {
        self.sync_and_index(vault).map(|_| ())
    }

    /// Like `sync`. The client also syncs while it is locked; the index is
    /// new only if the answer is `Unlocked`.
    fn sync_and_index(&mut self, vault: &dyn Vault) -> Result<VaultStatus, VaultError> {
        self.sync_client(vault)?;
        let status = vault.status()?;
        if status == VaultStatus::Unlocked {
            self.build_index(vault)?;
        }
        Ok(status)
    }

    fn sync_client(&mut self, vault: &dyn Vault) -> Result<(), VaultError> {
        vault.sync()?;
        self.last_sync = Some(std::time::SystemTime::now());
        Ok(())
    }

    /// Makes sure the vault is unlocked and the index built. Starts an unlock
    /// if needed (VAULT-020).
    fn ensure_unlocked(&mut self, vault: &dyn Vault) -> Result<(), VaultError> {
        match vault.status()? {
            VaultStatus::Unlocked => {}
            VaultStatus::Locked => {
                // A stale index from before the agent locked itself is never
                // used (VAULT-023).
                self.forget();
                vault.unlock()?;
            }
        }
        if self.index.is_none() {
            self.build_index(vault)?;
        }
        Ok(())
    }

    fn build_index(&mut self, vault: &dyn Vault) -> Result<(), VaultError> {
        let all = vault.list_all()?;
        self.index = Some(all.logins);
        self.cards = Some(all.cards);
        Ok(())
    }

    fn login(&self, id: &str) -> Option<&LoginMeta> {
        self.index.as_ref()?.iter().find(|l| l.id == id)
    }

    /// Handles one press of the fill hotkey.
    pub fn on_hotkey(
        &mut self,
        p: &dyn Platform,
        vault: &dyn Vault,
        picker: &dyn Picker,
    ) -> FillOutcome {
        self.press(p, vault, picker, Trigger::Hotkey)
    }

    /// Handles "Fill a card field" with the part that the user chose. The ZIP
    /// isn't offered there: it is only filled as part of a card.
    pub fn on_card_field(
        &mut self,
        part: CardPart,
        p: &dyn Platform,
        vault: &dyn Vault,
        picker: &dyn Picker,
    ) -> FillOutcome {
        self.press(p, vault, picker, Trigger::Card(part))
    }

    fn press(
        &mut self,
        p: &dyn Platform,
        vault: &dyn Vault,
        picker: &dyn Picker,
        trigger: Trigger,
    ) -> FillOutcome {
        let out = self.run(p, vault, picker, trigger);
        match &out {
            FillOutcome::Refused(m) | FillOutcome::Stopped(m) | FillOutcome::Failed(m) => {
                p.notify(m)
            }
            FillOutcome::Card { report, .. } => p.notify(&report.message()),
            _ => {}
        }
        info!("fill outcome: {}", outcome_kind(&out));
        out
    }

    fn run(
        &mut self,
        p: &dyn Platform,
        vault: &dyn Vault,
        picker: &dyn Picker,
        trigger: Trigger,
    ) -> FillOutcome {
        let mut sw = Stopwatch::start();
        if !p.accessibility_trusted() {
            return FillOutcome::Refused(format!(
                "wardenfill needs Accessibility permission to read the focused field and type. Turn it on in {}.",
                p.permission_setting()
            ));
        }

        // Cheap checks first, so a press in an unsupported app doesn't start
        // an unlock.
        if let Some(app) = p.frontmost_app() {
            let refused = match context::target_for(&app.bundle_id, &self.settings) {
                None => Some(context::Refusal::UnsupportedApp { name: app.name }),
                Some(Target::App(_)) if matches!(trigger, Trigger::Card(_)) => {
                    Some(context::Refusal::CardNotInBrowser)
                }
                Some(_) => None,
            };
            if let Some(r) = refused {
                // Not the tab that the card was picked for.
                self.forget_card();
                return FillOutcome::Refused(r.message());
            }
        }

        sw.lap("frontmost app");
        match self.ensure_unlocked(vault) {
            Ok(()) => {}
            Err(VaultError::UnlockCancelled) => return FillOutcome::Refused("Vault locked".into()),
            Err(e) => return FillOutcome::Failed(e.to_string()),
        }
        sw.lap("vault state (and unlock, list)");

        // Read the context after any unlock: the user may have moved.
        let (app, focus) = self.read_focus(p, true);
        self.forget_card_elsewhere(p, app.as_ref(), focus.as_ref());
        match self.choose_path(p, trigger, app.as_ref(), focus.as_ref()) {
            Ok(Path::Login) => {}
            Ok(Path::Card { part, field }) => {
                sw.lap("card field");
                return self.run_card(p, vault, picker, app, part, *field, &mut sw);
            }
            Err(out) => return out,
        }
        let app_name = app.as_ref().map(|a| a.name.clone());
        let ctx = match context::resolve(app, focus, |b| p.script_tab_url(b), &self.settings) {
            Ok(c) => c,
            Err(r) => return FillOutcome::Refused(refusal(p, r, app_name).message()),
        };
        sw.lap("page address and field");
        // NATIVE-020…022: only fill into apps whose signer is known and
        // unchanged since the first fill.
        if let Err(out) = self.check_signer(p, picker, &ctx.app, ctx.target.name(), "filled") {
            return out;
        }
        sw.lap("app signature");

        let base = ctx.url.base_domain();
        debug!(
            "context host={} single_source={}",
            loghash::host(&ctx.url.host()),
            ctx.single_source
        );

        // Follow-ups within two minutes on the same site skip the picker.
        if let Some(last) = self.last_fill.clone() {
            let fresh =
                p.now().duration_since(last.at) < FOLLOW_UP_WINDOW && last.base_domain == base;
            if fresh && !ctx.single_source {
                if ctx.focus.looks_like_otp && last.has_totp {
                    return self.fill_code(p, vault, &ctx, &last.id);
                }
                if ctx.focus.kind == FieldKind::Secure && last.password_pending {
                    return match vault.secret(&last.id) {
                        Ok(secret) => self.fill_login(p, vault, &ctx, &last.id, secret),
                        Err(e) => FillOutcome::Failed(e.to_string()),
                    };
                }
            }
        }

        let request = self.picker_request(&ctx);
        sw.lap("matching logins");
        let picked = picker.pick(&request);
        sw.lap("picker open (until you choose)");
        let (id, action) = match picked {
            PickerChoice::Cancelled => return FillOutcome::Cancelled,
            PickerChoice::Item { id, action } => (id, action),
        };
        let Some(item) = request.find(&id) else {
            return FillOutcome::Failed("The picked login is no longer in the vault.".into());
        };

        if matches!(
            action,
            PickerAction::CopyUsername | PickerAction::CopyPassword
        ) {
            let secret = match vault.secret(&id) {
                Ok(s) => s,
                Err(e) => return FillOutcome::Failed(e.to_string()),
            };
            let value = if action == PickerAction::CopyUsername {
                secret.username
            } else {
                secret.password
            };
            return match value {
                Some(v) => {
                    p.set_clipboard_concealed(&v, COPY_CLEAR);
                    FillOutcome::Copied { id }
                }
                None => FillOutcome::Failed("That login has no value to copy.".into()),
            };
        }

        // VAULT-011: only the picked item's secret is fetched, and only now.
        let secret = match vault.secret(&id) {
            Ok(s) => s,
            Err(e) => return FillOutcome::Failed(e.to_string()),
        };
        sw.lap("fetch the login from the vault");
        // The vault list doesn't say which logins have a code, so ⌘3 is
        // offered on every row and checked here, before any confirm.
        if action == PickerAction::FillCode && !secret.has_totp {
            return FillOutcome::Refused(format!(
                "{} has no one-time code. Nothing was filled.",
                item.name
            ));
        }

        // When the index had no match types, check the real ones now.
        let mut matched = item.matched;
        if matched && self.login(&id).is_some_and(|l| !l.match_types_known) {
            if let Some(uris) = &secret.uris {
                let mut real = self.login(&id).cloned().expect("checked above");
                real.uris = uris.clone();
                real.match_types_known = true;
                matched = matching::login_matches(&ctx.url, &real).is_some();
            }
        }

        // MATCH-030, CTX-013, NATIVE-010/030: explicit confirms naming the
        // site or app.
        let host = ctx.display_name();
        if !matched && !picker.confirm(&format!("This login isn't saved for {host}. Fill anyway?"))
        {
            return FillOutcome::Cancelled;
        }
        if ctx.single_source && !picker.confirm(&single_source_question(&host)) {
            return FillOutcome::Cancelled;
        }

        p.return_to(&ctx.app);
        p.sleep(self.settings.focus_settle());
        sw.lap("back to the browser");
        let out = match action {
            PickerAction::FillCode => self.fill_code(p, vault, &ctx, &id),
            _ => self.fill_login(p, vault, &ctx, &id, secret),
        };
        sw.lap("typing");
        out
    }

    /// The app in front and its focused field. A browser that just started
    /// shows its pages to Accessibility only after the first question, so a
    /// field that isn't there yet gets a moment to appear. Without
    /// `needs_field`, any element of the page will do.
    fn read_focus(
        &self,
        p: &dyn Platform,
        needs_field: bool,
    ) -> (Option<AppId>, Option<FocusedElement>) {
        let start = p.now();
        loop {
            let app = p.frontmost_app();
            let focus = p.focused_element();
            let waited = p.now().duration_since(start);
            let in_browser = self.is_browser(app.as_ref());
            let field_found = focus.as_ref().is_some_and(|f| {
                f.in_web_content && (!needs_field || f.kind != FieldKind::Other || f.dropdown)
            });
            if !in_browser || field_found || waited >= FIELD_WAIT {
                if in_browser && !waited.is_zero() {
                    info!(
                        "waited {} ms for the page's field, found: {field_found}",
                        waited.as_millis()
                    );
                }
                return (app, focus);
            }
            p.sleep(FIELD_RETRY);
        }
    }

    fn is_browser(&self, app: Option<&AppId>) -> bool {
        app.is_some_and(|a| {
            matches!(
                context::target_for(&a.bundle_id, &self.settings),
                Some(Target::Browser(_))
            )
        })
    }

    fn picker_request(&self, ctx: &PageContext) -> PickerRequest {
        let all = self.index.as_deref().unwrap_or(&[]);
        let matches = matching::rank(&ctx.url, all, &self.recent);
        let to_item = |l: &LoginMeta, matched: bool| PickerItem {
            id: l.id.clone(),
            name: l.name.clone(),
            username: l.username.clone(),
            matched,
            has_totp: l.has_totp,
        };
        let mut notes = Vec::new();
        let place = ctx.display_name();
        if ctx.not_encrypted {
            notes.push("Not encrypted".to_string());
        }
        notes.extend(source_notes(
            ctx.single_source,
            ctx.automation_denied,
            ctx.target.name(),
        ));
        // NATIVE-010: in an app with no `macapp://` login, offer logins for
        // the app's own web domains first (each still needs a confirm).
        let suggested: Vec<&LoginMeta> = if matches.is_empty() {
            let mut seen = std::collections::HashSet::new();
            ctx.app_domains()
                .iter()
                .filter_map(|d| crate::page::PageUrl::parse(&format!("https://{d}/")).ok())
                .flat_map(|u| matching::rank(&u, all, &self.recent))
                .filter(|m| seen.insert(m.id.clone()))
                .filter_map(|m| all.iter().find(|l| l.id == m.id))
                .collect()
        } else {
            Vec::new()
        };
        let items: Vec<PickerItem> = if !suggested.is_empty() {
            notes.push(format!(
                "No login is saved for {place}. Logins for {}:",
                ctx.app_domains().join(", ")
            ));
            suggested.into_iter().map(|l| to_item(l, false)).collect()
        } else if matches.is_empty() {
            notes.push(format!("No login is saved for {place}. Search all logins:"));
            let mut v: Vec<PickerItem> = all.iter().map(|l| to_item(l, false)).collect();
            v.sort_by_key(|a| a.name.to_lowercase());
            v
        } else {
            matches
                .iter()
                .filter_map(|m| all.iter().find(|l| l.id == m.id))
                .map(|l| to_item(l, true))
                .collect()
        };
        let preselect = (!matches.is_empty()).then_some(0);
        let listed: std::collections::HashSet<&str> = items.iter().map(|i| i.id.as_str()).collect();
        let mut others: Vec<PickerItem> = all
            .iter()
            .filter(|l| !listed.contains(l.id.as_str()))
            .map(|l| to_item(l, false))
            .collect();
        others.sort_by_key(|a| a.name.to_lowercase());
        PickerRequest {
            host: place,
            items,
            preselect,
            notes,
            others,
        }
    }

    /// Types username and/or password according to the field plan.
    fn fill_login(
        &mut self,
        p: &dyn Platform,
        vault: &dyn Vault,
        ctx: &PageContext,
        id: &str,
        secret: LoginSecret,
    ) -> FillOutcome {
        let mut guard = FocusGuard::new(ctx);
        if let Err(r) = guard.check(p) {
            return FillOutcome::Stopped(r.message().into());
        }
        let base = ctx.url.base_domain();
        let has_totp = secret.has_totp || self.login(id).is_some_and(|l| l.has_totp);

        let mut typed_user = false;
        if ctx.focus.kind == FieldKind::Text {
            let Some(user) = secret.username.as_ref() else {
                return FillOutcome::Failed(
                    "That login has no username. Click into the password field instead.".into(),
                );
            };
            if let Err(r) = type_guarded(p, &guard, user, &self.settings) {
                return FillOutcome::Stopped(r.message().into());
            }
            typed_user = true;
            if let Err(r) = guard.check(p) {
                return FillOutcome::Stopped(r.message().into());
            }
            p.press_tab();
            p.sleep(Duration::from_millis(60));
            match guard.advance_to_password(p) {
                Ok(()) => {}
                Err(StopReason::NextFieldNotPassword) => {
                    self.remember(p, id, &base, true, has_totp);
                    p.notify(StopReason::NextFieldNotPassword.message());
                    return FillOutcome::UsernameOnly { id: id.to_string() };
                }
                Err(r) => return FillOutcome::Stopped(r.message().into()),
            }
        }

        let Some(pass) = secret.password.as_ref() else {
            return FillOutcome::Failed("That login has no password.".into());
        };
        if let Err(r) = type_guarded(p, &guard, pass, &self.settings) {
            return FillOutcome::Stopped(r.message().into());
        }
        drop(secret);

        let submitted = if self.settings.auto_submit(&ctx.url) && guard.check(p).is_ok() {
            p.press_return();
            true
        } else {
            false
        };

        self.remember(p, id, &base, false, has_totp);
        if has_totp && self.settings.copy_totp_after_fill {
            if let Ok(code) = self.code_with_margin(p, vault, id) {
                p.set_clipboard_concealed(&code, TOTP_CLEAR);
                p.notify("Your one-time code is on the clipboard for 30 seconds.");
            }
        }
        FillOutcome::Filled {
            id: id.to_string(),
            username: typed_user,
            password: true,
            submitted,
        }
    }

    fn code_with_margin(
        &self,
        p: &dyn Platform,
        vault: &dyn Vault,
        id: &str,
    ) -> Result<Zeroizing<String>, VaultError> {
        let wait = totp::wait_before_code(p.unix_time());
        if !wait.is_zero() {
            p.sleep(wait);
        }
        vault.totp(id)
    }

    fn fill_code(
        &mut self,
        p: &dyn Platform,
        vault: &dyn Vault,
        ctx: &PageContext,
        id: &str,
    ) -> FillOutcome {
        let guard = FocusGuard::new(ctx);
        let code = match self.code_with_margin(p, vault, id) {
            Ok(c) => c,
            Err(e) => return FillOutcome::Failed(e.to_string()),
        };
        if let Err(r) = type_guarded(p, &guard, &code, &self.settings) {
            return FillOutcome::Stopped(r.message().into());
        }
        FillOutcome::CodeFilled { id: id.to_string() }
    }

    fn remember(
        &mut self,
        p: &dyn Platform,
        id: &str,
        base: &str,
        password_pending: bool,
        has_totp: bool,
    ) {
        self.recent.touch(id);
        self.last_fill = Some(LastFill {
            id: id.to_string(),
            base_domain: base.to_string(),
            at: p.now(),
            password_pending,
            has_totp,
        });
    }
}

/// Picker notes about a site that only one source could read (CTX-013).
fn source_notes(single_source: bool, automation_denied: bool, browser: &str) -> Vec<String> {
    let mut notes = Vec::new();
    if single_source {
        notes.push("Site not confirmed".to_string());
    }
    if automation_denied {
        notes.push(format!(
            "Automation for {browser} is off (System Settings > Privacy & Security > Automation)"
        ));
    }
    notes
}

fn single_source_question(host: &str) -> String {
    format!("The site couldn't be confirmed from the page itself. Fill for {host} anyway?")
}

fn outcome_kind(o: &FillOutcome) -> &'static str {
    match o {
        FillOutcome::Filled { .. } => "filled",
        FillOutcome::UsernameOnly { .. } => "username-only",
        FillOutcome::CodeFilled { .. } => "code-filled",
        FillOutcome::Copied { .. } => "copied",
        FillOutcome::Card { .. } => "card",
        FillOutcome::Cancelled => "cancelled",
        FillOutcome::Refused(_) => "refused",
        FillOutcome::Stopped(_) => "stopped",
        FillOutcome::Failed(_) => "failed",
    }
}

/// Logs how long each step of a fill took (`wardenfill fill --timing`).
struct Stopwatch(Instant);

impl Stopwatch {
    fn start() -> Self {
        Self(Instant::now())
    }

    fn lap(&mut self, step: &str) {
        info!(target: TIMING, "{:>6} ms  {step}", self.0.elapsed().as_millis());
        self.0 = Instant::now();
    }
}

/// Log target of the step timings.
pub const TIMING: &str = "wardenfill::timing";
