//! The `oxvif serve` process: standard streams, environment and files.

use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
};

use oxvif_cli::{NewDevice, RegistryStore};
use serde_json::Value;

use crate::support::{Camera, TOKEN};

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
