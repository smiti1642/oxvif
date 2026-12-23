//! Process side of `oxvif serve`: files, standard streams and signals.

use std::{
    future::pending,
    io::{self, BufRead, Read, Write},
    net::SocketAddr,
    path::PathBuf,
    sync::Arc,
    thread,
    time::Duration,
};

use clap::Args;
use oxvif_cli::{
    AppError, Application, DirectoryCredentialStore, ExecutionOptions, RegistryStore,
    serve::{
        Cameras, Certificate, Encryption, MAX_SUPPLIED_BYTES, ServeOptions, Server, load_token,
    },
};
use tokio::{sync::oneshot, time::timeout};
use zeroize::Zeroizing;

/// A program that starts the service writes the cameras before or right after.
const SUPPLIED_CAMERAS_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Args, Debug)]
pub(crate) struct ServeArgs {
    /// File holding the service token: at least 16 visible ASCII characters on one line.
    #[arg(long, value_name = "FILE")]
    token_file: PathBuf,
    /// Address and port to listen on; port 0 selects a free port. Beyond loopback, encryption and --allow-host are required.
    #[arg(long, default_value = "127.0.0.1:8787")]
    listen: SocketAddr,
    /// Encrypt connections with this PEM certificate chain.
    #[arg(long, value_name = "FILE", requires = "tls_key")]
    tls_cert: Option<PathBuf>,
    /// Unencrypted PEM private key of the certificate.
    #[arg(long, value_name = "FILE", requires = "tls_cert")]
    tls_key: Option<PathBuf>,
    /// State that a reverse proxy encrypts the connections of clients; the service itself then uses plain HTTP.
    #[arg(long, conflicts_with = "tls_cert")]
    behind_tls_proxy: bool,
    /// Accept requests for this host name or IP address besides loopback ones; repeat for more.
    #[arg(long = "allow-host", value_name = "HOST")]
    allowed_hosts: Vec<String>,
    /// Read camera passwords from files in this directory instead of the operating-system credential store; oxvif never writes there.
    #[arg(long, value_name = "DIR", conflicts_with = "mock")]
    credentials_dir: Option<PathBuf>,
    /// Serve the simulated cameras of this TOML manifest instead of registered cameras.
    #[arg(long, value_name = "MANIFEST")]
    mock: Option<PathBuf>,
    /// Serve the cameras of one JSON document on the first line of standard input, with their logins, instead of registered cameras.
    #[arg(long, conflicts_with_all = ["mock", "credentials_dir"])]
    cameras_stdin: bool,
    /// Also stop on a "stop" line or EOF on standard input.
    #[arg(long)]
    control_stdin: bool,
    /// Limit simultaneous requests to one camera.
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u8).range(1..=16))]
    max_per_device: u8,
    /// Limit simultaneous requests to all cameras.
    #[arg(long, default_value_t = 32, value_parser = clap::value_parser!(u16).range(1..=256))]
    max_concurrent: u16,
}

/// Run the service until the process is asked to stop.
pub(crate) async fn run(arguments: &ServeArgs, options: ExecutionOptions) -> Result<(), AppError> {
    let token = load_token(&arguments.token_file)?;
    let encryption = match (&arguments.tls_cert, &arguments.tls_key) {
        (Some(chain), Some(key)) => Encryption::Certificate(Certificate::load(chain, key)?),
        _ if arguments.behind_tls_proxy => Encryption::Proxy,
        _ => Encryption::None,
    };
    // Installed first: a parent may stop the service while it is starting.
    let stop = stop_requested()
        .map_err(|error| AppError::internal(format!("Cannot watch for signals: {error}")))?;
    let mut input = StandardInput::read(arguments.cameras_stdin, arguments.control_stdin)
        .map_err(|error| AppError::internal(format!("Cannot read standard input: {error}")))?;
    let cameras = match (&arguments.mock, &arguments.credentials_dir) {
        _ if arguments.cameras_stdin => Cameras::supplied(&input.cameras().await?)?,
        (Some(manifest), _) => Cameras::mock(manifest).await?,
        (None, Some(directory)) => Cameras::registered(Application::with_stores(
            RegistryStore::system()?,
            Arc::new(DirectoryCredentialStore::open(directory)?),
        )),
        (None, None) => Cameras::registered(Application::system()?),
    };
    let log: Option<oxvif_cli::serve::LogSink> =
        (!options.quiet).then(|| Arc::new(|line: &str| print_line(io::stderr(), line)) as _);
    let server = Server::start(
        cameras,
        options,
        ServeOptions {
            listen: arguments.listen,
            encryption,
            allowed_hosts: arguments.allowed_hosts.clone(),
            token,
            max_per_device: arguments.max_per_device.into(),
            max_concurrent: arguments.max_concurrent.into(),
            log,
        },
    )
    .await?;
    if server.exposes_mock_cameras() {
        print_line(
            io::stderr(),
            "WARNING: the simulated cameras accept any login and are reachable beyond loopback. Use an isolated lab network.",
        );
    }
    print_line(io::stdout(), &server.ready_line());
    tokio::select! {
        () = stop => {}
        () = input.stopped() => {}
    }
    server.shutdown().await
}

