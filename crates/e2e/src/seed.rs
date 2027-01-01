//! Creates test accounts and items on a Vaultwarden server, doing the
//! client-side encryption a Bitwarden client would do. Reads items back from
//! the server as it has them, without a vault client in between.

use aes::cipher::{block_padding::Pkcs7, BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use hmac::{Hmac, KeyInit, Mac};
use rand::Rng;
use rsa::pkcs8::{EncodePrivateKey, EncodePublicKey};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const KDF_ITERATIONS: u32 = 600_000;

type Aes256CbcEnc = cbc::Encryptor<aes::Aes256>;
type Aes256CbcDec = cbc::Decryptor<aes::Aes256>;

/// A 64-byte symmetric key: 32 bytes encryption, 32 bytes MAC.
#[derive(Clone)]
pub struct SymKey {
    enc: [u8; 32],
    mac: [u8; 32],
}

impl SymKey {
    pub fn random() -> Self {
        let mut k = [0u8; 64];
        rand::rng().fill_bytes(&mut k);
        Self::from_bytes(&k)
    }

    fn from_bytes(b: &[u8; 64]) -> Self {
        let mut enc = [0u8; 32];
        let mut mac = [0u8; 32];
        enc.copy_from_slice(&b[..32]);
        mac.copy_from_slice(&b[32..]);
        Self { enc, mac }
    }

    fn bytes(&self) -> Vec<u8> {
        [self.enc.as_slice(), self.mac.as_slice()].concat()
    }

    /// Encrypts to a type-2 EncString (AES-256-CBC + HMAC-SHA256).
    pub fn encrypt(&self, plain: &[u8]) -> String {
        let mut iv = [0u8; 16];
        rand::rng().fill_bytes(&mut iv);
        let ct = Aes256CbcEnc::new(&self.enc.into(), &iv.into()).encrypt_padded_vec::<Pkcs7>(plain);
        let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(&self.mac).expect("hmac key");
        m.update(&iv);
        m.update(&ct);
        let mac = m.finalize().into_bytes();
        format!(
            "2.{}|{}|{}",
            B64.encode(iv),
            B64.encode(ct),
            B64.encode(mac)
        )
    }

    pub fn enc_str(&self, s: &str) -> String {
        self.encrypt(s.as_bytes())
    }

    /// Decrypts what `encrypt` makes. An error if it was made with another key.
    pub fn decrypt(&self, enc: &str) -> Result<Vec<u8>, String> {
        let parts: Vec<Vec<u8>> = enc
            .strip_prefix("2.")
            .ok_or("not a type-2 EncString")?
            .split('|')
            .map(|p| B64.decode(p).map_err(|e| e.to_string()))
            .collect::<Result<_, _>>()?;
        let [iv, ct, mac] = parts.as_slice() else {
            return Err("an EncString has three parts".into());
        };
        let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(&self.mac).expect("hmac key");
        m.update(iv);
        m.update(ct);
        m.verify_slice(mac).map_err(|_| "made with another key")?;
        Aes256CbcDec::new_from_slices(&self.enc, iv)
            .map_err(|e| e.to_string())?
            .decrypt_padded_vec::<Pkcs7>(ct)
            .map_err(|e| e.to_string())
    }

    pub fn dec_str(&self, enc: &str) -> Result<String, String> {
        String::from_utf8(self.decrypt(enc)?).map_err(|e| e.to_string())
    }
}

fn master_key(email: &str, password: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(
        password.as_bytes(),
        email.trim().to_lowercase().as_bytes(),
        KDF_ITERATIONS,
        &mut out,
    );
    out
}

fn master_password_hash(mk: &[u8; 32], password: &str) -> String {
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(mk, password.as_bytes(), 1, &mut out);
    B64.encode(out)
}

fn stretch(mk: &[u8; 32]) -> SymKey {
    let hk = hkdf::Hkdf::<Sha256>::from_prk(mk).expect("prk length");
    let mut enc = [0u8; 32];
    let mut mac = [0u8; 32];
    hk.expand(b"enc", &mut enc).expect("expand");
    hk.expand(b"mac", &mut mac).expect("expand");
    SymKey { enc, mac }
}

/// A logged-in test account.
pub struct Account {
    pub server: String,
    pub email: String,
    pub password: String,
    user_key: SymKey,
    token: String,
}

#[derive(Debug, Clone)]
pub struct NewLogin<'a> {
    pub name: &'a str,
    pub username: Option<&'a str>,
    pub password: Option<&'a str>,
    pub totp: Option<&'a str>,
    pub notes: Option<&'a str>,
    pub uris: &'a [(&'a str, Option<u8>)],
}

