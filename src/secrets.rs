//! API-key storage: Windows Credential Manager first, DPAPI-encrypted file as fallback.
//! The key never touches a plain-text file.

use std::path::PathBuf;

pub const DEFAULT_TARGET: &str = "Yoink/imgbb-api-key";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    CredentialManager,
    DpapiFile,
}

impl Backend {
    pub fn label(&self) -> &'static str {
        match self {
            Backend::CredentialManager => "Windows Credential Manager",
            Backend::DpapiFile => "DPAPI-encrypted file",
        }
    }
}

fn appdata_dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Yoink")
}

fn dpapi_path() -> PathBuf {
    appdata_dir().join("credentials.bin")
}

pub fn load() -> Option<(String, Backend)> {
    match cred_read(DEFAULT_TARGET) {
        Ok(Some(key)) if !key.trim().is_empty() => return Some((key, Backend::CredentialManager)),
        _ => {}
    }
    dpapi_load_from(&dpapi_path()).ok().flatten().filter(|k| !k.trim().is_empty()).map(|k| (k, Backend::DpapiFile))
}

pub fn save(key: &str) -> Result<Backend, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("API key is empty".to_owned());
    }
    match cred_write(DEFAULT_TARGET, key) {
        Ok(()) => Ok(Backend::CredentialManager),
        Err(cred_err) => dpapi_save_to(&dpapi_path(), key)
            .map(|_| Backend::DpapiFile)
            .map_err(|e| format!("Credential Manager failed ({cred_err}); DPAPI fallback failed ({e})")),
    }
}

pub fn delete() -> Result<(), String> {
    let mut errors = Vec::new();
    if let Err(e) = cred_delete(DEFAULT_TARGET) {
        errors.push(e);
    }
    let path = dpapi_path();
    if path.exists() {
        if let Err(e) = std::fs::remove_file(&path) {
            errors.push(format!("could not remove {}: {e}", path.display()));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

// ---------------------------------------------------------------------------
// Windows implementation
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::path::Path;

    use windows_sys::Win32::Foundation::{LocalFree, FILETIME};
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB,
    };

    pub fn last_error() -> u32 {
        std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn cred_write(target: &str, secret: &str) -> Result<(), String> {
        let mut target_w = wide(target);
        let mut user_w = wide("Yoink");
        let mut blob = secret.as_bytes().to_vec();
        let mut cred: CREDENTIALW = unsafe { std::mem::zeroed() };
        cred.Type = CRED_TYPE_GENERIC;
        cred.TargetName = target_w.as_mut_ptr();
        cred.UserName = user_w.as_mut_ptr();
        cred.CredentialBlobSize = blob.len() as u32;
        cred.CredentialBlob = blob.as_mut_ptr();
        cred.Persist = CRED_PERSIST_LOCAL_MACHINE;
        cred.LastWritten = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let ok = unsafe { CredWriteW(&cred, 0) };
        if ok == 0 {
            Err(format!("CredWriteW error {}", last_error()))
        } else {
            Ok(())
        }
    }

    pub fn cred_read(target: &str) -> Result<Option<String>, String> {
        let target_w = wide(target);
        let mut pcred: *mut CREDENTIALW = std::ptr::null_mut();
        let ok = unsafe { CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut pcred) };
        if ok == 0 {
            let err = last_error();
            if err == 1168 {
                return Ok(None); // ERROR_NOT_FOUND
            }
            return Err(format!("CredReadW error {err}"));
        }
        let value = unsafe {
            let cred = &*pcred;
            let bytes = std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize);
            String::from_utf8(bytes.to_vec()).ok()
        };
        unsafe { CredFree(pcred as *const c_void) };
        Ok(value)
    }

    pub fn cred_delete(target: &str) -> Result<(), String> {
        let target_w = wide(target);
        let ok = unsafe { CredDeleteW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok == 0 {
            let err = last_error();
            if err == 1168 {
                return Ok(());
            }
            return Err(format!("CredDeleteW error {err}"));
        }
        Ok(())
    }

    pub fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
        let input = CRYPT_INTEGER_BLOB { cbData: plain.len() as u32, pbData: plain.as_ptr() as *mut u8 };
        let mut output = CRYPT_INTEGER_BLOB::default();
        let ok = unsafe {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(format!("CryptProtectData error {}", last_error()));
        }
        let data = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
        unsafe { LocalFree(output.pbData as *mut c_void) };
        Ok(data)
    }

    pub fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
        let input = CRYPT_INTEGER_BLOB { cbData: cipher.len() as u32, pbData: cipher.as_ptr() as *mut u8 };
        let mut output = CRYPT_INTEGER_BLOB::default();
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(format!("CryptUnprotectData error {}", last_error()));
        }
        let data = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
        unsafe { LocalFree(output.pbData as *mut c_void) };
        Ok(data)
    }

    pub fn dpapi_save_to(path: &Path, secret: &str) -> Result<(), String> {
        let cipher = dpapi_protect(secret.as_bytes())?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
        }
        std::fs::write(path, cipher).map_err(|e| format!("could not write {}: {e}", path.display()))
    }

    pub fn dpapi_load_from(path: &Path) -> Result<Option<String>, String> {
        let cipher = match std::fs::read(path) {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("could not read {}: {e}", path.display())),
        };
        let plain = dpapi_unprotect(&cipher)?;
        String::from_utf8(plain).map(Some).map_err(|_| "stored credential was not valid UTF-8".to_owned())
    }
}

