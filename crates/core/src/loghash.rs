//! Hosts in logs are hashed, so logs never hold the sites someone visits
//! (spec VAULT-012).

use sha2::{Digest, Sha256};

pub fn host(host: &str) -> String {
    let d = Sha256::digest(host.as_bytes());
    d[..4].iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // From `printf %s <host> | shasum -a 256`, so that a new sha2 can't change
    // what stands in older logs.
    #[test]
    fn a_host_keeps_its_hash() {
        assert_eq!(host("login.example.com"), "0c6ca083");
        assert_eq!(host("accounts.example.co.uk"), "b2954434");
    }
}
