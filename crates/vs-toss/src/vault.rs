//! Secrets by name. On Windows they are in the credential store of the user. Elsewhere,
//! where the app is only developed, they are forgotten when it closes.

use vs_core::Secret;

pub use store::{delete, get, set};

#[cfg(all(windows, not(test)))]
mod store {
    use std::ptr::null_mut;

    use vs_core::{APP_ID, tr, trf};
    use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
    use windows_sys::Win32::Security::Credentials::{
        CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
        CredDeleteW, CredFree, CredReadW, CredWriteW,
    };

    use super::Secret;

    fn target(name: &str) -> Vec<u16> {
        let target = format!("{APP_ID}/{name}");
        target.encode_utf16().chain([0]).collect()
    }

    pub fn get(name: &str) -> Option<Secret> {
        let target = target(name);
        let mut found: *mut CREDENTIALW = null_mut();
        // SAFETY: the name ends with a zero and outlives the call, and `found` is valid to
        // write to.
        let is_found = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) };
        if is_found == 0 || found.is_null() {
            return None;
        }
        // SAFETY: after success `found` points to a credential until `CredFree`, and its blob
        // has the size it names. The bytes are copied before that.
        let bytes = unsafe {
            let credential = &*found;
            let size = credential.CredentialBlobSize as usize;
            let bytes = if credential.CredentialBlob.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts(credential.CredentialBlob, size).to_vec()
            };
            CredFree(found.cast());
            bytes
        };
        String::from_utf8(bytes).ok().map(Secret)
    }

    pub fn set(name: &str, secret: &Secret) -> Result<(), String> {
        let mut target = target(name);
        let mut bytes = secret.0.clone().into_bytes();
        if bytes.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return Err(tr!(
                "저장하기에 너무 긴 값입니다.",
                "The value is too long to save."
            )
            .into());
        }
        // SAFETY: a credential of zeros is valid: null pointers and sizes of 0.
        let mut credential: CREDENTIALW = unsafe { std::mem::zeroed() };
        credential.Type = CRED_TYPE_GENERIC;
        credential.TargetName = target.as_mut_ptr();
        credential.CredentialBlobSize = bytes.len() as u32;
        credential.CredentialBlob = bytes.as_mut_ptr();
        // Stays on this computer, unlike credentials that follow the user.
        credential.Persist = CRED_PERSIST_LOCAL_MACHINE;
        // SAFETY: everything the credential points to outlives the call.
        let is_done = unsafe { CredWriteW(&credential, 0) };
        bytes.fill(0);
        if is_done == 0 {
            return Err(trouble(tr!("저장", "save to")));
        }
        Ok(())
    }

    pub fn delete(name: &str) -> Result<(), String> {
        let target = target(name);
        // SAFETY: the name ends with a zero and outlives the call.
        let is_done = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
        // SAFETY: reads a number of this thread.
        if is_done == 0 && unsafe { GetLastError() } != ERROR_NOT_FOUND {
            return Err(trouble(tr!("삭제", "delete from")));
        }
        Ok(())
    }

    fn trouble(what: &str) -> String {
        // SAFETY: reads a number of this thread.
        let code = unsafe { GetLastError() };
        trf!(
            "Windows 자격 증명 관리자에서 {what}하지 못했습니다 (오류 {code}).",
            "Couldn't {what} Windows Credential Manager (error {code})."
        )
    }
}

#[cfg(any(not(windows), test))]
mod store {
    use std::collections::HashMap;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use super::Secret;

    static SECRETS: Mutex<Option<HashMap<String, Secret>>> = Mutex::new(None);

    fn secrets() -> MutexGuard<'static, Option<HashMap<String, Secret>>> {
        SECRETS.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(name: &str) -> Option<Secret> {
        secrets().as_ref()?.get(name).cloned()
    }

    pub fn set(name: &str, secret: &Secret) -> Result<(), String> {
        secrets()
            .get_or_insert_default()
            .insert(name.into(), secret.clone());
        Ok(())
    }

    pub fn delete(name: &str) -> Result<(), String> {
        if let Some(secrets) = secrets().as_mut() {
            secrets.remove(name);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_lasts_until_it_is_deleted() {
        let name = "a-secret-of-this-test";
        assert_eq!(get(name), None);
        delete(name).unwrap();
        set(name, &Secret("one".into())).unwrap();
        set(name, &Secret("two".into())).unwrap();
        assert_eq!(get(name), Some(Secret("two".into())));
        assert_eq!(get("another"), None);
        delete(name).unwrap();
        assert_eq!(get(name), None);
    }
}
