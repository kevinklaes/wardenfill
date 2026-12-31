//! What "Save a login..." in the menu and `wardenfill save` need besides the
//! window: the counter that a lock raises, and the answers for the Mac checks.

use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use wardenfill_core::save::{
    Closed, PasswordWay, SaveAnswer, SaveChoice, SaveConfirm, SaveInput, SaveRequest, SaveTarget,
    SaveUi,
};
use wardenfill_core::save_model::{Key, QuestionModel, SaveModel};

/// Counts locks, sleeps, screen locks and user switches. Nothing resets it: a
/// run compares it with its value from the moment the user asked to save, so
/// that one before the run starts counts too.
#[derive(Clone, Default)]
pub struct Interrupts(Arc<AtomicU64>);

impl Interrupts {
    /// To call before anything else is done about the lock or sleep.
    pub fn add(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }

    pub fn count(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }

    /// Whether there was one since the counter had this value.
    pub fn since(&self, count: u64) -> impl Fn() -> bool + Send + Sync + 'static {
        let now = self.clone();
        move || now.count() != count
    }
}

/// Where the Mac checks may save without a person: this machine, and names
/// that exist only in tests.
fn is_test_host(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".wardenfill.test")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Answers for the Mac checks instead of the window (`WARDENFILL_TEST_SAVE`):
/// generates a password for this username and agrees to the confirm. On any
/// host but a test host it cancels.
pub struct TestSaveUi<F> {
    username: String,
    interrupted: F,
}

impl<F: Fn() -> bool> TestSaveUi<F> {
    pub fn new(username: String, interrupted: F) -> Self {
        Self {
            username,
            interrupted,
        }
    }
}

impl<F: Fn() -> bool> SaveUi for TestSaveUi<F> {
    fn form(&self, request: &SaveRequest, until: Instant) -> Result<SaveInput, Closed> {
        if !is_test_host(&request.host) {
            return Err(Closed::Cancelled);
        }
        let mut form = SaveModel::new(request.clone(), until);
        if let Some(why) = form.tick(Instant::now(), self.interrupted()) {
            return Err(why);
        }
        form.set_username(&self.username);
        // Where generating is refused, the form has no password and stays open.
        form.set_way(PasswordWay::Generate);
        form.key(Key::Return).unwrap_or(Err(Closed::Cancelled))
    }

    fn choose(&self, _choice: &SaveChoice, _until: Instant) -> Result<SaveTarget, Closed> {
        Err(Closed::Cancelled)
    }

    fn confirm(&self, confirm: &SaveConfirm, until: Instant) -> Result<SaveAnswer, Closed> {
        if !is_test_host(&confirm.host) {
            return Err(Closed::Cancelled);
        }
        let mut question = QuestionModel::confirm(confirm, until);
        if let Some(why) = question.tick(Instant::now(), self.interrupted()) {
            return Err(why);
        }
        // The button after Cancel.
        question
            .key(Key::Click(1))
            .unwrap_or(Err(Closed::Cancelled))
    }

    fn interrupted(&self) -> bool {
        (self.interrupted)()
    }
}

#[cfg(test)]
mod tests {
    use wardenfill_core::save::{Generate, NewPassword, SaveKind, CURRENT_PASSWORD_HINT};

    use super::*;

    const TEST_HOSTS: [&str; 5] = [
        "localhost",
        "127.0.0.1",
        "127.8.9.10",
        "::1",
        "shop.wardenfill.test",
    ];

    const OTHER_HOSTS: [&str; 13] = [
        "",
        "shop.example.com",
        "localhost.example.com",
        "notlocalhost",
        "shop.localhost",
        "wardenfill.test",
        "notwardenfill.test",
        "wardenfill.test.example.com",
        "shop.wardenfill.test.example.com",
        "127.0.0.1.example.com",
        "192.0.2.1",
        "0.0.0.0",
        "2001:db8::1",
    ];

    const NOT_EDITABLE: SaveKind = SaveKind::NotEditable {
        entry: String::new(),
        why: "",
    };

    fn until() -> Instant {
        Instant::now() + wardenfill_core::save::TIME_LIMIT
    }

    fn request(host: &str, generate: Generate) -> SaveRequest {
        SaveRequest {
            generate,
            ..SaveRequest::new(host.into(), Vec::new(), [], None)
        }
    }

    fn confirm(host: &str, kind: SaveKind) -> SaveConfirm {
        SaveConfirm {
            host: host.into(),
            username: Some("alice".into()),
            kind,
        }
    }

    fn update() -> SaveKind {
        SaveKind::Update {
            entry: "Shop".into(),
            had_password: true,
            generated: true,
        }
    }

    fn ui() -> TestSaveUi<fn() -> bool> {
        TestSaveUi::new("alice".into(), || false)
    }

    #[test]
    fn save_026_a_lock_between_the_click_and_the_start_counts() {
        let interrupts = Interrupts::default();
        // One before the click is over: the run can start.
        interrupts.add();
        let clicked = interrupts.count();
        assert!(!interrupts.since(clicked)());

        // The worker is still busy with something else, and the Mac locks.
        let observer = interrupts.clone();
        std::thread::spawn(move || observer.add()).join().unwrap();
        let interrupted = interrupts.since(clicked);
        assert!(interrupted());

        // It stays like that, and doesn't end a run that is asked for later.
        interrupts.add();
        assert!(interrupted());
        assert!(!interrupts.since(interrupts.count())());
    }

    #[test]
    fn the_test_answers_save_on_test_hosts_only() {
        let will_fill = Generate::Allowed { will_fill: true };
        for host in TEST_HOSTS {
            let input = ui().form(&request(host, will_fill), until()).unwrap();
            assert_eq!(input.username.as_deref(), Some("alice"), "{host}");
            assert!(
                matches!(input.password, NewPassword::Generate { .. }),
                "{host}"
            );
            for (kind, answer) in [
                (SaveKind::Site, SaveAnswer::Continue),
                (SaveKind::New, SaveAnswer::New),
                (update(), SaveAnswer::Update),
                (NOT_EDITABLE, SaveAnswer::New),
            ] {
                let got = ui().confirm(&confirm(host, kind), until());
                assert_eq!(got, Ok(answer), "{host}");
            }
        }
        for host in OTHER_HOSTS {
            let input = ui().form(&request(host, will_fill), until());
            assert_eq!(input, Err(Closed::Cancelled), "{host}");
            for kind in [SaveKind::Site, SaveKind::New, update(), NOT_EDITABLE] {
                let got = ui().confirm(&confirm(host, kind), until());
                assert_eq!(got, Err(Closed::Cancelled), "{host}");
            }
        }
    }

    #[test]
    fn the_test_answers_keep_the_rules_of_the_window() {
        // Generated where nothing is filled, but not for a current password.
        let only_saved = request("localhost", Generate::Allowed { will_fill: false });
        assert!(ui().form(&only_saved, until()).is_ok());
        let current = request("localhost", Generate::Refused(CURRENT_PASSWORD_HINT));
        assert_eq!(ui().form(&current, until()), Err(Closed::Cancelled));

        let new = confirm("localhost", SaveKind::New);
        let locked = TestSaveUi::new("alice".into(), || true);
        assert!(locked.interrupted());
        assert_eq!(locked.form(&only_saved, until()), Err(Closed::Interrupted));
        assert_eq!(locked.confirm(&new, until()), Err(Closed::Interrupted));

        let now = Instant::now();
        assert_eq!(ui().form(&only_saved, now), Err(Closed::TimedOut));
        assert_eq!(ui().confirm(&new, now), Err(Closed::TimedOut));
    }
}
