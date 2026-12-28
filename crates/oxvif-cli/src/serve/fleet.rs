//! Simulated cameras described by a TOML manifest.

use std::{
    collections::HashSet,
    fs::File,
    io::Read,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use oxvif::mock::{DeviceState, Fleet, MockServer};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use url::Url;

use super::contract::Failure;
use crate::{
    AppError, Application, CredentialStore, ErrorCode, MemoryCredentialStore, NewDevice,
    RegistryStore, credential_reference, validate_device_id,
};

pub(super) const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_DEVICES: usize = 256;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: u32,
    #[serde(default = "loopback")]
    bind_ip: Ipv4Addr,
    advertise_ip: Option<Ipv4Addr>,
    #[serde(default)]
    discovery: bool,
    discovery_interface: Option<Ipv4Addr>,
    devices: Vec<Device>,
}

/// Only `id` is required. An omitted identity field keeps the value of
/// `state_file`, or gets a default that is stable across runs.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Device {
    id: String,
    uuid: Option<String>,
    /// Port 0 selects a free port, so that fleets can run side by side.
    #[serde(default)]
    port: u16,
    name: Option<String>,
    manufacturer: Option<String>,
    model: Option<String>,
    serial_number: Option<String>,
    scopes: Option<Vec<String>>,
    state_file: Option<PathBuf>,
    /// Port 0 selects a free port for RTSP, which serves the video.
    #[serde(default)]
    rtsp_port: u16,
    /// A file whose video track plays in place of the test picture.
    video_file: Option<PathBuf>,
}

/// A device that is ready to start.
struct Member {
    id: String,
    name: String,
    endpoint: String,
    port: u16,
    rtsp_port: u16,
    video_file: Option<PathBuf>,
    state: DeviceState,
}

const fn loopback() -> Ipv4Addr {
    Ipv4Addr::LOCALHOST
}

/// An endpoint ID that stays the same whenever the same device ID starts.
fn derived_uuid(id: &str) -> String {
    let digest = Sha256::digest(format!("oxvif mock device {id}"));
    let hex: String = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    // Version 8 (custom) and the RFC 9562 variant.
    format!(
        "{}-{}-8{}-8{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[13..16],
        &hex[17..20],
        &hex[20..]
    )
}

fn is_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| {
            if [8, 13, 18, 23].contains(&index) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

fn is_identity(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 256 && !value.chars().any(char::is_control)
}

fn is_scope(value: &str) -> bool {
    value.len() <= 512
        && !value.chars().any(|c| c.is_whitespace() || c.is_control())
        && Url::parse(value).is_ok()
}

fn read_bounded(path: &Path) -> Result<String, String> {
    let mut content = String::new();
    File::open(path)
        .and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_string(&mut content))
        .map_err(|error| format!("cannot read `{}`: {}", path.display(), error.kind()))?;
    if content.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("`{}` exceeds 4 MiB", path.display()));
    }
    Ok(content)
}

/// Parse a device state. TOML errors quote source lines, which can hold test
/// credentials, so they are not repeated.
pub(super) fn parse_state(source: &str) -> Result<DeviceState, String> {
    toml::from_str(source).map_err(|_| "invalid device state TOML".to_owned())
}

impl Manifest {
    fn load(path: &Path) -> Result<Self, String> {
        let source = read_bounded(path)?;
        toml::from_str(&source).map_err(|error: toml::de::Error| {
            let line = error
                .span()
                .and_then(|span| source.get(..span.start))
                .map_or(1, |before| before.matches('\n').count() + 1);
            format!("invalid fleet manifest near line {line}; check field names and TOML syntax")
        })
    }

    fn validate_network(&self) -> Result<(), String> {
        let advertised = self.advertise_ip.unwrap_or(self.bind_ip);
        if advertised.is_unspecified() {
            return Err("bind_ip 0.0.0.0 requires a concrete advertise_ip".into());
        }
        if self.discovery {
            if self.discovery_interface != Some(advertised) || advertised.is_loopback() {
                return Err(
                    "discovery requires discovery_interface equal to the non-loopback advertise_ip"
                        .into(),
                );
            }
        } else if self.discovery_interface.is_some() {
            return Err("discovery_interface requires discovery = true".into());
        }
        Ok(())
    }