/// What a login can have besides the parts in `NewLogin`. The default is none
/// of it.
#[derive(Debug, Clone, Copy, Default)]
pub struct LoginExtras<'a> {
    pub fields: &'a [NewField<'a>],
    /// ID of a folder (`Account::add_folder`).
    pub folder: Option<&'a str>,
    pub favorite: bool,
    /// Old passwords, the newest first: when it was last used, and the password.
    pub history: &'a [(&'a str, &'a str)],
    /// The item is encrypted with a key of its own.
    pub own_key: bool,
    pub passkey: bool,
    /// The item asks for the master password again.
    pub asks_password: bool,
    /// The item's own "autofill on page load" is on.
    pub autofill_on_page_load: bool,
    /// What Bitwarden's apps add by themselves: a checksum of each address,
    /// and when the password was changed.
    pub app_details: bool,
}

/// A custom field. Type and linked ID as the Bitwarden API numbers them.
#[derive(Debug, Clone, Copy)]
pub struct NewField<'a> {
    pub name: &'a str,
    /// A linked field has none.
    pub value: Option<&'a str>,
    pub ty: u8,
    /// The part of the item that a linked field shows.
    pub linked_id: Option<u16>,
}

/// A login as a Bitwarden client would send it.
fn login_body(user_key: &SymKey, l: &NewLogin<'_>, x: &LoginExtras<'_>) -> Value {
    let own_key = x.own_key.then(SymKey::random);
    let k = own_key.as_ref().unwrap_or(user_key);
    let uris: Vec<Value> = l
        .uris
        .iter()
        .map(|(u, m)| {
            let mut uri = json!({ "uri": k.enc_str(u), "match": m });
            if x.app_details {
                uri["uriChecksum"] = json!(k.enc_str(&B64.encode(Sha256::digest(u))));
            }
            uri
        })
        .collect();
    let mut login = json!({
        "username": l.username.map(|s| k.enc_str(s)),
        "password": l.password.map(|s| k.enc_str(s)),
        "totp": l.totp.map(|s| k.enc_str(s)),
        "uris": uris,
    });
    if x.app_details {
        login["passwordRevisionDate"] = json!("2026-02-03T04:05:06.000000Z");
    }
    if x.autofill_on_page_load {
        login["autofillOnPageLoad"] = json!(true);
    }
    if x.passkey {
        login["fido2Credentials"] = json!([passkey(k)]);
    }
    let fields: Vec<Value> = x
        .fields
        .iter()
        .map(|f| {
            json!({
                "type": f.ty,
                "name": k.enc_str(f.name),
                "value": f.value.map(|v| k.enc_str(v)),
                "linkedId": f.linked_id,
            })
        })
        .collect();
    let history: Vec<Value> = x
        .history
        .iter()
        .map(|(date, password)| json!({ "lastUsedDate": date, "password": k.enc_str(password) }))
        .collect();
    json!({
        "type": 1,
        "key": own_key.as_ref().map(|own| user_key.encrypt(&own.bytes())),
        "name": k.enc_str(l.name),
        "notes": l.notes.map(|n| k.enc_str(n)),
        "favorite": x.favorite,
        "folderId": x.folder,
        "organizationId": null,
        "reprompt": u8::from(x.asks_password),
        "fields": (!fields.is_empty()).then_some(fields),
        "passwordHistory": (!history.is_empty()).then_some(history),
        "login": login,
    })
}

