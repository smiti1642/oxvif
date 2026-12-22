//! Accepts connections, encrypts them if asked to, and ends those that only take
//! up a place.

use std::{
    io,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};

use axum::Router;
use hyper::server::conn::http1;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    server::graceful::{GracefulShutdown, Watcher},
    service::TowerToHyperService,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::{OwnedSemaphorePermit, Semaphore},
    task::JoinSet,
    time::{Sleep, sleep, timeout},
};
use tokio_rustls::TlsAcceptor;

/// What a connection may cost before its client has shown the service token.
#[derive(Clone, Copy)]
pub(super) struct Limits {
    /// More connections wait until one ends. Without a limit they could use up the
    /// file handles that the service needs to reach cameras.
    connections: usize,
    /// For the TLS handshake.
    handshake: Duration,
    /// From the start of a connection, or from the last answer, to the end of the next
    /// request's headers. Longer than the 60 seconds that proxies commonly keep an
    /// idle connection, so that they end it and never send into a closed one.
    request: Duration,
    /// A client that takes no data for this long has lost interest or its network.
    stall: Duration,
}

pub(super) const LIMITS: Limits = Limits {
    connections: 512,
    handshake: Duration::from_secs(10),
    request: Duration::from_secs(75),
    stall: Duration::from_secs(30),
};

/// Serve until `stopped`, then let running requests finish. Ends all connections
/// at once when it is dropped.
pub(super) async fn serve(
    mut listener: TcpListener,
    tls: Option<TlsAcceptor>,
    router: Router,
    limits: Limits,
    stopped: impl Future<Output = ()>,
) {
    let places = Arc::new(Semaphore::new(limits.connections));
    let graceful = GracefulShutdown::new();
    let mut connections = JoinSet::new();
    let mut stopped = std::pin::pin!(stopped);
    loop {
        let connection = async {
            let place = places.clone().acquire_owned().await;
            // Retries when accepting fails, for example without a free file handle.
            let (stream, _) = axum::serve::Listener::accept(&mut listener).await;
            (stream, place.ok())
        };
        let (stream, place) = tokio::select! {
            () = &mut stopped => break,
            connection = connection => connection,
        };
        while connections.try_join_next().is_some() {}
        connections.spawn(converse(
            stream,
            place,
            tls.clone(),
            router.clone(),
            limits,
            graceful.watcher(),
        ));
    }
    drop(listener);
    graceful.shutdown().await;
}

async fn converse(
    stream: TcpStream,
    _place: Option<OwnedSemaphorePermit>,
    tls: Option<TlsAcceptor>,
    router: Router,
    limits: Limits,
    watcher: Watcher,
) {
    let stream = Guarded::new(stream, limits.stall);
    match tls {
        None => respond(stream, router, limits, watcher).await,
        Some(tls) => {
            if let Ok(Ok(stream)) = timeout(limits.handshake, tls.accept(stream)).await {
                respond(stream, router, limits, watcher).await;
            }
        }
    }
}

async fn respond<S>(stream: S, router: Router, limits: Limits, watcher: Watcher)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let connection = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(limits.request)
        .serve_connection(TokioIo::new(stream), TowerToHyperService::new(router));
    // An error means that the client or a limit ended the connection.
    let _ = watcher.watch(connection).await;
}

/// A stream whose writes fail when the peer takes nothing for `limit`. Without
/// this, a client that stops reading an event stream keeps it open forever.
struct Guarded<S> {
    stream: S,
    limit: Duration,
    /// Runs while a write waits.
    stalled: Option<Pin<Box<Sleep>>>,
}

impl<S: AsyncWrite + Unpin> Guarded<S> {
    fn new(stream: S, limit: Duration) -> Self {
        Self {
            stream,
            limit,
            stalled: None,
        }
    }

