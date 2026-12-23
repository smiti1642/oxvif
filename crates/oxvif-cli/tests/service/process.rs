//! The `oxvif serve` process: standard streams, environment and files.

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

use oxvif_cli::{NewDevice, RegistryStore};
use serde_json::{Value, json};

use crate::support::{Camera, PASSWORD, TOKEN};

struct Process {
    child: Child,
    ready: Value,
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn command(directory: &Path, arguments: &[&str]) -> Command {
    let token = directory.join("token");
    fs::write(&token, TOKEN).unwrap();
    let temporary = directory.join("temporary");
    fs::create_dir_all(&temporary).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_oxvif"));
    command
        .args(["serve", "--listen", "127.0.0.1:0", "--token-file"])
        .arg(token)
        .args(arguments)
        .env("OXVIF_CONFIG_DIR", directory.join("config"))
        // A killed process cannot remove its temporary registry.
        .env("TMPDIR", &temporary)
        .env("TEMP", &temporary)
        .env("TMP", &temporary)
        .env_remove("OXVIF_USERNAME")
        .env_remove("OXVIF_PASSWORD")
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    command
}

fn start(mut command: Command) -> Process {
    let mut child = command.spawn().unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let ready = serde_json::from_str(&line).unwrap_or_else(|_| panic!("not ready: {line:?}"));
    Process { child, ready }
}

/// Start a service the way a program does that supplies the cameras and stops it.
fn start_hosted(directory: &Path, document: &Value, arguments: &[&str]) -> (Process, ChildStdin) {
    let mut command = command(directory, arguments);
    let mut child = command.stdin(Stdio::piped()).spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(input, "{document}").unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let ready = serde_json::from_str(&line).unwrap_or_else(|_| panic!("not ready: {line:?}"));
    (Process { child, ready }, input)
}

/// The exit code, or `None` for a process that is still running after the limit.
fn exit_code(process: &mut Process, limit: Duration) -> Option<i32> {
    let end = Instant::now() + limit;
    loop {
        match process.child.try_wait().unwrap() {
            Some(status) => return status.code(),
            None if Instant::now() > end => return None,
            None => sleep(Duration::from_millis(20)),
        }
    }
}

/// What a killed or running service leaves in its temporary directory.
fn temporary_files(directory: &Path) -> Vec<String> {
    fs::read_dir(directory.join("temporary"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

async fn get(process: &Process, path: &str) -> Value {
    let url = format!("{}{path}", process.ready["url"].as_str().unwrap());
    let response = reqwest::Client::new().get(url).bearer_auth(TOKEN);
    let text = response.send().await.unwrap().text().await.unwrap();
    serde_json::from_str(&text).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn environment_credentials_reach_no_camera() {
    let camera = Camera::start(None).await;
    let directory = tempfile::tempdir().unwrap();
    let secrets = directory.path().join("secrets");
    fs::create_dir(&secrets).unwrap();
    RegistryStore::at(directory.path().join("config"))
        .add(NewDevice {
            id: "yard".into(),
            name: None,
            target: camera.url(),
            tags: Vec::new(),
        })
        .unwrap();
    let mut service = command(
        directory.path(),
        &["--credentials-dir", secrets.to_str().unwrap()],
    );
    service
        .env("OXVIF_USERNAME", "ambient-11")
        .env("OXVIF_PASSWORD", "ambient-12");
    let service = start(service);
    assert_eq!(service.ready["event"], "ready");
    assert_eq!(service.ready["mode"], "gateway");
    assert_eq!(service.ready["version"], env!("CARGO_PKG_VERSION"));
    let info = get(&service, "/v1/devices/yard/info").await;
    assert_eq!(info["data"]["manufacturer"], "oxvif-mock");
    assert!(!camera.seen().is_empty());
    assert_eq!(camera.logins(), 0);

    // The same variables do reach the camera of a one-shot command.
    let output = Command::new(env!("CARGO_BIN_EXE_oxvif"))
        .args(["--device", "yard", "--non-interactive", "--json", "info"])
        .env("OXVIF_CONFIG_DIR", directory.path().join("config"))
        .env("OXVIF_USERNAME", "ambient-11")
        .env("OXVIF_PASSWORD", "ambient-12")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let commanded = camera.logins();
    assert!(commanded > 0);

    // Files of the directory apply without a restart.
    assert_eq!(
        get(&service, "/v1/devices/yard").await["data"]["has_credentials"],
        false
    );
    fs::write(secrets.join("device.yard"), "from-file-13\n").unwrap();
    fs::write(secrets.join("device.yard.username"), "file-user-14\n").unwrap();
    assert_eq!(
        get(&service, "/v1/devices/yard").await["data"]["has_credentials"],
        true
    );
    assert_eq!(get(&service, "/v1/devices/yard/info").await["ok"], true);
    let seen = camera.seen();
    assert!(seen.last().unwrap().body.contains("file-user-14"));
    assert!(!seen.iter().any(|seen| seen.body.contains("from-file-13")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mock_fleet_needs_little_and_leaves_the_user_registry_alone() {
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("config");
    RegistryStore::at(&config)
        .add(NewDevice {
            id: "real".into(),
            name: None,
            target: "http://192.0.2.7/onvif/device_service".into(),
            tags: Vec::new(),
        })
        .unwrap();
    let contents = |directory: &Path| {
        let mut files: Vec<_> = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .map(|path| (path.clone(), fs::read(path).unwrap_or_default()))
            .collect();
        files.sort();
        files
    };
    let before = contents(&config);
    let manifest = directory.path().join("fleet.toml");
    fs::write(
        &manifest,
        "schema_version = 1\n[[devices]]\nid = \"front\"\n[[devices]]\nid = \"back\"\nmodel = \"Dome-21\"\n",
    )
    .unwrap();
    let manifest = manifest.to_str().unwrap();

    let fleet = start(command(directory.path(), &["--mock", manifest]));
    // A second one can run at the same time, because no port is fixed.
    let _other = start(command(directory.path(), &["--mock", manifest]));
    assert_eq!(fleet.ready["mode"], "mock");
    let list = get(&fleet, "/v1/devices").await;
    let ids: Vec<_> = list["data"]["devices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|device| (device["id"].clone(), device["has_credentials"].clone()))
        .collect();
    assert_eq!(
        ids,
        [("back".into(), true.into()), ("front".into(), true.into())]
    );
    let info = get(&fleet, "/v1/devices/back/info").await;
    assert_eq!(info["data"]["model"], "Dome-21");
    assert_eq!(info["data"]["serial_number"], "MOCK-back");
    assert_eq!(contents(&config), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn certificate_options_lead_to_an_encrypted_service() {
    let directory = tempfile::tempdir().unwrap();
    let certified = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let (chain, key) = (
        directory.path().join("chain.pem"),
        directory.path().join("key.pem"),
    );
    fs::write(&chain, certified.cert.pem()).unwrap();
    fs::write(&key, certified.signing_key.serialize_pem()).unwrap();
    let arguments = [
        "--tls-cert",
        chain.to_str().unwrap(),
        "--tls-key",
        key.to_str().unwrap(),
        "--allow-host",
        "localhost",
    ];
    let service = start(command(directory.path(), &arguments));
    let url = service.ready["url"].as_str().unwrap();
    assert!(url.starts_with("https://localhost:"), "{url}");
    let authority = reqwest::Certificate::from_pem(certified.cert.pem().as_bytes()).unwrap();
    let client = reqwest::Client::builder().add_root_certificate(authority);
    let request = client.build().unwrap().get(format!("{url}/healthz"));
    assert_eq!(request.send().await.unwrap().status(), 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn supplied_cameras_are_served_until_the_starting_program_says_stop() {
    let camera = Camera::start(Some(PASSWORD)).await;
    let directory = tempfile::tempdir().unwrap();
    let document = json!({"schema_version": 1, "devices": [
        {"id": "gate", "name": "Gate 51", "target": camera.url(), "username": "admin", "password": PASSWORD},
        {"id": "open", "target": camera.url()},
    ]});
    let (mut service, mut input) = start_hosted(
        directory.path(),
        &document,
        &["--cameras-stdin", "--control-stdin"],
    );
    assert_eq!(service.ready["mode"], "gateway");
    let list = get(&service, "/v1/devices").await;
    let rows: Vec<_> = list["data"]["devices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|device| {
            (
                device["id"].clone(),
                device["name"].clone(),
                device["has_credentials"].clone(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("gate".into(), "Gate 51".into(), true.into()),
            ("open".into(), "open".into(), false.into())
        ]
    );
    let info = get(&service, "/v1/devices/gate/info").await;
    assert_eq!(info["data"]["manufacturer"], "oxvif-mock");
    assert!(camera.checked_logins() > 0);
    // The camera without a login is asked without one, and refuses.
    let logins = camera.logins();
    let refused = get(&service, "/v1/devices/open/info").await;
    assert_eq!(refused["error"]["reason"], "device_auth_rejected");
    assert_eq!(camera.logins(), logins);

    // The user's registry is not created, and no file holds the password.
    assert!(!directory.path().join("config").exists());
    let registries = temporary_files(directory.path());
    assert_eq!(registries.len(), 1, "{registries:?}");
    assert!(registries[0].starts_with("oxvif-serve-"));
    let registry = directory.path().join("temporary").join(&registries[0]);
    for entry in fs::read_dir(registry).unwrap() {
        let content = fs::read(entry.unwrap().path()).unwrap_or_default();
        assert!(!String::from_utf8_lossy(&content).contains(PASSWORD));
    }

    // A line that is no request to stop changes nothing.
    writeln!(input, "stopped").unwrap();
    assert_eq!(exit_code(&mut service, Duration::from_millis(300)), None);
    writeln!(input, "stop").unwrap();
    assert_eq!(exit_code(&mut service, Duration::from_secs(15)), Some(0));
    assert_eq!(temporary_files(directory.path()), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_service_ends_with_the_program_that_started_it() {
    let directory = tempfile::tempdir().unwrap();
    let document =
        json!({"schema_version": 1, "devices": [{"id": "gate", "target": "192.0.2.61"}]});

    // Without `--control-stdin` the end of the input means nothing.
    let (mut service, input) = start_hosted(directory.path(), &document, &["--cameras-stdin"]);
    drop(input);
    assert_eq!(exit_code(&mut service, Duration::from_millis(500)), None);
    assert_eq!(
        get(&service, "/v1/devices/gate").await["data"]["id"],
        "gate"
    );
    drop(service);

    let (mut service, input) = start_hosted(
        directory.path(),
        &document,
        &["--cameras-stdin", "--control-stdin"],
    );
    assert_eq!(exit_code(&mut service, Duration::from_millis(300)), None);
    drop(input);
    assert_eq!(exit_code(&mut service, Duration::from_secs(15)), Some(0));

    // Registered cameras can be stopped the same way.
    let mut registered = command(directory.path(), &["--control-stdin"]);
    registered.stdin(Stdio::piped());
    let mut registered = start(registered);
    assert_eq!(registered.ready["mode"], "gateway");
    drop(registered.child.stdin.take());
    assert_eq!(exit_code(&mut registered, Duration::from_secs(15)), Some(0));
}

#[test]
fn supplied_cameras_that_are_refused_print_the_cause_but_no_password() {
    let directory = tempfile::tempdir().unwrap();
    let login = |target: &str| {
        json!({"schema_version": 1, "devices": [
            {"id": "gate", "target": target, "username": "viewer", "password": "hunter-71"},
        ]})
        .to_string()
    };
    for (document, expected) in [
        (String::new(), "held no document"),
        (
            login("192.0.2.71").replace("\"devices\"", "\"cameras\""),
            "no valid JSON",
        ),
        (
            login("http://viewer:hunter-71@192.0.2.71"),
            "device 1 (`gate`): the target",
        ),
        (
            login("192.0.2.71").replace("gate", "Gate"),
            "invalid id `Gate`",
        ),
    ] {
        let mut child = command(directory.path(), &["--cameras-stdin", "--json"])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "{document}").unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{document}");
        let text =
            String::from_utf8(output.stdout).unwrap() + &String::from_utf8(output.stderr).unwrap();
        assert!(text.contains(expected), "{document}: {text}");
        assert!(!text.contains("hunter-71"), "{text}");
        assert!(!text.contains("\"ready\""));
    }
    assert_eq!(temporary_files(directory.path()), Vec::<String>::new());
}

#[test]
fn a_service_that_gets_no_cameras_gives_up() {
    let directory = tempfile::tempdir().unwrap();
    let mut child = command(directory.path(), &["--cameras-stdin", "--json"])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The pipe stays open, as it does while a starting program hangs.
    let _input = child.stdin.take().unwrap();
    let started = Instant::now();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    let text =
        String::from_utf8(output.stdout).unwrap() + &String::from_utf8(output.stderr).unwrap();
    assert!(
        text.contains("no document arrived on standard input in time"),
        "{text}"
    );
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn startup_errors_name_the_cause_and_print_no_ready_line() {
    let directory = tempfile::tempdir().unwrap();
    let manifest = directory.path().join("fleet.toml");
    fs::write(
        &manifest,
        "schema_version = 1\n[[devices]]\nid = \"Front\"\n",
    )
    .unwrap();
    let manifest = manifest.to_str().unwrap();
    for (arguments, expected) in [
        (
            vec!["--mock", manifest],
            "device 1 has the invalid id `Front`",
        ),
        (
            vec!["--credentials-dir", "missing-31"],
            "credentials directory",
        ),
        (
            vec!["--mock", manifest, "--credentials-dir", "."],
            "cannot be used with",
        ),
        (vec!["--retries", "2"], "--retries"),
        (vec!["--max-per-device", "0"], "--max-per-device"),
        (vec!["--tls-cert", manifest], "--tls-key"),
        (
            vec!["--tls-cert", manifest, "--tls-key", manifest],
            "no PEM certificate",
        ),
        (vec!["--allow-host", "https://a.example"], "--allow-host"),
        (
            vec!["--cameras-stdin", "--mock", manifest],
            "cannot be used with",
        ),
        (
            vec!["--cameras-stdin", "--credentials-dir", "."],
            "cannot be used with",
        ),
    ] {
        let output = command(directory.path(), &arguments)
            .arg("--json")
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        let text =
            String::from_utf8(output.stdout).unwrap() + &String::from_utf8(output.stderr).unwrap();
        assert!(text.contains(expected), "{arguments:?}: {text}");
        assert!(!text.contains("\"ready\""));
    }
}
