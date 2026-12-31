//! wardenfill: fill logins from a self-hosted Bitwarden/Vaultwarden vault
//! into Mac browsers and apps with a hotkey.
//!
//! Commands:
//!   wardenfill [run]             menu bar app with the global hotkey
//!   wardenfill fill [--delay N] [--timing]  one fill from the terminal
//!                                (switch to the browser field within N
//!                                seconds, default 5; --timing prints how
//!                                long each step took)
//!   wardenfill fill --card PART  the same as "Fill a card field" in the menu:
//!                                the focused field is for this part of a card
//!                                (number, name, expiry, expiry-month,
//!                                expiry-year or security-code)
//!   wardenfill save [--delay N]  the same as "Save a login..." in the menu:
//!                                asks for a username and a password for the
//!                                page in front, and saves them in the vault
//!   wardenfill probe [--delay N] print what Accessibility and AppleScript
//!                                report for the focused field (no vault)
//!   wardenfill type-test [--delay N] [TEXT]  type TEXT into the focused
//!                                field and report the speed (no vault)
//!   wardenfill allow BUNDLE_ID   allow filling into an installed browser or
//!                                app now (otherwise asked on its first fill)
//!   wardenfill touchid           unlock the vault with Touch ID from now on
//!                                (asks for the master password once)
//!   wardenfill hotkey-check OLD NEW  switch the fill hotkey from OLD to NEW
//!                                and press both to see which one works
//!   wardenfill login-item [status|on|off]  start at login (from wardenfill.app)
//!   wardenfill input-source [list|select ID]  show or switch the keyboard
//!                                layout (for the keyboard-layout checks)
//!   wardenfill click-frame-field click the first field inside a frame of
//!                                the front browser window (for the checks)
//!   wardenfill doctor            check the vault client and permissions
//!   wardenfill settings-path     print where settings are stored

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod card_parts;
mod config;
mod logger;
#[cfg(target_os = "macos")]
mod mac;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod save_parts;

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn delay_arg(args: &[String], default: u64) -> u64 {
    args.iter()
        .position(|a| a == "--delay")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

fn usage() -> String {
    include_str!("main.rs")
        .lines()
        .take_while(|l| l.starts_with("//!"))
        .map(|l| l.trim_start_matches("//!").strip_prefix(' ').unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

fn main() {
    logger::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("run");
    let code = match cmd {
        "settings-path" => {
            println!("{}", config::settings_path().display());
            0
        }
        "doctor" => doctor(),
        "touchid" => touchid(),
        "help" | "--help" | "-h" => {
            println!("{}", usage());
            0
        }
        #[cfg(target_os = "macos")]
        "run" => mac::app::run(),
        #[cfg(target_os = "macos")]
        "fill" => {
            if args.iter().any(|a| a == "--timing") {
                logger::timing_only();
            }
            match card_parts::card_arg(&args) {
                Ok(card) => mac::cli::fill(delay_arg(&args, 5), card),
                Err(e) => {
                    eprintln!("{e}");
                    2
                }
            }
        }
        #[cfg(target_os = "macos")]
        "save" => mac::cli::save(delay_arg(&args, 5)),
        #[cfg(target_os = "macos")]
        "allow" => match args.get(1) {
            Some(id) => mac::cli::allow(id),
            None => {
                eprintln!("usage: wardenfill allow BUNDLE_ID (for example com.kagi.kagimacOS)");
                2
            }
        },
        #[cfg(target_os = "macos")]
        "login-item" => mac::login_item::cli(&args[1..]),
        #[cfg(target_os = "macos")]
        "input-source" => mac::cli::input_source(&args[1..]),
        #[cfg(target_os = "macos")]
        "click-frame-field" => mac::cli::click_frame_field(delay_arg(&args, 0)),
        #[cfg(target_os = "macos")]
        "hotkey-check" => mac::cli::hotkey_check(&args[1..]),
        #[cfg(target_os = "macos")]
        "probe" => mac::cli::probe(delay_arg(&args, 5)),
        #[cfg(target_os = "macos")]
        "type-test" => {
            let mut rest = args.iter().skip(1);
            let mut text = None;
            while let Some(a) = rest.next() {
                if a == "--delay" {
                    rest.next();
                } else {
                    text = Some(a.clone());
                }
            }
            mac::cli::type_test(delay_arg(&args, 5), text)
        }
        #[cfg(not(target_os = "macos"))]
        "run" | "fill" | "save" | "probe" | "type-test" | "allow" | "hotkey-check"
        | "login-item" | "input-source" | "click-frame-field" => {
            eprintln!("wardenfill's {cmd} command runs on macOS only.");
            2
        }
        other => {
            eprintln!("unknown command {other:?}\n\n{}", usage());
            2
        }
    };
    std::process::exit(code);
}

/// Checks the vault client and, on macOS, the permissions.
fn doctor() -> i32 {
    use wardenfill_core::vault::{Vault, VaultStatus};
    let settings = config::load_settings();
    let vault = config::vault(&settings);
    let mut ok = true;
    println!("Settings: {}", config::settings_path().display());
    println!("Vault client: {}", vault.resolved_program().display());
    match vault.check_version() {
        Ok(v) => println!("  version: {v} (tested)"),
        Err(e) => {
            ok = false;
            println!("  problem: {e}");
        }
    }
    match vault.status() {
        Ok(VaultStatus::Unlocked) => match vault.list() {
            Ok(l) => println!("  vault: unlocked, {} logins", l.len()),
            Err(e) => {
                ok = false;
                println!("  vault: unlocked, but listing failed: {e}");
            }
        },
        Ok(VaultStatus::Locked) => {
            println!(
                "  vault: locked (unlock with `{} unlock`)",
                vault.resolved_program().display()
            )
        }
        Err(e) => {
            ok = false;
            println!("  vault: {e}");
        }
    }
    match vault.touch_id() {
        Ok(t) => println!("  Touch ID unlock: {}", t.describe()),
        Err(e) => println!("  Touch ID unlock: couldn't check ({e})"),
    }
    #[cfg(target_os = "macos")]
    {
        ok &= mac::cli::doctor_permissions();
    }
    if ok {
        println!("All checks passed.");
        0
    } else {
        1
    }
}

/// `wardenfill touchid`: turns on Touch ID unlock in the vault client.
fn touchid() -> i32 {
    let settings = config::load_settings();
    let vault = config::vault(&settings);
    println!("Setting up Touch ID unlock. If the vault is locked, bwx asks for your master password once.");
    match wardenfill_core::touchid::setup(&vault) {
        Ok(done) => {
            for step in &done {
                println!("- {}", step.describe());
            }
            println!("From now on, unlocking the vault (from the menu or the fill hotkey) asks for Touch ID. bwx still asks for the master password after you change your enrolled fingerprints or log in again.");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
