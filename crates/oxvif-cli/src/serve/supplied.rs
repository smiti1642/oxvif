//! Cameras that the starting program supplies instead of the registry.

use std::{collections::HashSet, sync::Arc};

use serde::Deserialize;
use tempfile::TempDir;
use zeroize::Zeroize;

use crate::{
    AppError, Application, CredentialStore, MemoryCredentialStore, NewDevice, RegistryStore,
    credential_reference, normalize_target, validate_device_id,
};

/// A longer document is refused.
pub const MAX_SUPPLIED_BYTES: usize = 4 * 1024 * 1024;
const MAX_DEVICES: usize = 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    schema_version: u32,
    devices: Vec<Device>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Device {
    id: String,
    target: String,
    name: Option<String>,
    username: Option<String>,
    password: Option<String>,
}

impl Drop for Device {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

/// Put the cameras of a document into a temporary registry, with their
/// passwords in memory only. No message repeats a target or a JSON value,
/// because either can hold a password.
pub(super) fn start(document: &[u8]) -> Result<(Application, TempDir), AppError> {
    let invalid =
        |message: String| AppError::invalid_argument(format!("Supplied cameras: {message}"));
    if document.len() > MAX_SUPPLIED_BYTES {
        return Err(invalid("the document exceeds 4 MiB".into()));
    }
    if document.iter().all(u8::is_ascii_whitespace) {
        return Err(invalid("standard input held no document".into()));
    }
    let document: Document = serde_json::from_slice(document).map_err(|error| {
        invalid(format!(
            "the document is no valid JSON of schema version 1, near column {}",
            error.column()
        ))
    })?;
    if document.schema_version != 1 {
        return Err(invalid("unsupported schema_version; expected 1".into()));
    }
    if !(1..=MAX_DEVICES).contains(&document.devices.len()) {
        return Err(invalid(format!("expected 1 to {MAX_DEVICES} devices")));
    }
    let mut ids = HashSet::new();
    for (index, device) in document.devices.iter().enumerate() {
        let number = index + 1;
        if validate_device_id(&device.id).is_err() {
            return Err(invalid(format!(
                "device {number} has the invalid id `{}`; expected [a-z0-9][a-z0-9_-]*",
                device.id.escape_debug()
            )));
        }
        let problem = if !ids.insert(&device.id) {
            Some("another device has the same id")
        } else if normalize_target(&device.target).is_err() {
            Some("the target is no HTTP(S) URL without a login, host name or IP address")
        } else if device
            .name
            .as_ref()
            .is_some_and(|name| name.trim().is_empty())
        {
            Some("the name is empty")
        } else {
            match (&device.username, &device.password) {
                (None, None) => None,
                (Some(username), Some(password))
                    if !username.trim().is_empty() && !password.is_empty() =>
                {
                    None
                }
                (Some(_), Some(_)) => Some("the username or the password is empty"),
                _ => Some("username and password come together"),
            }
        };
        if let Some(problem) = problem {
            return Err(invalid(format!(
                "device {number} (`{}`): {problem}",
                device.id
            )));
        }
    }

    let directory = tempfile::Builder::new()
        .prefix("oxvif-serve-")
        .tempdir()
        .map_err(|error| AppError::registry_io(format!("No temporary registry: {error}")))?;
    let registry = RegistryStore::at(directory.path());
    let credentials = Arc::new(MemoryCredentialStore::default());
    let mut devices = Vec::with_capacity(document.devices.len());
    for device in &document.devices {
        let login = match (&device.username, &device.password) {
            (Some(username), Some(password)) => {
                let reference = credential_reference(&device.id);
                credentials.set(&reference, password)?;
                Some((username.clone(), reference))
            }
            _ => None,
        };
        let new_device = NewDevice {
            id: device.id.clone(),
            name: device.name.clone(),
            target: device.target.clone(),
            tags: Vec::new(),
        };
        devices.push((new_device, login));
    }
    // One write: a write per camera takes seconds for a large document.
    registry.add_all(devices)?;
    Ok((Application::with_stores(registry, credentials), directory))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusal(document: &str) -> String {
        match start(document.as_bytes()) {
            Ok(_) => panic!("accepted: {document}"),
            Err(error) => error.to_string(),
        }
    }

    #[test]
    fn cameras_get_their_names_targets_and_logins() {
        let (application, directory) = start(
            br#"{"schema_version":1,"devices":[
                {"id":"gate","target":"192.0.2.21","name":"Gate 4","username":"viewer-31","password":"secret-32"},
                {"id":"yard","target":"https://camera.example:8443/onvif/device_service"}]}"#,
        )
        .unwrap();
        let registry = RegistryStore::at(directory.path());
        let (devices, _) = registry.list().unwrap();
        let rows: Vec<_> = devices
            .iter()
            .map(|device| {
                (
                    device.id.as_str(),
                    device.name.as_str(),
                    device.target.as_str(),
                    device.username.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "gate",
                    "Gate 4",
                    "http://192.0.2.21/onvif/device_service",
                    Some("viewer-31")
                ),
                (
                    "yard",
                    "yard",
                    "https://camera.example:8443/onvif/device_service",
                    None
                ),
            ]
        );
        // The password is in no file of the registry.
        for entry in std::fs::read_dir(directory.path()).unwrap() {
            let content = std::fs::read(entry.unwrap().path()).unwrap_or_default();
            assert!(!String::from_utf8_lossy(&content).contains("secret-32"));
        }
        drop(application);
    }

    #[test]
    fn a_refusal_names_the_device_and_the_cause() {
        let device = |fields: &str| format!(r#"{{"schema_version":1,"devices":[{fields}]}}"#);
        for (document, expected) in [
            (String::new(), "held no document"),
            ("{".into(), "no valid JSON"),
            (r#"{"schema_version":1}"#.into(), "no valid JSON"),
            (
                r#"{"schema_version":2,"devices":[]}"#.into(),
                "unsupported schema_version",
            ),
            (device(""), "expected 1 to 1024 devices"),
            (
                device(r#"{"id":"Gate","target":"192.0.2.1"}"#),
                "device 1 has the invalid id `Gate`",
            ),
            (
                device(r#"{"id":"a","target":"192.0.2.1"},{"id":"a","target":"192.0.2.2"}"#),
                "device 2 (`a`): another device has the same id",
            ),
            (
                device(r#"{"id":"a","target":"ftp://192.0.2.1"}"#),
                "device 1 (`a`): the target is no",
            ),
            (
                device(r#"{"id":"a","target":"192.0.2.1","name":" "}"#),
                "device 1 (`a`): the name is empty",
            ),
            (
                device(r#"{"id":"a","target":"192.0.2.1","username":"viewer"}"#),
                "device 1 (`a`): username and password come together",
            ),
            (
                device(r#"{"id":"a","target":"192.0.2.1","username":"viewer","password":""}"#),
                "device 1 (`a`): the username or the password is empty",
            ),
            (
                device(r#"{"id":"a","target":"192.0.2.1","port":80}"#),
                "no valid JSON",
            ),
        ] {
            let message = refusal(&document);
            assert!(message.contains(expected), "{document}: {message}");
        }
        let oversized = " ".repeat(MAX_SUPPLIED_BYTES + 1);
        assert!(refusal(&oversized).contains("exceeds 4 MiB"));
    }

    #[test]
    fn a_refusal_repeats_no_password() {
        for document in [
            // A JSON error would quote the value that has the wrong type.
            r#"{"schema_version":"hunter-41","devices":[]}"#,
            r#"{"schema_version":1,"devices":[{"id":"a","target":"192.0.2.1","username":7,"password":"hunter-41"}]}"#,
            // A URL error would quote the target.
            r#"{"schema_version":1,"devices":[{"id":"a","target":"http://viewer:hunter-41@192.0.2.1:bad"}]}"#,
            r#"{"schema_version":1,"devices":[{"id":"a","target":"http://viewer:hunter-41@192.0.2.1"}]}"#,
        ] {
            let message = refusal(document);
            assert!(!message.contains("hunter-41"), "{message}");
        }
    }

    #[test]
    fn the_most_devices_are_accepted_and_one_more_is_refused() {
        let document = |count: usize| {
            let devices: Vec<_> = (0..count)
                .map(|index| format!(r#"{{"id":"camera-{index}","target":"192.0.2.1"}}"#))
                .collect();
            format!(
                r#"{{"schema_version":1,"devices":[{}]}}"#,
                devices.join(",")
            )
        };
        let (_application, directory) = start(document(MAX_DEVICES).as_bytes()).unwrap();
        let (devices, _) = RegistryStore::at(directory.path()).list().unwrap();
        assert_eq!(devices.len(), MAX_DEVICES);
        assert!(refusal(&document(MAX_DEVICES + 1)).contains("expected 1 to 1024 devices"));
    }
}