    fn guard<T>(
        &mut self,
        context: &mut Context<'_>,
        write: impl FnOnce(Pin<&mut S>, &mut Context<'_>) -> Poll<io::Result<T>>,
    ) -> Poll<io::Result<T>> {
        let result = write(Pin::new(&mut self.stream), context);
        if result.is_ready() {
            self.stalled = None;
            return result;
        }
        let limit = self.limit;
        self.stalled
            .get_or_insert_with(|| Box::pin(sleep(limit)))
            .as_mut()
            .poll(context)
            .map(|()| Err(io::ErrorKind::TimedOut.into()))
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Guarded<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(context, buffer)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Guarded<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.guard(context, |stream, context| {
            stream.poll_write(context, buffer)
        })
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.guard(context, |stream, context| stream.poll_flush(context))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.guard(context, |stream, context| stream.poll_shutdown(context))
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffers: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        self.guard(context, |stream, context| {
            stream.poll_write_vectored(context, buffers)
        })
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        time::Instant,
    };

    #[tokio::test]
    async fn only_a_peer_that_takes_nothing_is_disconnected() {
        let limit = Duration::from_millis(400);
        let (near, mut far) = tokio::io::duplex(16);
        let mut near = Guarded::new(near, limit);
        // Slow but steady: the whole transfer takes longer than the limit.
        let started = Instant::now();
        let slow_reader = async {
            let mut buffer = [0; 16];
            for _ in 0..8 {
                tokio::time::sleep(limit / 4).await;
                far.read_exact(&mut buffer).await.unwrap();
            }
        };
        let transfer = async { tokio::join!(near.write_all(&[7; 128]), slow_reader).0 };
        let written = tokio::time::timeout(10 * limit, transfer).await;
        written.expect("the transfer stops").unwrap();
        assert!(started.elapsed() > limit);

        let started = Instant::now();
        let blocked = tokio::time::timeout(10 * limit, near.write_all(&[7; 64]));
        let error = blocked.await.expect("the write never ends").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() >= limit);
    }
    /// A service with short limits. The sender stops it.
    async fn start(
        tls: Option<TlsAcceptor>,
        limits: Limits,
    ) -> (std::net::SocketAddr, tokio::sync::oneshot::Sender<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = Router::new().route("/", axum::routing::get(|| async { "answer-81" }));
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        tokio::spawn(serve(listener, tls, router, limits, async {
            let _ = stopped.await;
        }));
        (address, stop)
    }

    /// Send a request and return what arrives until the service ends the connection.
    async fn ask(address: std::net::SocketAddr, request: &str) -> (String, Duration) {
        let mut stream = TcpStream::connect(address).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let started = Instant::now();
        let mut answer = String::new();
        timeout(Duration::from_secs(10), stream.read_to_string(&mut answer))
            .await
            .expect("the connection stays open")
            .unwrap();
        (answer, started.elapsed())
    }

    const REQUEST: &str = "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n";
    const SHORT: Limits = Limits {
        connections: 1,
        handshake: Duration::from_millis(400),
        request: Duration::from_millis(400),
        stall: Duration::from_secs(30),
    };

    #[tokio::test]
    async fn an_unfinished_handshake_ends() {
        use tokio_rustls::rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};
        let certified = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let key = PrivatePkcs8KeyDer::from(certified.signing_key.serialize_der());
        let config = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(vec![certified.cert.der().clone()], key.into())
            .unwrap();
        let limits = Limits {
            request: Duration::from_secs(60),
            ..SHORT
        };
        let (address, _stop) = start(Some(Arc::new(config).into()), limits).await;
        let (answer, elapsed) = ask(address, "").await;
        assert_eq!(answer, "");
        assert!(elapsed >= SHORT.handshake, "{elapsed:?}");
    }

    #[tokio::test]
    async fn a_connection_without_a_request_ends_and_makes_room() {
        let (address, stop) = start(None, SHORT).await;
        // Nothing, half a request, and nothing more after an answer.
        for request in ["", "GET / HTTP/1.1\r\nHost:", REQUEST] {
            let (answer, elapsed) = ask(address, request).await;
            assert_eq!(answer.contains("answer-81"), request == REQUEST, "{answer}");
            assert!(elapsed >= SHORT.request, "{request}: {elapsed:?}");
        }

        // There is one place, so the second connection waits for the first.
        let _idle = TcpStream::connect(address).await.unwrap();
        sleep(SHORT.request / 4).await;
        let started = Instant::now();
        let mut second = TcpStream::connect(address).await.unwrap();
        second.write_all(REQUEST.as_bytes()).await.unwrap();
        let mut first_byte = [0];
        let read = timeout(Duration::from_secs(10), second.read_exact(&mut first_byte));
        read.await.expect("no place becomes free").unwrap();
        assert!(started.elapsed() >= SHORT.request / 2);

        drop(second);
        stop.send(()).unwrap();
        while TcpStream::connect(address).await.is_ok() {
            sleep(Duration::from_millis(20)).await;
        }
    }
}