/// An invented passkey. Nothing can sign in with it.
fn passkey(k: &SymKey) -> Value {
    json!({
        "credentialId": k.enc_str("00000000-0000-4000-8000-000000000001"),
        "keyType": k.enc_str("public-key"),
        "keyAlgorithm": k.enc_str("ECDSA"),
        "keyCurve": k.enc_str("P-256"),
        "keyValue": k.enc_str("wfsecret-passkey"),
        "rpId": k.enc_str("passkey.example.com"),
        "rpName": k.enc_str("Passkey example"),
        "userHandle": k.enc_str("d2YtdXNlcg"),
        "userName": k.enc_str("passkey-user"),
        "userDisplayName": k.enc_str("Passkey User"),
        "counter": k.enc_str("0"),
        "discoverable": k.enc_str("true"),
        "creationDate": "2026-01-02T03:04:05.000000Z",
    })
}

/// Where two items from the server differ, as sorted JSON paths. Null, a
/// missing key and an empty list are the same: they all say "none".
pub fn changed_paths(before: &Value, after: &Value) -> Vec<String> {
    fn none(v: &Value) -> bool {
        v.is_null() || v.as_array().is_some_and(Vec::is_empty)
    }
    fn walk(path: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                for (key, value) in x {
                    let other = y.get(key).unwrap_or(&Value::Null);
                    walk(&format!("{path}/{key}"), value, other, out);
                }
                for (key, value) in y.iter().filter(|(key, _)| !x.contains_key(*key)) {
                    walk(&format!("{path}/{key}"), &Value::Null, value, out);
                }
            }
            (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
                for (i, (value, other)) in x.iter().zip(y).enumerate() {
                    walk(&format!("{path}/{i}"), value, other, out);
                }
            }
            _ if a == b || (none(a) && none(b)) => {}
            _ => out.push(path.to_string()),
        }
    }
    let mut out = Vec::new();
    walk("", before, after, &mut out);
    out.sort();
    out
}

/// The paths of all encrypted texts in an item, without its key.
fn encrypted_paths(item: &Value) -> Vec<String> {
    fn walk(path: &str, v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(map) => {
                for (key, value) in map {
                    walk(&format!("{path}/{key}"), value, out);
                }
            }
            Value::Array(list) => {
                for (i, value) in list.iter().enumerate() {
                    walk(&format!("{path}/{i}"), value, out);
                }
            }
            Value::String(s) if s.starts_with("2.") && path != "/key" => out.push(path.into()),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk("", item, &mut out);
    out.sort();
    out
}

/// The key that an item is encrypted with: its own one or the account's.
fn item_key(user_key: &SymKey, item: &Value) -> Result<SymKey, String> {
    let Some(own) = item["key"].as_str() else {
        return Ok(user_key.clone());
    };
    let bytes: [u8; 64] = user_key
        .decrypt(own)?
        .try_into()
        .map_err(|_| "a key has 64 bytes")?;
    Ok(SymKey::from_bytes(&bytes))
}

fn read_text(user_key: &SymKey, item: &Value, path: &str) -> Result<Option<String>, String> {
    match item.pointer(path) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => item_key(user_key, item)?.dec_str(s).map(Some),
        Some(other) => Err(format!("{path} isn't a text: {other}")),
    }
}

#[derive(Debug, Clone)]
pub struct NewCard<'a> {
    pub name: &'a str,
    pub cardholder: Option<&'a str>,
    pub brand: Option<&'a str>,
    pub number: Option<&'a str>,
    pub exp_month: Option<&'a str>,
    pub exp_year: Option<&'a str>,
    pub code: Option<&'a str>,
    /// Custom fields: name, value and type as the Bitwarden API numbers it.
    pub fields: &'a [(&'a str, &'a str, u8)],
}

/// Whether a log record is from the HTTP client of this harness, which logs the
/// raw bytes of every request and answer. wardenfill has no HTTP client, so a
/// test that searches wardenfill's log leaves these records out.
pub fn is_harness_http(r: &log::Record) -> bool {
    let from = r.target().split("::").next();
    matches!(from, Some("ureq" | "ureq_proto"))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .http_status_as_error(false)
        .proxy(None)
        .build()
        .into()
}

