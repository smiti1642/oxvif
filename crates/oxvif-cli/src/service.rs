//! Process side of `oxvif serve`: files, standard streams and signals.

use std::{
    io::{self, Write},
    net::SocketAddr,
    path::Path,
    sync::Arc,
};

use oxvif_cli::{
    AppError, Application, DirectoryCredentialStore, ExecutionOptions, RegistryStore,
    serve::{Cameras, ServeOptions, Server, load_token},
};

pub(crate) struct Settings<'a> {
    pub(crate) token_file: &'a Path,
    pub(crate) listen: SocketAddr,
    pub(crate) credentials_dir: Option<&'a Path>,
    pub(crate) mock: Option<&'a Path>,
    pub(crate) max_per_device: usize,
    pub(crate) max_concurrent: usize,
}

/// Run the service until the process is asked to stop.
pub(crate) async fn run(settings: Settings<'_>, options: ExecutionOptions) -> Result<(), AppError> {
    let token = load_token(settings.token_file)?;
    // Installed first: a parent may stop the service while it is starting.
    let stop = stop_requested()
        .map_err(|error| AppError::internal(format!("Cannot watch for signals: {error}")))?;
    let cameras = match (settings.mock, settings.credentials_dir) {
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
            listen: settings.listen,
            token,
            max_per_device: settings.max_per_device,
            max_concurrent: settings.max_concurrent,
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
    stop.await;
    server.shutdown().await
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