    fn prepare(self, directory: &Path) -> Result<Vec<Member>, String> {
        if self.schema_version != 1 {
            return Err("unsupported schema_version; expected 1".into());
        }
        if !(1..=MAX_DEVICES).contains(&self.devices.len()) {
            return Err(format!("a fleet has 1 to {MAX_DEVICES} devices"));
        }
        self.validate_network()?;
        let (mut ids, mut uuids) = (HashSet::new(), HashSet::new());
        let (mut ports, mut serials) = (HashSet::new(), HashSet::new());
        let mut members = Vec::with_capacity(self.devices.len());
        for (index, device) in self.devices.into_iter().enumerate() {
            let number = index + 1;
            // The registry rule applies, because the ID becomes a registry ID.
            if validate_device_id(&device.id).is_err() {
                return Err(format!(
                    "device {number} has the invalid id `{}`; expected [a-z0-9][a-z0-9_-]*",
                    device.id.escape_debug()
                ));
            }
            let member = device
                .prepare(directory)
                .map_err(|(id, message)| format!("device {number} (`{id}`): {message}"))?;
            let duplicate = if !ids.insert(member.id.clone()) {
                Some("id")
            } else if !uuids.insert(member.endpoint.clone()) {
                Some("uuid")
            } else if member.port != 0 && !ports.insert(member.port) {
                Some("port")
            // HTTP and RTSP are both TCP on one address.
            } else if member.rtsp_port != 0 && !ports.insert(member.rtsp_port) {
                Some("rtsp_port")
            } else if !serials.insert(member.state.info.serial_number.clone()) {
                Some("serial_number")
            } else {
                None
            };
            if let Some(field) = duplicate {
                return Err(format!(
                    "device {number} (`{}`): another device has the same {field}",
                    member.id
                ));
            }
            members.push(member);
        }
        Ok(members)
    }
}

impl Device {
    fn prepare(self, directory: &Path) -> Result<Member, (String, String)> {
        let id = self.id.clone();
        self.build(directory).map_err(|message| (id, message))
    }

    fn build(self, directory: &Path) -> Result<Member, String> {
        let uuid = self.uuid.unwrap_or_else(|| derived_uuid(&self.id));
        if !is_uuid(&uuid) {
            return Err("invalid uuid".into());
        }
        if self.rtsp_port != 0 && self.rtsp_port == self.port {
            return Err("port and rtsp_port are the same".into());
        }
        let from_file = self.state_file.is_some();
        let mut state = match &self.state_file {
            Some(file) => parse_state(&read_bounded(&directory.join(file))?)?,
            None => {
                let mut state = DeviceState::default();
                state.info.manufacturer = "oxvif-mock".into();
                state.info.model = "MockCamera".into();
                state.info.serial_number = format!("MOCK-{}", self.id);
                state.scopes = Vec::new();
                state
            }
        };
        state.hostname.clone_from(&self.id);
        for (field, value) in [
            (&mut state.info.manufacturer, self.manufacturer),
            (&mut state.info.model, self.model),
            (&mut state.info.serial_number, self.serial_number),
        ] {
            if let Some(value) = value {
                *field = value;
            }
        }
        if let Some(scopes) = self.scopes {
            if scopes.len() > 16 {
                return Err("more than 16 scopes".into());
            }
            state.scopes = scopes;
        }
        let name = self.name.clone().unwrap_or_else(|| self.id.clone());
        if [
            &name,
            &state.info.manufacturer,
            &state.info.model,
            &state.info.serial_number,
        ]
        .into_iter()
        .any(|value| !is_identity(value))
        {
            return Err(
                "name, manufacturer, model and serial_number need 1 to 256 bytes without control characters"
                    .into(),
            );
        }
        if self.name.is_some() || !from_file {
            let mut scope = Url::parse("onvif://www.onvif.org/name/").map_err(|e| e.to_string())?;
            scope
                .path_segments_mut()
                .map_err(|()| "invalid scope base")?
                .pop_if_empty()
                .push(&name);
            state.scopes.push(scope.to_string());
        }
        if state.scopes.iter().any(|scope| !is_scope(scope)) {
            return Err("scopes must be absolute URIs of at most 512 bytes without spaces".into());
        }
        Ok(Member {
            id: self.id,
            name,
            endpoint: format!("urn:uuid:{}", uuid.to_ascii_lowercase()),
            port: self.port,
            rtsp_port: self.rtsp_port,
            video_file: self.video_file.map(|file| directory.join(file)),
            state,
        })
    }
}