/// What the starting program sends on standard input: first the cameras, then
/// the request to stop.
struct StandardInput {
    cameras: Option<oneshot::Receiver<io::Result<Zeroizing<Vec<u8>>>>>,
    stop: Option<oneshot::Receiver<()>>,
}

impl StandardInput {
    fn read(cameras: bool, control: bool) -> io::Result<Self> {
        let (cameras, document) = cameras.then(oneshot::channel).unzip();
        let (stopped, stop) = control.then(oneshot::channel).unzip();
        if cameras.is_some() || stopped.is_some() {
            // A blocking read must not keep the runtime alive when the service
            // ends for another reason and the parent still holds the pipe.
            thread::Builder::new()
                .name("oxvif-serve-input".into())
                .spawn(move || {
                    let mut input = io::stdin().lock();
                    if let Some(cameras) = cameras {
                        let mut line = Zeroizing::new(Vec::new());
                        let result = (&mut input)
                            .take(MAX_SUPPLIED_BYTES as u64 + 1)
                            .read_until(b'\n', &mut line);
                        let _ = cameras.send(result.map(|_| line));
                    }
                    if let Some(stopped) = stopped {
                        crate::watch_output::read_control(input);
                        let _ = stopped.send(());
                    }
                })?;
        }
        Ok(Self {
            cameras: document,
            stop,
        })
    }

    /// The first line. Only for a service that was started to read it.
    async fn cameras(&mut self) -> Result<Zeroizing<Vec<u8>>, AppError> {
        let refuse = |cause| AppError::invalid_argument(format!("Supplied cameras: {cause}."));
        let Some(document) = self.cameras.take() else {
            return Err(refuse("standard input is not read"));
        };
        match timeout(SUPPLIED_CAMERAS_TIMEOUT, document).await {
            Ok(Ok(Ok(document))) => Ok(document),
            Ok(_) => Err(refuse("standard input could not be read")),
            Err(_) => Err(refuse("no document arrived on standard input in time")),
        }
    }

    /// Ends when the starting program asks to stop, or never without `--control-stdin`.
    async fn stopped(self) {
        match self.stop {
            Some(stop) => {
                let _ = stop.await;
            }
            None => pending().await,
        }
    }
}

/// Write a whole line at once. The service keeps running when nobody reads it.
fn print_line(mut stream: impl Write, line: &str) {
    let _ = stream
        .write_all(format!("{line}\n").as_bytes())
        .and_then(|()| stream.flush());
}

#[cfg(unix)]
fn stop_requested() -> io::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
    })
}

#[cfg(windows)]
fn stop_requested() -> io::Result<impl Future<Output = ()>> {
    use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close, ctrl_shutdown};
    let mut interrupt = ctrl_c()?;
    let mut terminate = ctrl_break()?;
    let mut close = ctrl_close()?;
    let mut shutdown = ctrl_shutdown()?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
            _ = close.recv() => {}
            _ = shutdown.recv() => {}
        }
    })
}
