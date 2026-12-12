use crate::models::{Account, AccountKind};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use tempfile::NamedTempFile;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct StoredAccount {
    #[serde(flatten)]
    profile: Account,
    #[serde(skip_serializing_if = "Option::is_none")]
    protected_session: Option<String>,
}

fn has_tokens(account: &Account) -> bool {
    account.access_token.is_some() || account.refresh_token.is_some()
}

pub(crate) fn load_accounts(path: &Path) -> Result<Vec<Account>, String> {
    let source = match fs::read(path) {
        Ok(source) => source,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(format!("Не удалось прочитать список аккаунтов: {err}")),
    };
    let records: Vec<StoredAccount> = serde_json::from_slice(&source).map_err(|err| {
        // A malformed legacy row can contain a token in the parser's error details.
        format!("Некорректный список аккаунтов (строка {})", err.line())
    })?;

    let mut legacy_credentials = false;
    let mut accounts = Vec::with_capacity(records.len());
    for record in records {
        let mut profile = record.profile;
        legacy_credentials |= has_tokens(&profile);
        if profile.kind == AccountKind::Microsoft {
            profile.protected_session = record.protected_session;
            #[cfg(windows)]
            if let Some(blob) = &profile.protected_session {
                // Keep an unreadable blob (e.g. portable data on another PC) intact until
                // the user signs in again or removes the account.
                if let Ok(session) = dpapi::open(blob, &profile.id) {
                    profile.access_token = session.access_token;
                    profile.refresh_token = session.refresh_token;
                }
            }
        } else {
            profile.access_token = None;
            profile.refresh_token = None;
        }
        accounts.push(profile);
    }
    if legacy_credentials {
        // Never replace the existing file unless every new session is protected and
        // the complete replacement is ready. A failed migration can be retried.
        if let Err(error) = save_accounts(path, &accounts) {
            eprintln!("Не удалось перенести старые сессии аккаунтов: {error}");
        }
    }
    Ok(accounts)
}

pub(crate) fn save_accounts(path: &Path, accounts: &[Account]) -> Result<(), String> {
    let mut records = Vec::with_capacity(accounts.len());
    for account in accounts {
        let protected_session = if account.kind == AccountKind::Microsoft {
            #[cfg(windows)]
            let protected = if has_tokens(account) {
                Some(dpapi::seal(account)?)
            } else {
                account.protected_session.clone()
            };
            // Non-Windows builds have no DPAPI. New sign-ins stay in process memory;
            // Windows blobs can travel back to their original Windows user intact.
            #[cfg(not(windows))]
            let protected = account.protected_session.clone();
            protected
        } else {
            None
        };
        records.push(StoredAccount {
            profile: account.clone(),
            protected_session,
        });
    }

    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let write_error = |err: io::Error| format!("Не удалось сохранить список аккаунтов: {err}");
    fs::create_dir_all(parent).map_err(write_error)?;
    let mut pending = NamedTempFile::new_in(parent).map_err(write_error)?;
    serde_json::to_writer_pretty(pending.as_file_mut(), &records)
        .map_err(|_| "Не удалось записать список аккаунтов".to_owned())?;
    pending.write_all(b"\n").map_err(write_error)?;
    pending.as_file().sync_all().map_err(write_error)?;
    pending
        .into_temp_path()
        .persist(path)
        .map_err(|err| write_error(err.error))?;
    Ok(())
}