/// The server's answer as text. An HTTP error keeps the status and the answer.
fn text(result: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<String, String> {
    let mut response = result.map_err(|e| e.to_string())?;
    let status = response.status();
    let body = response.body_mut().read_to_string();
    if status.is_client_error() || status.is_server_error() {
        return Err(format!(
            "HTTP {}: {}",
            status.as_u16(),
            body.unwrap_or_default()
        ));
    }
    body.map_err(|e| e.to_string())
}

fn answer(result: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Value, String> {
    serde_json::from_str(&text(result)?).map_err(|e| e.to_string())
}

/// Waits until the server answers `/alive`.
pub fn wait_alive(server: &str, timeout: std::time::Duration) -> Result<(), String> {
    let start = std::time::Instant::now();
    loop {
        if text(agent().get(&format!("{server}/alive")).call()).is_ok() {
            return Ok(());
        }
        if start.elapsed() > timeout {
            return Err(format!("{server} did not come up"));
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

impl Account {
    /// Registers a new account and logs in.
    pub fn register(server: &str, email: &str, password: &str) -> Result<Self, String> {
        let server = server.trim_end_matches('/').to_string();
        let mk = master_key(email, password);
        let hash = master_password_hash(&mk, password);
        let user_key = SymKey::random();
        let protected_key = stretch(&mk).encrypt(&user_key.bytes());

        let priv_key = rsa::PrivateKey::new(&mut rand::rng(), 2048).map_err(|e| e.to_string())?;
        let pub_der = priv_key
            .to_public_key()
            .to_public_key_der()
            .map_err(|e| e.to_string())?;
        let priv_der = priv_key.to_pkcs8_der().map_err(|e| e.to_string())?;

        // Current servers: get a verification token (returned directly when the
        // server has no mail configured), then finish the registration.
        let token: String = text(
            agent()
                .post(&format!(
                    "{server}/identity/accounts/register/send-verification-email"
                ))
                .send_json(
                    json!({ "email": email, "name": "Test User", "receiveMarketingEmails": false }),
                ),
        )?;
        let token = token.trim().trim_matches('"').to_string();

        let body = json!({
            "email": email,
            "emailVerificationToken": token,
            "masterPasswordHash": hash,
            "masterPasswordHint": null,
            "userSymmetricKey": protected_key,
            "userAsymmetricKeys": {
                "publicKey": B64.encode(pub_der.as_bytes()),
                "encryptedPrivateKey": user_key.encrypt(priv_der.as_bytes()),
            },
            "kdf": 0,
            "kdfIterations": KDF_ITERATIONS,
        });
        text(
            agent()
                .post(&format!("{server}/identity/accounts/register/finish"))
                .send_json(body),
        )?;

        let token = login_token(&server, email, &hash)?;
        Ok(Self {
            server,
            email: email.into(),
            password: password.into(),
            user_key,
            token,
        })
    }

    /// Creates a login item. Returns its id.
    pub fn add_login(&self, l: &NewLogin<'_>) -> Result<String, String> {
        self.add_login_with(l, &LoginExtras::default())
    }

    /// Creates a login item with more in it. Returns its id.
    pub fn add_login_with(
        &self,
        l: &NewLogin<'_>,
        extras: &LoginExtras<'_>,
    ) -> Result<String, String> {
        self.create("ciphers", login_body(&self.user_key, l, extras))
    }

    /// Creates a folder. Returns its id.
    pub fn add_folder(&self, name: &str) -> Result<String, String> {
        self.create("folders", json!({ "name": self.user_key.enc_str(name) }))
    }

    fn create(&self, what: &str, body: Value) -> Result<String, String> {
        let v: Value = answer(
            agent()
                .post(&format!("{}/api/{what}", self.server))
                .header("Authorization", &format!("Bearer {}", self.token))
                .send_json(body),
        )?;
        v.get("id")
            .or_else(|| v.get("Id"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| format!("no id in response: {v}"))
    }

    /// Replaces everything in a login, as another client of the account would.
    pub fn replace_login(
        &self,
        id: &str,
        l: &NewLogin<'_>,
        extras: &LoginExtras<'_>,
    ) -> Result<(), String> {
        text(
            agent()
                .put(&format!("{}/api/ciphers/{id}", self.server))
                .header("Authorization", &format!("Bearer {}", self.token))
                .send_json(login_body(&self.user_key, l, extras)),
        )?;
        Ok(())
    }

    fn get_text(&self, path: &str) -> Result<String, String> {
        text(
            agent()
                .get(&format!("{}/api/{path}", self.server))
                .header("Authorization", &format!("Bearer {}", self.token))
                .call(),
        )
    }

    fn get(&self, path: &str) -> Result<Value, String> {
        serde_json::from_str(&self.get_text(path)?).map_err(|e| e.to_string())
    }

    /// An item exactly as the server sends it, to compare byte for byte.
    pub fn raw_item(&self, id: &str) -> Result<String, String> {
        self.get_text(&format!("ciphers/{id}"))
    }

    /// An item as the server has it, still encrypted.
    pub fn item(&self, id: &str) -> Result<Value, String> {
        self.get(&format!("ciphers/{id}"))
    }

    /// Every item of the account as the server has it, still encrypted.
    pub fn items(&self) -> Result<Vec<Value>, String> {
        match self.get("ciphers")?["data"].take() {
            Value::Array(items) => Ok(items),
            other => Err(format!("not a list of items: {other}")),
        }
    }

    /// The text at a JSON path such as `/login/password` of an item from the
    /// server. `None` if there is none, an error if nobody can read it.
    pub fn read(&self, item: &Value, path: &str) -> Result<Option<String>, String> {
        read_text(&self.user_key, item, path)
    }

    /// The JSON paths of an item's texts that nobody can decrypt any more.
    pub fn unreadable(&self, item: &Value) -> Vec<String> {
        encrypted_paths(item)
            .into_iter()
            .filter(|path| self.read(item, path).is_err())
            .collect()
    }

    /// Creates a card item. Returns its id.
    pub fn add_card(&self, c: &NewCard<'_>) -> Result<String, String> {
        let k = &self.user_key;
        let enc = |v: Option<&str>| v.map(|s| k.enc_str(s));
        let fields: Vec<Value> = c
            .fields
            .iter()
            .map(|(name, value, ty)| {
                json!({
                    "type": ty,
                    "name": k.enc_str(name),
                    "value": k.enc_str(value),
                    "linkedId": null,
                })
            })
            .collect();
        let body = json!({
            "type": 3,
            "name": k.enc_str(c.name),
            "notes": null,
            "favorite": false,
            "folderId": null,
            "organizationId": null,
            "fields": fields,
            "card": {
                "cardholderName": enc(c.cardholder),
                "brand": enc(c.brand),
                "number": enc(c.number),
                "expMonth": enc(c.exp_month),
                "expYear": enc(c.exp_year),
                "code": enc(c.code),
            },
        });
        let v: Value = answer(
            agent()
                .post(&format!("{}/api/ciphers", self.server))
                .header("Authorization", &format!("Bearer {}", self.token))
                .send_json(body),
        )?;
        v.get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| format!("no id: {v}"))
    }

    /// Creates a secure note (to check non-login items are ignored).
    pub fn add_note(&self, name: &str, text: &str) -> Result<String, String> {
        let k = &self.user_key;
        let body = json!({
            "type": 2,
            "name": k.enc_str(name),
            "notes": k.enc_str(text),
            "favorite": false,
            "secureNote": { "type": 0 },
        });
        let v: Value = answer(
            agent()
                .post(&format!("{}/api/ciphers", self.server))
                .header("Authorization", &format!("Bearer {}", self.token))
                .send_json(body),
        )?;
        v.get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| format!("no id: {v}"))
    }
}

fn login_token(server: &str, email: &str, hash: &str) -> Result<String, String> {
    let device = format!("{:032x}", rand::random::<u128>());
    let device = format!(
        "{}-{}-{}-{}-{}",
        &device[0..8],
        &device[8..12],
        &device[12..16],
        &device[16..20],
        &device[20..32]
    );
    let v: Value = answer(
        agent()
            .post(&format!("{server}/identity/connect/token"))
            .header("Auth-Email", B64.encode(email))
            .header("Bitwarden-Client-Version", "2026.11.0")
            .header("Device-Type", "10")
            .send_form([
                ("grant_type", "password"),
                ("username", email),
                ("password", hash),
                ("scope", "api offline_access"),
                ("client_id", "web"),
                ("deviceType", "10"),
                ("deviceIdentifier", device.as_str()),
                ("deviceName", "wardenfill-seed"),
            ]),
    )?;
    v.get("access_token")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("no token: {v}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{FULL_FIELDS, FULL_HISTORY, FULL_LOGIN};
    use std::io::{Read, Write};

    /// What `text` makes of one answer from a server on this machine.
    fn answered_with(status: &str, body: &str) -> Result<String, String> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let reply = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut part = [0; 1024];
            while !request.ends_with(b"\r\n\r\n") {
                let n = stream.read(&mut part).unwrap();
                assert!(n > 0, "the request ended early");
                request.extend_from_slice(&part[..n]);
            }
            stream.write_all(reply.as_bytes()).unwrap();
        });
        let got = text(agent().get(&url).call());
        server.join().unwrap();
        got
    }

    #[test]
    fn an_http_error_keeps_the_status_and_the_answer() {
        assert_eq!(answered_with("200 OK", "fine"), Ok("fine".into()));
        for (status, error) in [
            ("400 Bad Request", "HTTP 400: no such account"),
            ("502 Bad Gateway", "HTTP 502: no such account"),
        ] {
            assert_eq!(answered_with(status, "no such account"), Err(error.into()));
        }
    }

    #[test]
    fn only_the_right_key_decrypts() {
        let key = SymKey::random();
        for text in ["", "wfsecret-ü", "exactly16letters"] {
            let enc = key.enc_str(text);
            assert_eq!(key.dec_str(&enc).as_deref(), Ok(text));
            assert!(SymKey::random().dec_str(&enc).is_err());
        }
        for broken in ["", "wfsecret", "2.", "2.AAAA|AAAA", "2.AAAA|AAAA|AAAA"] {
            assert!(key.decrypt(broken).is_err(), "{broken}");
        }
    }

    #[test]
    fn a_plain_login_has_no_extras() {
        let key = SymKey::random();
        let body = login_body(&key, &FULL_LOGIN, &LoginExtras::default());
        for none in ["key", "folderId", "fields", "passwordHistory"] {
            assert!(body[none].is_null(), "{none}");
        }
        assert_eq!(body["favorite"], false);
        assert_eq!(body["reprompt"], 0);
        let mut parts: Vec<&String> = body["login"].as_object().unwrap().keys().collect();
        parts.sort();
        assert_eq!(parts, ["password", "totp", "uris", "username"]);
    }

    #[test]
    fn extras_are_readable_with_the_own_key_only() {
        let user_key = SymKey::random();
        let extras = LoginExtras {
            fields: FULL_FIELDS,
            history: FULL_HISTORY,
            own_key: true,
            passkey: true,
            asks_password: true,
            autofill_on_page_load: true,
            app_details: true,
            ..Default::default()
        };
        let mut body = login_body(&user_key, &FULL_LOGIN, &extras);
        let read = |body: &Value, path: &str| read_text(&user_key, body, path);
        assert_eq!(body["reprompt"], 1);
        assert_eq!(body["login"]["autofillOnPageLoad"], true);
        for (path, text) in [
            ("/name", Some(FULL_LOGIN.name)),
            ("/login/password", FULL_LOGIN.password),
            ("/fields/0/value", FULL_FIELDS[0].value),
            ("/passwordHistory/0/password", Some(FULL_HISTORY[0].1)),
            (
                "/login/fido2Credentials/0/keyValue",
                Some("wfsecret-passkey"),
            ),
            ("/login/nothing", None),
        ] {
            assert_eq!(read(&body, path), Ok(text.map(str::to_string)), "{path}");
        }
        let paths = encrypted_paths(&body);
        assert!(!paths.contains(&"/key".to_string()));
        assert!(paths.iter().all(|path| read(&body, path).is_ok()));
        // What a client does that drops the key.
        body["key"] = Value::Null;
        assert!(paths.iter().all(|path| read(&body, path).is_err()));
    }

    #[test]
    fn changes_are_found_by_path() {
        let before = json!({
            "a": 1, "gone": "x", "none": null, "list": [{ "b": 1 }, { "b": 2 }], "grows": [1],
        });
        assert!(changed_paths(&before, &before).is_empty());
        let after = json!({
            "a": 2, "none": [], "list": [{ "b": 1 }, { "b": 3, "new": 0 }], "grows": [1, 2],
        });
        let expected = ["/a", "/gone", "/grows", "/list/1/b", "/list/1/new"];
        assert_eq!(changed_paths(&before, &after), expected);
        assert_eq!(changed_paths(&after, &before), expected);
    }
}
