use aes::Aes256;
use base64::engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD};
use base64::Engine;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use hmac::{Hmac, Mac};
use rand::distributions::Alphanumeric;
use rand::rngs::OsRng;
use rand::{Rng, RngCore};
use sha2::{Digest, Sha256};
use std::net::IpAddr;

type Aes256CbcDec = cbc::Decryptor<Aes256>;
type Aes256CbcEnc = cbc::Encryptor<Aes256>;
type HmacSha256 = Hmac<Sha256>;

pub const USER_TOKEN_PREFIX: &str = "floud_";
pub const CLIENT_KEY_PREFIX: &str = "floudc_";
pub const APPLICATION_KEY_PREFIX: &str = "flouda_";
/// Identifier length shared with Laravel (`ApiKey::IDENTIFIER_LENGTH`).
pub const API_KEY_IDENTIFIER_LENGTH: usize = 16;
/// Secret length shared with Laravel (`ApiKey::KEY_LENGTH`).
pub const API_KEY_SECRET_LENGTH: usize = 32;

/// Decode a Laravel `APP_KEY` (`base64:<32 bytes>`).
pub fn parse_app_key(raw: &str) -> Result<[u8; 32], String> {
    let encoded = raw
        .strip_prefix("base64:")
        .ok_or_else(|| "APP_KEY must start with base64:".to_string())?;
    let bytes = B64
        .decode(encoded.trim())
        .map_err(|error| format!("invalid base64: {error}"))?;
    bytes
        .try_into()
        .map_err(|_| "APP_KEY must decode to 32 bytes".to_string())
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    B64.decode(input)
        .map_err(|error| format!("invalid base64 payload: {error}"))
}

/// Decrypt a value produced by Laravel's `Crypt::encrypt()`.
///
/// Laravel stores `base64(json({iv, value, mac, tag}))`. The MAC is
/// HMAC-SHA256 over the concatenated base64 IV and ciphertext strings.
pub fn decrypt_laravel(payload: &str, key: &[u8; 32]) -> Result<String, String> {
    let outer = base64_decode(payload)?;
    let envelope: serde_json::Value =
        serde_json::from_slice(&outer).map_err(|error| format!("invalid envelope: {error}"))?;
    let iv_b64 = envelope
        .get("iv")
        .and_then(|value| value.as_str())
        .ok_or_else(|| "missing iv".to_string())?;
    let value_b64 = envelope
        .get("value")
        .and_then(|value| value.as_str())
        .ok_or_else(|| "missing value".to_string())?;
    let mac = envelope
        .get("mac")
        .and_then(|value| value.as_str())
        .ok_or_else(|| "missing mac".to_string())?;

    let mut mac_input = Vec::with_capacity(iv_b64.len() + value_b64.len());
    mac_input.extend_from_slice(iv_b64.as_bytes());
    mac_input.extend_from_slice(value_b64.as_bytes());
    let mut hasher = HmacSha256::new_from_slice(key).map_err(|error| error.to_string())?;
    hasher.update(&mac_input);
    let expected = hex_encode(&hasher.finalize().into_bytes());
    if !constant_time_eq(expected.as_bytes(), mac.as_bytes()) {
        return Err("payload MAC mismatch".into());
    }

    let iv = base64_decode(iv_b64)?;
    let mut ciphertext = base64_decode(value_b64)?;
    let plaintext = Aes256CbcDec::new_from_slices(key, &iv)
        .map_err(|error| error.to_string())?
        .decrypt_padded_mut::<Pkcs7>(&mut ciphertext)
        .map_err(|error| error.to_string())?;
    let raw = String::from_utf8(plaintext.to_vec()).map_err(|error| error.to_string())?;

    // Crypt::encrypt() stores a PHP-serialized string: s:<len>:"<value>";
    if raw.starts_with("s:") && raw.ends_with("\";") {
        if let Some(start) = raw.find(":\"") {
            return Ok(raw[start + 2..raw.len() - 2].to_string());
        }
    }
    Ok(raw)
}