/// Running simulated cameras with a registry and credentials of their own.
pub(super) struct MockFleet {
    /// `None` once stopped. The lock also keeps control operations apart.
    running: Mutex<Option<Running>>,
    members: Vec<Member>,
    registry: RegistryStore,
    credentials: Arc<MemoryCredentialStore>,
    exposed: bool,
}

struct Running {
    fleet: Fleet,
    /// The login that the registry holds for each member.
    logins: Vec<Option<(String, String)>>,
    /// Holds the temporary registry; removed when the fleet stops.
    _registry: TempDir,
}

impl MockFleet {
    pub(super) async fn start(path: &Path) -> Result<(Self, Application), AppError> {
        let invalid =
            |message: String| AppError::invalid_argument(format!("Mock fleet: {message}"));
        let manifest = Manifest::load(path).map_err(invalid)?;
        let (bind_ip, advertise_ip) = (manifest.bind_ip, manifest.advertise_ip);
        let discovery_interface = manifest.discovery_interface;
        let members = manifest
            .prepare(path.parent().unwrap_or(Path::new(".")))
            .map_err(invalid)?;

        let mut builder = Fleet::builder();
        if let Some(interface) = discovery_interface {
            builder = builder.discoverable(interface);
        }
        for member in &members {
            let mut server = MockServer::builder()
                .port(member.port)
                .rtsp_port(member.rtsp_port)
                .bind_ip(bind_ip)
                .record_requests(true)
                .initial_state(member.state.clone());
            if let Some(ip) = advertise_ip {
                server = server.advertise_ip(ip);
            }
            if let Some(file) = &member.video_file {
                server = server.video_file(file);
            }
            builder = builder.member(server, member.endpoint.clone(), member.state.scopes.clone());
        }
        let fleet = builder
            .start()
            .await
            .map_err(|error| invalid(format!("startup failed: {error}")))?;

        let directory = tempfile::Builder::new()
            .prefix("oxvif-mock-")
            .tempdir()
            .map_err(|error| AppError::registry_io(format!("No temporary registry: {error}")))?;
        let registry = RegistryStore::at(directory.path());
        for (member, server) in members.iter().zip(fleet.devices()) {
            registry.add(NewDevice {
                id: member.id.clone(),
                name: Some(member.name.clone()),
                target: server.device_url().to_owned(),
                tags: Vec::new(),
            })?;
        }
        let fleet = Self {
            running: Mutex::new(Some(Running {
                fleet,
                logins: vec![None; members.len()],
                _registry: directory,
            })),
            members,
            registry,
            credentials: Arc::default(),
            exposed: !bind_ip.is_loopback(),
        };
        if let Some(running) = &mut *fleet.running() {
            for (index, member) in fleet.members.iter().enumerate() {
                fleet.register_login(running, index, &member.state)?;
            }
        }
        let application =
            Application::with_stores(fleet.registry.clone(), fleet.credentials.clone());
        Ok((fleet, application))
    }

    pub(super) const fn is_exposed(&self) -> bool {
        self.exposed
    }

