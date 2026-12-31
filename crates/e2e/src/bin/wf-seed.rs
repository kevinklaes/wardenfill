//! Seeds a Vaultwarden server with the standard fixture account.
//!
//! Usage: wf-seed <server-url> [email] [password]
//! Prints the account email and the fixture item ids as JSON.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let server = args
        .get(1)
        .cloned()
        .unwrap_or_else(|| "http://localhost:8080".into());
    let email = args
        .get(2)
        .cloned()
        .unwrap_or_else(wardenfill_e2e::fixtures::unique_email);
    let password = args
        .get(3)
        .cloned()
        .unwrap_or_else(|| wardenfill_e2e::fixtures::PASSWORD.into());
    if let Err(e) = wardenfill_e2e::seed::wait_alive(&server, std::time::Duration::from_secs(60)) {
        eprintln!("{e}");
        std::process::exit(1);
    }
    match wardenfill_e2e::fixtures::seed_standard(&server, &email, &password) {
        Ok(f) => println!("{}", serde_json::json!({ "email": email, "items": f.ids })),
        Err(e) => {
            eprintln!("seeding failed: {e}");
            std::process::exit(1);
        }
    }
}