/// Encrypt a value the way Laravel's `Crypt::encrypt()` does: PHP-serialized
/// string, AES-256-CBC with a random IV, HMAC-SHA256, base64 JSON envelope.
pub fn encrypt_laravel(value: &str, key: &[u8; 32]) -> Result<String, String> {
    let serialized = format!("s:{}:\"{value}\";", value.len());
    let mut iv = [0u8; 16];
    OsRng.fill_bytes(&mut iv);
    let mut ciphertext = Aes256CbcEnc::new_from_slices(key, &iv)
        .map_err(|error| error.to_string())?
        .encrypt_padded_vec_mut::<Pkcs7>(serialized.as_bytes());
    let iv_b64 = B64.encode(iv);
    let value_b64 = B64.encode(&ciphertext);
    ciphertext.clear();

    let mut mac_input = Vec::with_capacity(iv_b64.len() + value_b64.len());
    mac_input.extend_from_slice(iv_b64.as_bytes());
    mac_input.extend_from_slice(value_b64.as_bytes());
    let mut hasher = HmacSha256::new_from_slice(key).map_err(|error| error.to_string())?;
    hasher.update(&mac_input);
    let mac = hex_encode(&hasher.finalize().into_bytes());

    let envelope = serde_json::json!({
        "iv": iv_b64,
        "value": value_b64,
        "mac": mac,
        "tag": "",
    });
    Ok(B64.encode(envelope.to_string().as_bytes()))
}

/// SHA-256 hex digest. Used to store opaque bearer tokens hashed at rest.
pub fn sha256_bytes(input: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(input);
    hasher.finalize().into()
}

pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex_encode(&hasher.finalize())
}

/// Create a secure opaque user token: `floud_` + 256 random bits (base64url).
/// Returns `(plaintext, sha256_hex(plaintext))`. The plaintext is shown once.
pub fn generate_user_token() -> (String, String) {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    let token = format!("{USER_TOKEN_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes));
    let hash = sha256_hex(&token);
    (token, hash)
}

/// Laravel-style API key identifier: prefix + random chars, 16 chars total.
pub fn generate_api_key_identifier(key_type: u8) -> String {
    let prefix = if key_type == 2 {
        APPLICATION_KEY_PREFIX
    } else {
        CLIENT_KEY_PREFIX
    };
    let random_len = API_KEY_IDENTIFIER_LENGTH.saturating_sub(prefix.len());
    format!("{prefix}{}", random_string(random_len))
}

/// Constant-time byte comparison.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (left, right) in a.iter().zip(b.iter()) {
        diff |= left ^ right;
    }
    diff == 0
}

pub fn random_string(length: usize) -> String {
    let mut rng = rand::thread_rng();
    (0..length)
        .map(|_| rng.sample(Alphanumeric) as char)
        .collect()
}

/// RFC 4648 base32 without padding, lowercase. Used for `serv_` server identifiers.
pub fn base32_lower(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut out = String::new();
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for byte in bytes {
        buffer = (buffer << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let index = ((buffer >> bits) & 31) as usize;
            out.push(ALPHABET[index] as char);
        }
    }
    if bits > 0 {
        let index = ((buffer << (5 - bits)) & 31) as usize;
        out.push(ALPHABET[index] as char);
    }
    out
}