    fn running(&self) -> MutexGuard<'_, Option<Running>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn member(&self, id: &str) -> Result<usize, Failure> {
        self.members
            .iter()
            .position(|member| member.id == id)
            .ok_or(Failure::DeviceNotFound)
    }

    pub(super) fn on_device<T>(
        &self,
        id: &str,
        operation: impl FnOnce(&MockServer) -> T,
    ) -> Result<T, Failure> {
        let index = self.member(id)?;
        let running = self.running();
        let running = running.as_ref().ok_or(STOPPED)?;
        Ok(operation(&running.fleet.devices()[index]))
    }

    /// Give a camera another state, and the registry the login that goes with it.
    pub(super) fn set_state(&self, id: &str, state: DeviceState) -> Result<(), Failure> {
        let index = self.member(id)?;
        let mut running = self.running();
        let running = running.as_mut().ok_or(STOPPED)?;
        self.register_login(running, index, &state)?;
        running.fleet.devices()[index].device().replace(state);
        Ok(())
    }

    /// Return every camera to its state at startup.
    pub(super) fn reset(&self) -> Result<(), Failure> {
        let mut running = self.running();
        let running = running.as_mut().ok_or(STOPPED)?;
        for (index, member) in self.members.iter().enumerate() {
            self.register_login(running, index, &member.state)?;
            let server = &running.fleet.devices()[index];
            server.device().replace(member.state.clone());
            server.clear_faults();
            server.clear_requests();
        }
        Ok(())
    }

    /// Use the first administrator of the simulated camera, if it has one.
    fn register_login(
        &self,
        running: &mut Running,
        index: usize,
        state: &DeviceState,
    ) -> Result<(), AppError> {
        let login = state
            .users
            .iter()
            .find(|user| user.level == "Administrator" && !user.password.is_empty())
            .map(|user| (user.username.clone(), user.password.clone()));
        if running.logins[index] == login {
            return Ok(());
        }
        let id = &self.members[index].id;
        match &login {
            Some((username, password)) => {
                let reference = credential_reference(id);
                self.credentials.set(&reference, password)?;
                self.registry.set_credentials(id, username, &reference)?;
            }
            None => {
                self.registry.clear_credentials(id)?;
            }
        }
        running.logins[index] = login;
        Ok(())
    }

    pub(super) async fn shutdown(&self) -> Result<(), AppError> {
        let Some(running) = self.running().take() else {
            return Ok(());
        };
        running
            .fleet
            .shutdown()
            .await
            .map_err(|error| AppError::internal(format!("Mock fleet shutdown failed: {error}")))
    }
}

const STOPPED: Failure = Failure::Service(ErrorCode::Internal);

#[cfg(test)]
mod tests {
    use super::*;

    fn prepare(source: &str) -> Result<Vec<Member>, String> {
        prepare_in(tempfile::tempdir().unwrap().path(), source)
    }

    fn prepare_in(directory: &Path, source: &str) -> Result<Vec<Member>, String> {
        let path = directory.join("fleet.toml");
        std::fs::write(&path, source).unwrap();
        Manifest::load(&path)?.prepare(directory)
    }

    #[test]
    fn an_id_is_enough_and_gives_a_stable_distinct_identity() {
        let source = "schema_version = 1\n[[devices]]\nid = 'front'\n[[devices]]\nid = 'back'\nname = 'Back door'\n";
        let members = prepare(source).unwrap();
        let again = prepare(source).unwrap();
        assert_eq!(members[0].endpoint, again[0].endpoint);
        assert_ne!(members[0].endpoint, members[1].endpoint);
        assert!(is_uuid(&members[0].endpoint["urn:uuid:".len()..]));
        for (member, id, name, scope) in [
            (&members[0], "front", "front", "name/front"),
            (&members[1], "back", "Back door", "name/Back%20door"),
        ] {
            assert_eq!((&*member.id, &*member.name, member.port), (id, name, 0));
            assert_eq!(member.state.hostname, id);
            assert_eq!(member.state.info.serial_number, format!("MOCK-{id}"));
            assert_eq!(
                member.state.scopes,
                [format!("onvif://www.onvif.org/{scope}")]
            );
        }
    }

    #[test]
    fn a_state_file_keeps_what_the_manifest_does_not_set() {
        let directory = tempfile::tempdir().unwrap();
        let mut state = DeviceState::default();
        state.info.model = "FromFile-11".into();
        state.info.serial_number = "FILE-12".into();
        state.timezone = "UTC+08:00".into();
        let state_path = directory.path().join("state.toml");
        std::fs::write(&state_path, toml::to_string(&state).unwrap()).unwrap();
        let source = "schema_version = 1\n[[devices]]\nid = 'yard'\nmanufacturer = 'Maker-13'\nstate_file = 'state.toml'\n";
        let members = prepare_in(directory.path(), source).unwrap();
        let info = &members[0].state.info;
        assert_eq!(
            [&*info.manufacturer, &*info.model, &*info.serial_number],
            ["Maker-13", "FromFile-11", "FILE-12"]
        );
        assert_eq!(members[0].state.timezone, "UTC+08:00");
        assert_eq!(members[0].state.scopes, state.scopes);

        // Neither error quotes the source, which can hold a password.
        std::fs::write(&state_path, "password-14 = [").unwrap();
        let error = prepare_in(directory.path(), source).err().unwrap();
        assert_eq!(error, "device 1 (`yard`): invalid device state TOML");
        let broken = "schema_version = 1\n[[devices]]\nid = 'yard'\npassword = 'secret-15'\n";
        let error = prepare(broken).err().unwrap();
        assert!(error.contains("near line 4") && !error.contains("secret-15"));
    }

