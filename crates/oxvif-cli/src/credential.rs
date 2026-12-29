use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Mutex,
};

use crate::{AppError, SecretString, validate_device_id};

const KEYRING_SERVICE: &str = "oxvif";

/// Secure password storage used by the application layer.
pub trait CredentialStore: Send + Sync {
    /// Create or replace one secret. Concurrent sequences must be serialized by
    /// the caller; the last successful native operation determines the value.
    fn set(&self, reference: &str, password: &str) -> Result<(), AppError>;
    /// Return an owned, zeroizing secret or `None` when the entry is absent.
    fn get(&self, reference: &str) -> Result<Option<SecretString>, AppError>;
    /// Delete one secret. Deleting an absent entry is successful.
    fn delete(&self, reference: &str) -> Result<(), AppError>;
    /// Username and password held for a device that the registry has no
    /// credential for. Only a store managed outside oxvif can have one.
    fn unregistered(&self, _device_id: &str) -> Result<Option<(String, SecretString)>, AppError> {
        Ok(None)
    }
}

/// Platform credential store selected by the production CLI.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemCredentialStore;

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
impl CredentialStore for SystemCredentialStore {
    fn set(&self, reference: &str, password: &str) -> Result<(), AppError> {
        entry(reference, "store")?
            .set_password(password)
            .map_err(|error| backend_error("store", error))
    }

    fn get(&self, reference: &str) -> Result<Option<SecretString>, AppError> {
        match entry(reference, "load")?.get_password() {
            Ok(password) => SecretString::new(password)
                .map(Some)
                .map_err(|_| AppError::credential_backend_unavailable("load")),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(error) => Err(backend_error("load", error)),
        }
    }

    fn delete(&self, reference: &str) -> Result<(), AppError> {
        match entry(reference, "delete")?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(error) => Err(backend_error("delete", error)),
        }
    }
}

