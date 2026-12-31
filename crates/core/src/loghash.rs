//! Hosts in logs are hashed, so logs never hold the sites someone visits
//! (spec VAULT-012).

use sha2::{Digest, Sha256};

pub fn host(host: &str) -> String {
    let d = Sha256::digest(host.as_bytes());
    d[..4].iter().map(|b| format!("{b:02x}")).collect()
}