#[cfg(windows)]
use win::{cred_delete, cred_read, cred_write, dpapi_load_from, dpapi_save_to};

// ---------------------------------------------------------------------------
// Non-Windows stubs so `cargo check` works on other hosts (Yoink is Windows-only).
// ---------------------------------------------------------------------------
#[cfg(not(windows))]
fn cred_write(_target: &str, _secret: &str) -> Result<(), String> {
    Err("Windows Credential Manager is unavailable on this platform".to_owned())
}
#[cfg(not(windows))]
fn cred_read(_target: &str) -> Result<Option<String>, String> {
    Ok(None)
}
#[cfg(not(windows))]
fn cred_delete(_target: &str) -> Result<(), String> {
    Ok(())
}
#[cfg(not(windows))]
fn dpapi_save_to(path: &std::path::Path, secret: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(path, secret.as_bytes()).map_err(|e| e.to_string())
}
#[cfg(not(windows))]
fn dpapi_load_from(path: &std::path::Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Writes, reads back and removes throwaway credentials in both backends (`--selftest`).
#[cfg(windows)]
pub fn selfcheck() -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    let target = format!("Yoink/selftest-{}", std::process::id());
    cred_write(&target, "selftest-key-123")?;
    let back = cred_read(&target)?;
    cred_delete(&target)?;
    if back.as_deref() != Some("selftest-key-123") {
        return Err("Credential Manager roundtrip mismatch".to_owned());
    }
    notes.push("Windows Credential Manager roundtrip ok".to_owned());

    let dir = std::env::temp_dir().join(format!("yoink-selftest-{}", std::process::id()));
    let file = dir.join("credentials.bin");
    let _ = std::fs::remove_dir_all(&dir);
    dpapi_save_to(&file, "selftest-key-123")?;
    let raw = std::fs::read(&file).map_err(|e| e.to_string())?;
    let plain_leak = raw.windows(17).any(|w| w == b"selftest-key-123");
    let back2 = dpapi_load_from(&file)?;
    let _ = std::fs::remove_dir_all(&dir);
    if plain_leak {
        return Err("DPAPI file contained plaintext".to_owned());
    }
    if back2.as_deref() != Some("selftest-key-123") {
        return Err("DPAPI roundtrip mismatch".to_owned());
    }
    notes.push("DPAPI file roundtrip ok (no plaintext at rest)".to_owned());
    Ok(notes)
}

#[cfg(not(windows))]
pub fn selfcheck() -> Result<Vec<String>, String> {
    Ok(vec!["skipped: credential storage is Windows-only".to_owned()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrip_encrypts_at_rest() {
        let dir = std::env::temp_dir().join(format!("yoink-secrets-test-{}", std::process::id()));
        let path = dir.join("credentials.bin");
        let _ = std::fs::remove_dir_all(&dir);
        dpapi_save_to(&path, "0123456789abcdef0123456789abcdef").unwrap();
        let on_disk = std::fs::read(&path).unwrap();
        assert!(!on_disk.windows(16).any(|w| w == b"0123456789abcdef"), "secret must not be stored in plain text");
        assert_eq!(dpapi_load_from(&path).unwrap().as_deref(), Some("0123456789abcdef0123456789abcdef"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn credential_manager_roundtrip() {
        let target = format!("Yoink/test/{}", std::process::id());
        cred_delete(&target).unwrap();
        assert_eq!(cred_read(&target).unwrap(), None);
        cred_write(&target, "test-key-123").unwrap();
        assert_eq!(cred_read(&target).unwrap().as_deref(), Some("test-key-123"));
        cred_delete(&target).unwrap();
        assert_eq!(cred_read(&target).unwrap(), None);
    }
}