/// The entry of `reference` in the native store of this platform, for
/// `operation`.
///
/// The store is opened for each operation and not kept, so a store that could
/// not be reached is tried again by the next operation. On Linux opening it
/// connects to the Secret Service, and a failure there is reported as a failure
/// of `operation`.
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
fn entry(reference: &str, operation: &str) -> Result<keyring_core::Entry, AppError> {
    use keyring_core::api::CredentialStoreApi as _;

    #[cfg(windows)]
    let (store, modifiers) = (windows_native_keyring_store::Store::new(), None);
    #[cfg(target_os = "macos")]
    let (store, modifiers) = (apple_native_keyring_store::keychain::Store::new(), None);
    // keyring 3 gave each item the attribute `target = default` and searched
    // for it. The same modifier makes this store write and find the same item,
    // so a reference has one item whichever of the two wrote it.
    #[cfg(target_os = "linux")]
    let target = std::collections::HashMap::from([("target", "default")]);
    #[cfg(target_os = "linux")]
    let (store, modifiers) = (
        dbus_secret_service_keyring_store::Store::new(),
        Some(&target),
    );

    store
        .map_err(|error| backend_error(operation, error))?
        .build(KEYRING_SERVICE, reference, modifiers)
        .map_err(|error| backend_error("access", error))
}

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
fn backend_error(operation: &str, _error: keyring_core::Error) -> AppError {
    // Native errors can contain account identifiers and secret material.
    AppError::credential_backend_unavailable(operation)
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
impl CredentialStore for SystemCredentialStore {
    fn set(&self, _reference: &str, _password: &str) -> Result<(), AppError> {
        Err(unsupported_platform())
    }

    fn get(&self, _reference: &str) -> Result<Option<SecretString>, AppError> {
        Err(unsupported_platform())
    }

    fn delete(&self, _reference: &str) -> Result<(), AppError> {
        Err(unsupported_platform())
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn unsupported_platform() -> AppError {
    AppError::credential_backend_unavailable("access")
}

/// Deterministic credential store for application and adapter tests.
#[derive(Debug, Default)]
pub struct MemoryCredentialStore {
    entries: Mutex<BTreeMap<String, SecretString>>,
}

impl CredentialStore for MemoryCredentialStore {
    fn set(&self, reference: &str, password: &str) -> Result<(), AppError> {
        self.entries
            .lock()
            .map_err(|_| AppError::internal("Memory credential store lock was poisoned."))?
            .insert(reference.to_owned(), SecretString::new(password)?);
        Ok(())
    }

    fn get(&self, reference: &str) -> Result<Option<SecretString>, AppError> {
        Ok(self
            .entries
            .lock()
            .map_err(|_| AppError::internal("Memory credential store lock was poisoned."))?
            .get(reference)
            .cloned())
    }

    fn delete(&self, reference: &str) -> Result<(), AppError> {
        self.entries
            .lock()
            .map_err(|_| AppError::internal("Memory credential store lock was poisoned."))?
            .remove(reference);
        Ok(())
    }
}

const MAX_SECRET_FILE_BYTES: u64 = 4096;

/// Read-only secrets in a directory that another tool manages, such as systemd
/// credentials or a mounted secret volume. oxvif never creates or writes one.
///
/// The password of reference `device/ID` or `profile/ID` is the content of the
/// file `device.ID` or `profile.ID`. For a device without a credential in the
/// registry, `device.ID.username` supplies the username.
#[derive(Clone, Debug)]
pub struct DirectoryCredentialStore {
    directory: PathBuf,
}

impl DirectoryCredentialStore {
    pub fn open(directory: impl Into<PathBuf>) -> Result<Self, AppError> {
        let directory = directory.into();
        if directory.is_dir() {
            Ok(Self { directory })
        } else {
            Err(AppError::invalid_argument(
                "The credentials directory does not exist or is not a directory.",
            ))
        }
    }

    fn read(&self, name: &str) -> Result<Option<SecretString>, AppError> {
        read_secret_file(&self.directory.join(name)).map_err(|_| {
            AppError::credential_unavailable(format!(
                "The credentials directory has no usable file `{name}`."
            ))
        })
    }

    fn read_only() -> AppError {
        AppError::credential_unavailable("The credentials directory is read-only for oxvif.")
    }
}

impl CredentialStore for DirectoryCredentialStore {
    fn set(&self, _reference: &str, _password: &str) -> Result<(), AppError> {
        Err(Self::read_only())
    }

    fn get(&self, reference: &str) -> Result<Option<SecretString>, AppError> {
        // The reference comes from the registry file, so it must not be able to
        // name a file outside the directory.
        let name = match reference.split_once('/') {
            Some((kind @ ("device" | "profile"), id)) if validate_device_id(id).is_ok() => {
                format!("{kind}.{id}")
            }
            _ => {
                return Err(AppError::credential_unavailable(
                    "The credential reference has no file name in a credentials directory.",
                ));
            }
        };
        self.read(&name)
    }

    fn delete(&self, _reference: &str) -> Result<(), AppError> {
        Err(Self::read_only())
    }

    fn unregistered(&self, device_id: &str) -> Result<Option<(String, SecretString)>, AppError> {
        validate_device_id(device_id)?;
        let Some(password) = self.read(&format!("device.{device_id}"))? else {
            return Ok(None);
        };
        let username = self
            .read(&format!("device.{device_id}.username"))?
            .ok_or_else(|| {
                AppError::credential_unavailable(format!(
                    "Device `{device_id}` has a password file but no username."
                ))
            })?;
        Ok(Some((username.expose_secret().to_owned(), password)))
    }
}

/// Read one small secret file, without the line ending that editors append.
/// Returns `None` when the file does not exist and an error when it is empty.
pub(crate) fn read_secret_file(path: &Path) -> io::Result<Option<SecretString>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut content = String::new();
    file.take(MAX_SECRET_FILE_BYTES + 1)
        .read_to_string(&mut content)?;
    if content.len() as u64 > MAX_SECRET_FILE_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if content.ends_with('\n') {
        content.pop();
        if content.ends_with('\r') {
            content.pop();
        }
    }
    SecretString::new(content)
        .map(Some)
        .map_err(|_| io::ErrorKind::InvalidData.into())
}

pub fn credential_reference(device_id: &str) -> String {
    format!("device/{device_id}")
}

pub fn credential_profile_reference(profile_id: &str) -> String {
    format!("profile/{profile_id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_credentials_directory_maps_references_to_files_and_never_leaves_it() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("secrets");
        std::fs::create_dir(&directory).unwrap();
        std::fs::write(root.path().join("device.outside"), "outside-91").unwrap();
        std::fs::write(directory.join("device.yard"), "yard-92\r\n").unwrap();
        std::fs::write(directory.join("profile.shared"), " shared-93 \n\n").unwrap();
        std::fs::write(directory.join("device.empty"), "\n").unwrap();
        std::fs::write(directory.join("device.large"), "x".repeat(4097)).unwrap();
        let store = DirectoryCredentialStore::open(&directory).unwrap();
        let secret = |reference: &str| {
            store
                .get(reference)
                .map(|found| found.map(|secret| secret.expose_secret().to_owned()))
        };

        assert_eq!(secret("device/yard").unwrap().as_deref(), Some("yard-92"));
        // Exactly one line ending is removed; the rest belongs to the password.
        assert_eq!(
            secret("profile/shared").unwrap().as_deref(),
            Some(" shared-93 \n")
        );
        assert_eq!(secret("device/absent").unwrap(), None);
        for reference in [
            "device/empty",
            "device/large",
            "device/../device.outside",
            "device/yard.username",
            "../device/outside",
            "other/yard",
            "yard",
        ] {
            let error = secret(reference).unwrap_err();
            assert_eq!(error.code, crate::ErrorCode::CredentialUnavailable);
            assert!(!error.message.contains("outside-91"), "{reference}");
        }
        assert!(store.set("device/yard", "new").is_err());
        assert!(store.delete("device/yard").is_err());
        assert_eq!(secret("device/yard").unwrap().as_deref(), Some("yard-92"));
        assert!(DirectoryCredentialStore::open(directory.join("device.yard")).is_err());
    }

    #[test]
    fn a_credentials_directory_can_supply_an_unregistered_login() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("device.yard"), "yard-94").unwrap();
        let store = DirectoryCredentialStore::open(directory.path()).unwrap();
        assert!(
            store
                .unregistered("yard")
                .unwrap_err()
                .message
                .contains("no username")
        );
        std::fs::write(directory.path().join("device.yard.username"), "viewer-95\n").unwrap();
        let (username, password) = store.unregistered("yard").unwrap().unwrap();
        assert_eq!(
            (username.as_str(), password.expose_secret()),
            ("viewer-95", "yard-94")
        );
        assert!(store.unregistered("gate").unwrap().is_none());
    }

    fn assert_store_contract(store: &dyn CredentialStore, reference: &str) {
        store.delete(reference).expect("pre-test cleanup");
        assert_eq!(store.get(reference).expect("initial get"), None);
        store.set(reference, "first-secret").expect("initial set");
        assert_eq!(
            store
                .get(reference)
                .expect("get after set")
                .as_ref()
                .map(SecretString::expose_secret),
            Some("first-secret")
        );
        store
            .set(reference, "replacement-secret")
            .expect("replacement set");
        assert_eq!(
            store
                .get(reference)
                .expect("get replacement")
                .as_ref()
                .map(SecretString::expose_secret),
            Some("replacement-secret")
        );
        store.delete(reference).expect("delete");
        assert_eq!(store.get(reference).expect("get after delete"), None);
        store.delete(reference).expect("idempotent delete");
    }

    #[test]
    fn memory_store_round_trips_and_deletes_secret() {
        let store = MemoryCredentialStore::default();
        assert_store_contract(&store, "device/camera");
    }

    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    #[test]
    fn native_backend_error_contract_does_not_echo_sensitive_context() {
        // A failure of the platform, a store that is locked or refuses, and a
        // reference the store does not accept. Each carries text of its own.
        let failures = || {
            let detail = || Box::new(std::io::Error::other("sensitive-account: sensitive-secret"));
            [
                keyring_core::Error::PlatformFailure(detail()),
                keyring_core::Error::NoStorageAccess(detail()),
                keyring_core::Error::Invalid(
                    "sensitive-account".to_owned(),
                    "sensitive-secret".to_owned(),
                ),
            ]
        };
        for operation in ["access", "store", "load", "delete"] {
            for raw in failures() {
                assert!(raw.to_string().contains("sensitive-account"));
                assert!(raw.to_string().contains("sensitive-secret"));
                let error = backend_error(operation, raw);
                assert_eq!(error.code, crate::ErrorCode::CredentialUnavailable);
                for rendered in [
                    error.to_string(),
                    format!("{error:?}"),
                    serde_json::to_string(&error).unwrap(),
                ] {
                    assert!(!rendered.contains("sensitive-account"));
                    assert!(!rendered.contains("sensitive-secret"));
                }
                assert_eq!(
                    error.message,
                    format!("The native credential backend could not {operation} the secret.")
                );
                assert!(!error.retryable);
                assert!(
                    error
                        .suggested_action
                        .unwrap()
                        .contains("plaintext fallback")
                );
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires DBUS_SESSION_BUS_ADDRESS to be absent"]
    fn system_store_unavailable_contract() {
        assert!(std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none());
        let error = SystemCredentialStore
            .get("contract-test/sensitive-account")
            .expect_err("a missing D-Bus session must be reported");
        let rendered = format!("{error:?}");
        assert_eq!(error.code, crate::ErrorCode::CredentialUnavailable);
        // The store is opened before the entry is read. The failure is still
        // that of the read, as it was when only the read reached the store.
        assert_eq!(
            error.message,
            "The native credential backend could not load the secret."
        );
        assert!(!rendered.contains("sensitive-account"));
        assert!(rendered.contains("Secret Service"));
        assert!(rendered.contains("plaintext fallback"));
    }

    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    #[test]
    #[ignore = "requires an isolated native credential backend session"]
    fn system_store_contract() {
        let store = SystemCredentialStore;
        let reference = format!(
            "contract-test/{}/{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system clock should follow the Unix epoch")
                .as_nanos()
        );
        struct Cleanup<'a> {
            store: &'a dyn CredentialStore,
            reference: &'a str,
        }
        impl Drop for Cleanup<'_> {
            fn drop(&mut self) {
                let _ = self.store.delete(self.reference);
            }
        }
        let _cleanup = Cleanup {
            store: &store,
            reference: &reference,
        };
        assert_store_contract(&store, &reference);
    }
}