/// Decode lowercase RFC4648 base32 (unpadded) back to bytes.
pub fn base32_lower_decode(input: &str) -> Option<Vec<u8>> {
    const ALPHABET: &str = "abcdefghijklmnopqrstuvwxyz234567";
    let mut bits: u32 = 0;
    let mut buffer: u32 = 0;
    let mut out = Vec::new();
    for ch in input.chars() {
        let val = ALPHABET.find(ch)? as u32;
        buffer = (buffer << 5) | val;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

/// Decode uppercase RFC4648 base32 (unpadded) to bytes.
pub fn base32_upper_decode(input: &str) -> Option<Vec<u8>> {
    const ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut bits: u32 = 0;
    let mut buffer: u32 = 0;
    let mut out = Vec::new();
    for ch in input.chars() {
        let val = ALPHABET.find(ch)? as u32;
        buffer = (buffer << 5) | val;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

pub fn uuid_bytes(uuid: &str) -> Option<[u8; 16]> {
    let hex: String = uuid.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for index in 0..16 {
        out[index] = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn ip_in_cidr(ip: IpAddr, cidr: &str) -> bool {
    let (network, prefix) = match cidr.split_once('/') {
        Some((network, prefix)) => (network, prefix.parse::<u32>().ok()),
        None => (cidr, None),
    };
    let network_ip: IpAddr = match network.parse() {
        Ok(parsed) => parsed,
        Err(_) => return false,
    };
    match (ip, network_ip) {
        (IpAddr::V4(ip), IpAddr::V4(net)) => {
            let prefix = prefix.unwrap_or(32).min(32);
            if prefix == 0 {
                return true;
            }
            let mask = u32::MAX << (32 - prefix);
            (u32::from(ip) & mask) == (u32::from(net) & mask)
        }
        (IpAddr::V6(ip), IpAddr::V6(net)) => {
            let prefix = prefix.unwrap_or(128).min(128);
            if prefix == 0 {
                return true;
            }
            let mask = u128::MAX << (128 - prefix);
            (u128::from(ip) & mask) == (u128::from(net) & mask)
        }
        _ => false,
    }
}

/// True when `entry` is a valid IP address or CIDR range.
pub fn is_valid_ip_or_cidr(entry: &str) -> bool {
    let entry = entry.trim();
    let (network, prefix) = match entry.split_once('/') {
        Some((network, prefix)) => (network, Some(prefix)),
        None => (entry, None),
    };
    let Ok(parsed) = network.parse::<IpAddr>() else {
        return false;
    };
    match prefix {
        None => true,
        Some(prefix) => match prefix.parse::<u32>() {
            Ok(value) => match parsed {
                IpAddr::V4(_) => value <= 32,
                IpAddr::V6(_) => value <= 128,
            },
            Err(_) => false,
        },
    }
}

/// Check an IP against the `allowed_ips` list stored on an API key (exact IP or CIDR).
pub fn ip_allowed(ip: &str, allowed: &[String]) -> bool {
    let parsed: IpAddr = match ip.parse() {
        Ok(value) => value,
        Err(_) => return false,
    };
    allowed.iter().any(|entry| ip_in_cidr(parsed, entry.trim()))
}

/// Issue a node-scoped JWT the way Laravel's `NodeJwt::issue()` does.
/// Returns the signed compact JWT string.
pub fn issue_node_jwt(
    node_key: &str,
    issuer: &str,
    audience: &str,
    identified_by: &str,
    expires_at: chrono::DateTime<chrono::Utc>,
    user_uuid: Option<&str>,
    claims: &[(String, serde_json::Value)],
    scope: &str,
) -> Result<String, String> {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64URL;
    use base64::Engine;
    use chrono::Utc;
    use hmac::{Hmac, Mac};
    use sha2::Sha256;

    let identifier = sha256_hex(identified_by);
    let now = Utc::now();
    let iat = now.timestamp();
    let nbf = (now - chrono::Duration::minutes(5)).timestamp();
    let exp = expires_at.timestamp();

    let mut header = serde_json::json!({"typ":"JWT","alg":"HS256"});
    // Lcobucci adds jti header? Laravel signs with headers? It sets withHeader('jti', identifier). Include.
    header["jti"] = serde_json::Value::String(identifier.clone());

    let mut payload = serde_json::json!({
        "iss": issuer,
        "aud": audience,
        "jti": identifier,
        "iat": iat,
        "nbf": nbf,
        "exp": exp,
    });
    if let Some(uuid) = user_uuid {
        payload["user_uuid"] = serde_json::Value::String(uuid.to_string());
    }
    for (name, value) in claims {
        payload[name] = value.clone();
    }
    payload["scope"] = serde_json::Value::String(scope.to_string());
    // unique_id
    payload["unique_id"] = serde_json::Value::String(crate::crypto::random_string(32));

    let header_b64 = B64URL.encode(serde_json::to_vec(&header).map_err(|e| e.to_string())?);
    let payload_b64 = B64URL.encode(serde_json::to_vec(&payload).map_err(|e| e.to_string())?);
    let signing_input = format!("{header_b64}.{payload_b64}");
    let mut mac = Hmac::<Sha256>::new_from_slice(node_key.as_bytes()).map_err(|e| e.to_string())?;
    mac.update(signing_input.as_bytes());
    let signature = B64URL.encode(mac.finalize().into_bytes());
    Ok(format!("{signing_input}.{signature}"))
}
