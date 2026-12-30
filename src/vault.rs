//! License Key Vault: encrypted export/import files and the macOS Touch ID unlock.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use serde::{Deserialize, Serialize};

/// PBKDF2-HMAC-SHA256 rounds
pub const PBKDF2_ITERATIONS: u32 = 300_000;
/// Random salt stored in each export file
pub const SALT_LEN: usize = 16;
/// Derived key length (AES-256)
pub const KEY_LEN: usize = 32;
/// Standard AES-GCM nonce size
const NONCE_LEN: usize = 12;
/// First 8 bytes of an export file: which app made it and how its key is derived
pub const MAGIC_LICENSE: &[u8; 8] = b"PHVAULT1";
pub const MAGIC_PASSPHRASE: &[u8; 8] = b"PHVAULTP";
pub const MAGIC_ONERIG: &[u8; 8] = b"ORVAULT1";
/// Value of the "format" field in the encrypted JSON
pub const EXPORT_FORMAT: i64 = 2;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ExportItem {
    #[serde(default)]
    pub vendor: String,
    #[serde(default)]
    pub plugin: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub purchase_date: String,
    #[serde(default)]
    pub added_at: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub key_b64: String,
}

impl ExportItem {
    pub fn is_file(&self) -> bool {
        self.kind == "file"
    }
    pub fn secret(&self) -> Option<Vec<u8>> {
        base64::engine::general_purpose::STANDARD.decode(&self.key_b64).ok()
    }
}

#[derive(Serialize, Deserialize)]
struct ExportDoc {
    format: i64,
    exported_at: String,
    count: usize,
    items: Vec<ExportItem>,
}

fn derive_key(passphrase: &str, salt: &[u8]) -> [u8; KEY_LEN] {
    let mut key = [0u8; KEY_LEN];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(passphrase.as_bytes(), salt, PBKDF2_ITERATIONS, &mut key);
    key
}

pub fn b64(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

/// File layout:
/// magic(8) | salt(16) | AES-GCM combined (nonce 12 | ciphertext | tag 16)
pub fn export(passphrase: &str, items: Vec<ExportItem>) -> Result<Vec<u8>, String> {
    let pass = passphrase.trim();
    if pass.is_empty() {
        return Err("'license_key' or 'passphrase' is required".into());
    }
    if items.is_empty() {
        return Err("no keys to export".into());
    }
    let doc = ExportDoc { format: EXPORT_FORMAT, exported_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true), count: items.len(), items };
    let json = serde_json::to_vec(&doc).map_err(|_| "internal JSON encoding failure".to_string())?;
    let mut salt = [0u8; SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::getrandom(&mut salt).map_err(|_| "could not generate a random salt".to_string())?;
    getrandom::getrandom(&mut nonce).map_err(|_| "could not generate a random salt".to_string())?;
    let key = derive_key(pass, &salt);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "could not derive a key from the passphrase".to_string())?;
    let sealed = cipher.encrypt(Nonce::from_slice(&nonce), json.as_ref()).map_err(|_| "encryption failed".to_string())?;
    let mut out = Vec::with_capacity(8 + SALT_LEN + NONCE_LEN + sealed.len());
    out.extend_from_slice(MAGIC_PASSPHRASE);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// Reads passphrase files from this app or from the original PluginHub.
pub fn import(passphrase: &str, data: &[u8]) -> Result<Vec<ExportItem>, String> {
    if data.len() < 8 + SALT_LEN + NONCE_LEN + 16 {
        return Err("that isn't a PluginHub license key export file".into());
    }
    let magic = &data[..8];
    if magic == MAGIC_ONERIG {
        return Err("This file was made by OneRig with its license key. For PluginHub, export it from OneRig with a passphrase instead.".into());
    }
    if magic == MAGIC_LICENSE {
        return Err("this file can only be opened on a Mac using the same PluginHub license key (or the file is damaged). Export it again with a passphrase instead.".into());
    }
    if magic != MAGIC_PASSPHRASE {
        return Err("that isn't a PluginHub license key export file".into());
    }
    let salt = &data[8..8 + SALT_LEN];
    let nonce = &data[8 + SALT_LEN..8 + SALT_LEN + NONCE_LEN];
    let body = &data[8 + SALT_LEN + NONCE_LEN..];
    let key = derive_key(passphrase.trim(), salt);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| e.to_string())?;
    let plain = cipher.decrypt(Nonce::from_slice(nonce), body).map_err(|_| "Wrong passphrase, or the file is damaged".to_string())?;
    let doc: ExportDoc = serde_json::from_slice(&plain).map_err(|_| "that isn't a PluginHub license key export file".to_string())?;
    Ok(doc.items)
}

/// Asks for Touch ID, or the Mac password if that is unavailable
/// (policy 2 = LAPolicyDeviceOwnerAuthentication).
#[cfg(target_os = "macos")]
pub fn require_user_auth(reason: &str) -> Result<(), String> {
    use block2::RcBlock;
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};

    #[link(name = "LocalAuthentication", kind = "framework")]
    extern "C" {}

    unsafe {
        let cls = AnyClass::get(c"LAContext").ok_or("authentication unavailable")?;
        let ctx: Retained<AnyObject> = msg_send![cls, new];
        let mut err: *mut AnyObject = std::ptr::null_mut();
        let can: Bool = msg_send![&*ctx, canEvaluatePolicy: 2isize, error: &mut err];
        if !can.as_bool() {
            return Err("authentication unavailable".into());
        }
        let ns = AnyClass::get(c"NSString").ok_or("authentication unavailable")?;
        let creason = std::ffi::CString::new(reason).unwrap_or_default();
        let nsreason: *mut AnyObject = msg_send![ns, stringWithUTF8String: creason.as_ptr()];
        let (tx, rx) = std::sync::mpsc::channel::<bool>();
        let block = RcBlock::new(move |ok: Bool, _e: *mut AnyObject| {
            let _ = tx.send(ok.as_bool());
        });
        let _: () = msg_send![&*ctx, evaluatePolicy: 2isize, localizedReason: nsreason, reply: &*block];
        match rx.recv() {
            Ok(true) => Ok(()),
            _ => Err("authentication failed".into()),
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn require_user_auth(_reason: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let items = vec![ExportItem { vendor: "V".into(), plugin: "P".into(), kind: "key".into(), key_b64: b64(b"ABC-123"), ..Default::default() }];
        let f = export("secret pass", items).unwrap();
        assert_eq!(&f[..8], MAGIC_PASSPHRASE);
        let back = import(" secret pass ", &f).unwrap();
        assert_eq!(back[0].secret().unwrap(), b"ABC-123");
        assert!(import("nope", &f).is_err());
    }
}