#[cfg(windows)]
mod dpapi {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};
    use std::{ffi::c_void, ptr, slice};

    #[derive(Deserialize, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub(super) struct Session {
        pub(super) access_token: Option<String>,
        pub(super) refresh_token: Option<String>,
    }

    #[repr(C)]
    struct Blob {
        len: u32,
        ptr: *mut u8,
    }

    impl Blob {
        fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
            Ok(Self {
                len: u32::try_from(bytes.len()).map_err(|_| "Сессия аккаунта слишком велика")?,
                ptr: bytes.as_ptr().cast_mut(),
            })
        }
    }

    struct LocalBlob(Blob);

    impl Drop for LocalBlob {
        fn drop(&mut self) {
            if !self.0.ptr.is_null() {
                // Both Crypt*Data functions allocate their output with LocalAlloc.
                unsafe { LocalFree(self.0.ptr.cast()) };
            }
        }
    }

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            input: *const Blob,
            description: *const u16,
            entropy: *const Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;

        fn CryptUnprotectData(
            input: *const Blob,
            description: *mut *mut u16,
            entropy: *const Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    fn transform(bytes: &[u8], account_id: &str, protect: bool) -> Result<Vec<u8>, String> {
        const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;
        let input = Blob::from_bytes(bytes)?;
        let scope = format!("HostDeckLauncher/account-session/v1/{account_id}");
        let entropy = Blob::from_bytes(scope.as_bytes())?;
        let mut output = LocalBlob(Blob {
            len: 0,
            ptr: ptr::null_mut(),
        });

        // Use the current Windows user, never CRYPTPROTECT_LOCAL_MACHINE.
        // The account ID is additional entropy, tying the blob to the stored profile.
        let result = unsafe {
            if protect {
                CryptProtectData(
                    &input,
                    ptr::null(),
                    &entropy,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output.0,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    ptr::null_mut(),
                    &entropy,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output.0,
                )
            }
        };
        if result == 0 {
            return Err(format!(
                "Хранилище сессий Windows (DPAPI): {}",
                io::Error::last_os_error()
            ));
        }
        if output.0.ptr.is_null() || output.0.len == 0 {
            return Err("Хранилище сессий Windows вернуло пустые данные".to_owned());
        }
        Ok(unsafe { slice::from_raw_parts(output.0.ptr, output.0.len as usize) }.to_vec())
    }

    pub(super) fn seal(account: &Account) -> Result<String, String> {
        let json = serde_json::to_vec(&Session {
            access_token: account.access_token.clone(),
            refresh_token: account.refresh_token.clone(),
        })
        .map_err(|_| "Не удалось подготовить сессию Microsoft".to_owned())?;
        Ok(STANDARD.encode(transform(&json, &account.id, true)?))
    }

    pub(super) fn open(encoded: &str, account_id: &str) -> Result<Session, String> {
        let bytes = STANDARD
            .decode(encoded)
            .map_err(|_| "Некорректная защищённая сессия")?;
        serde_json::from_slice(&transform(&bytes, account_id, false)?)
            .map_err(|_| "Некорректная защищённая сессия".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn legacy_record() -> Value {
        json!({
            "id": "ms-player", "kind": "microsoft", "username": "Player", "uuid": "player",
            "accessToken": "legacy-access-token", "refreshToken": "legacy-refresh-token",
            "expiresAt": 1234, "skinVariant": "classic", "active": true,
            "authClientId": "client-id"
        })
    }

    #[test]
    fn migrates_accounts_json_without_sending_tokens_to_the_webview() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("accounts.json");
        fs::write(&path, json!([legacy_record()]).to_string()).unwrap();

        let profiles = load_accounts(&path).unwrap();
        assert_eq!(
            profiles[0].access_token.as_deref(),
            Some("legacy-access-token")
        );
        assert_eq!(
            profiles[0].refresh_token.as_deref(),
            Some("legacy-refresh-token")
        );
        let public = serde_json::to_value(&profiles[0]).unwrap();
        assert!(public.get("accessToken").is_none());
        assert!(public.get("refreshToken").is_none());
        assert!(public.get("protectedSession").is_none());
        let debug = format!("{:?}", profiles[0]);
        assert!(!debug.contains("legacy-access-token"));
        assert!(!debug.contains("legacy-refresh-token"));

        let saved = fs::read_to_string(&path).unwrap();
        for secret in [
            "accessToken",
            "refreshToken",
            "legacy-access-token",
            "legacy-refresh-token",
        ] {
            assert!(!saved.contains(secret));
        }
        let reloaded = load_accounts(&path).unwrap();
        assert_eq!(reloaded[0].auth_client_id.as_deref(), Some("client-id"));
        assert!(reloaded[0].active);
        #[cfg(windows)]
        {
            assert!(saved.contains("protectedSession"));
            assert_eq!(reloaded[0].access_token, profiles[0].access_token);
            assert_eq!(reloaded[0].refresh_token, profiles[0].refresh_token);
        }
        #[cfg(not(windows))]
        {
            assert!(!saved.contains("protectedSession"));
            assert!(!has_tokens(&reloaded[0]));
        }
    }

    #[test]
    fn preserves_a_session_that_cannot_be_decrypted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("accounts.json");
        let mut record = legacy_record();
        let fields = record.as_object_mut().unwrap();
        fields.remove("accessToken");
        fields.remove("refreshToken");
        fields.insert(
            "protectedSession".to_owned(),
            json!("not-the-current-users-dpapi-blob"),
        );
        fs::write(&path, json!([record]).to_string()).unwrap();

        let mut profiles = load_accounts(&path).unwrap();
        assert!(!has_tokens(&profiles[0]));
        profiles[0].active = false;
        save_accounts(&path, &profiles).unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(
            saved[0]["protectedSession"],
            "not-the-current-users-dpapi-blob"
        );
        assert_eq!(saved[0]["active"], false);
        assert!(serde_json::to_value(&profiles[0])
            .unwrap()
            .get("protectedSession")
            .is_none());
    }
}