    #[test]
    fn a_device_names_its_rtsp_port_and_its_video_file() {
        let directory = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let absolute = elsewhere.path().join("gate-32.mov");
        let source = format!(
            "schema_version = 1\n[[devices]]\nid = 'yard'\nrtsp_port = 18554\nvideo_file = 'films/yard-31.mp4'\n\
             [[devices]]\nid = 'gate'\nvideo_file = '{}'\n[[devices]]\nid = 'hall'\n",
            absolute.display()
        );
        let members = prepare_in(directory.path(), &source).unwrap();
        let video = |member: &Member| (member.rtsp_port, member.video_file.clone());
        // A relative path starts at the manifest, like `state_file`.
        let relative = directory.path().join("films/yard-31.mp4");
        assert_eq!(video(&members[0]), (18554, Some(relative)));
        assert_eq!(video(&members[1]), (0, Some(absolute)));
        assert_eq!(video(&members[2]), (0, None));
    }

    #[test]
    fn problems_are_reported_with_the_device_that_has_them() {
        let two = |first: &str, second: &str| {
            format!(
                "schema_version = 1\n[[devices]]\nid = 'a'\n{first}\n[[devices]]\nid = 'b'\n{second}\n"
            )
        };
        let uuid = "uuid = 'AAAAAAAA-0000-4000-8000-000000000001'";
        for (source, expected) in [
            (
                two("", "").replace("'b'", "'a'"),
                "(`a`): another device has the same id",
            ),
            (
                two("", "").replace("'b'", "'B'"),
                "device 2 has the invalid id `B`",
            ),
            (
                two(uuid, &uuid.to_lowercase()),
                "(`b`): another device has the same uuid",
            ),
            (
                two("port = 18080", "port = 18080"),
                "(`b`): another device has the same port",
            ),
            (
                two("rtsp_port = 18554", "rtsp_port = 18554"),
                "(`b`): another device has the same rtsp_port",
            ),
            // HTTP and RTSP ports are taken from one set of TCP ports.
            (
                two("port = 18080", "rtsp_port = 18080"),
                "(`b`): another device has the same rtsp_port",
            ),
            (
                two("rtsp_port = 18080", "port = 18080"),
                "(`b`): another device has the same port",
            ),
            (
                two("", "port = 18080\nrtsp_port = 18080"),
                "(`b`): port and rtsp_port are the same",
            ),
            (
                two("serial_number = 's'", "serial_number = 's'"),
                "(`b`): another device has the same serial_number",
            ),
            (two("", "uuid = 'no'"), "(`b`): invalid uuid"),
            (two("", "scopes = ['no uri']"), "(`b`): scopes must be"),
            (two("", "name = ''"), "(`b`): name, manufacturer"),
            (two("", "state_file = 'absent'"), "(`b`): cannot read"),
            ("schema_version = 2\ndevices = []".into(), "schema_version"),
            ("schema_version = 1\ndevices = []".into(), "1 to 256"),
            (
                format!("bind_ip = '0.0.0.0'\n{}", two("", "")),
                "requires a concrete advertise_ip",
            ),
            (
                format!("discovery = true\n{}", two("", "")),
                "non-loopback advertise_ip",
            ),
            (
                format!("discovery_interface = '127.0.0.1'\n{}", two("", "")),
                "requires discovery = true",
            ),
        ] {
            let error = prepare(&source).err().unwrap();
            assert!(error.contains(expected), "{expected}: {error}");
        }
    }
}
