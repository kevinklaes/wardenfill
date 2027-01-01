//! Reference TOTP (RFC 6238, SHA-1, 6 digits, 30 s) to check codes the
//! vault client produces.

use hmac::{Hmac, KeyInit, Mac};

fn base32_decode(s: &str) -> Vec<u8> {
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut bits: u64 = 0;
    let mut n = 0;
    let mut out = Vec::new();
    for c in s.bytes().filter(|c| *c != b'=' && !c.is_ascii_whitespace()) {
        let v = alphabet
            .iter()
            .position(|a| *a == c.to_ascii_uppercase())
            .expect("base32") as u64;
        bits = (bits << 5) | v;
        n += 5;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
            bits &= (1 << n) - 1;
        }
    }
    out
}

pub fn code(secret_b32: &str, unix_time: u64) -> String {
    let key = base32_decode(secret_b32);
    let counter = (unix_time / 30).to_be_bytes();
    let mut m = <Hmac<sha1::Sha1> as KeyInit>::new_from_slice(&key).expect("key");
    m.update(&counter);
    let h = m.finalize().into_bytes();
    let off = (h[19] & 0xf) as usize;
    let bin = u32::from_be_bytes([h[off] & 0x7f, h[off + 1], h[off + 2], h[off + 3]]);
    format!("{:06}", bin % 1_000_000)
}

#[cfg(test)]
mod tests {
    #[test]
    fn rfc6238_vector() {
        // RFC 6238 SHA-1 secret "12345678901234567890", T=59 → 94287082 (8 digits).
        let c = super::code("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ", 59);
        assert_eq!(c, "287082");
    }
}
