//! The RTSP server of a mock camera.
//!
//! Every profile has its own address,
//! `rtsp://<host>:<port>/mock/stream/<ProfileToken>`. Video goes over the RTSP
//! connection itself (interleaved, RFC 2326 section 10.12) or in UDP datagrams
//! to the address the connection comes from, as the client asks. Beside the
//! video a stream reports on itself (RTCP sender reports).
//!
//! Each playing connection has its own picture and its own encoder, or its own
//! place in the file, so each starts with a key picture and none waits for
//! another.
//!
//! A camera that asks for a login asks for it here too: Digest, from any of
//! its users.

use std::{
    fmt::Write as _,
    fs::File,
    net::IpAddr,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use digest_auth::{AuthContext, AuthorizationHeader, HttpMethod};
use reqwest::Url;
use rtsp_types::{
    Message, Method, ParseError, Request, Response, StatusCode, Version,
    headers::{self, RtpLowerTransport, RtpProfile, Transport, Transports},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
    task::{JoinHandle, JoinSet, spawn_blocking},
    time::{Instant, sleep, sleep_until, timeout},
};

use super::{
    Codec, Setup, Source,
    h264::{Encoder, Frame, NAL_TYPE},
    mp4::Movie,
    picture::Picture,
    rtp::{self, Packetizer},
};
use crate::mock::services::media::STREAM_PATH;

/// The one track of a stream. Its address is that of the stream, then this.
const TRACK: &str = "track1";
const SERVER: &str = "oxvif-mock";
const METHODS: &str =
    "OPTIONS, DESCRIBE, SETUP, PLAY, PAUSE, TEARDOWN, GET_PARAMETER, SET_PARAMETER";
/// The most a client may send before a message is complete.
const MESSAGE_BYTES: usize = 80 * 1024;
/// Connections served at once. A further one is closed as it arrives.
const CONNECTIONS: usize = 64;
/// A connection that is not playing is closed after this long without a
/// request. One that plays over UDP is closed after this long without a
/// request or a report from the client, which is all that shows it is there.
const IDLE: Duration = Duration::from_secs(60);
/// A playing stream reports on itself this often.
const REPORT_EVERY: Duration = Duration::from_secs(5);
/// A pair of UDP ports is looked for this many times.
const PAIR_ATTEMPTS: usize = 16;
/// A client that does not take what it is sent is dropped after this long.
const STALLED: Duration = Duration::from_secs(10);
/// The wait after a failed accept, which most often means no sockets are left.
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);
/// What an interleaved frame starts with, before the channel and the length.
const INTERLEAVED: u8 = b'$';

/// Finds what the stream of a profile is made from: `None` when the profile
/// has no stream.
pub(crate) type Lookup = Arc<dyn Fn(&str) -> Option<Source> + Send + Sync>;

/// Finds the password of a user: `None` when the camera has no such user.
pub(crate) type Logins = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// The listening server. Dropping it closes every connection.
pub(crate) struct Server {
    task: JoinHandle<()>,
}

impl Server {
    /// With `logins`, every request but `OPTIONS` needs the login of a user.
    pub(crate) fn spawn(listener: TcpListener, lookup: Lookup, logins: Option<Logins>) -> Self {
        Self {
            task: tokio::spawn(accept(listener, lookup, logins)),
        }
    }
}

impl Server {
    /// Stop listening, and wait until the port is free again.
    pub(crate) async fn shutdown(mut self) {
        self.task.abort();
        let _ = (&mut self.task).await;
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn accept(listener: TcpListener, lookup: Lookup, logins: Option<Logins>) {
    // Dropped with this task, and that ends every connection.
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((socket, _)) if connections.len() < CONNECTIONS => {
                    // A picture is written whole. Waiting to fill a segment
                    // would only hold its last packet back.
                    let _ = socket.set_nodelay(true);
                    connections.spawn(serve(socket, lookup.clone(), logins.clone(), IDLE));
                }
                Ok(_) => {}
                Err(_) => sleep(ACCEPT_PAUSE).await,
            },
            Some(_) = connections.join_next() => {}
        }
    }
}

/// Serve one connection until it ends, with `patience` for a client that is
/// not heard from. `None` is how every path out of it ends: there is nobody
/// to report an error to.
async fn serve(
    mut socket: TcpStream,
    lookup: Lookup,
    logins: Option<Logins>,
    patience: Duration,
) -> Option<()> {
    let mut connection = Connection {
        lookup,
        logins,
        patience,
        nonce: format!("{:032x}", rand::random::<u128>()),
        here: socket.local_addr().ok()?.ip(),
        client: socket.peer_addr().ok()?.ip(),
        session: None,
    };
    let mut received = Vec::new();
    let mut chunk = [0; 4096];
    let mut idle = Instant::now() + patience;
    loop {
        loop {
            match Message::<Vec<u8>>::parse(&received) {
                Ok((message, used)) => {
                    received.drain(..used);
                    // Anything but a request is a receiver report on the RTCP
                    // channel, or an answer to a question nobody asked.
                    if let Message::Request(request) = message {
                        idle = Instant::now() + patience;
                        let response = connection.respond(&request).await;
                        write(&mut socket, &bytes(&response)?).await?;
                    }
                }
                Err(ParseError::Incomplete(_)) if received.len() < MESSAGE_BYTES => break,
                Err(_) => {
                    write(&mut socket, &bytes(&plain(StatusCode::BadRequest))?).await?;
                    return None;
                }
            }
        }
        let due = connection.playing().map(|playing| playing.due);
        // A stream on the connection itself ends when the client stops taking
        // it. Datagrams go out whether anybody takes them or not.
        let may_be_gone = due.is_none() || connection.datagrams().is_some();
        tokio::select! {
            read = socket.read(&mut chunk) => match read {
                Ok(count) if count > 0 => received.extend_from_slice(&chunk[..count]),
                _ => return None,
            },
            () = at(due) => {
                let batch = connection.picture().await?;
                connection.send(&mut socket, &batch).await?;
            }
            () = connection.heard() => idle = Instant::now() + patience,
            () = sleep_until(idle), if may_be_gone => return None,
        }
    }
}

/// Ends at `due`. Never ends without one: the connection is not playing.
async fn at(due: Option<Instant>) {
    match due {
        Some(due) => sleep_until(due).await,
        None => std::future::pending().await,
    }
}

async fn write(socket: &mut TcpStream, bytes: &[u8]) -> Option<()> {
    timeout(STALLED, socket.write_all(bytes)).await.ok()?.ok()
}

fn bytes(response: &Response<Vec<u8>>) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    response.write(&mut bytes).ok()?;
    Some(bytes)
}

fn reply(status: StatusCode) -> rtsp_types::ResponseBuilder {
    Response::builder(Version::V1_0, status)
}

fn plain(status: StatusCode) -> Response<Vec<u8>> {
    reply(status).build(Vec::new())
}

/// The RTSP state of one connection.
struct Connection {
    lookup: Lookup,
    logins: Option<Logins>,
    /// How long a client may be silent, which a session tells it.
    patience: Duration,
    /// What a login on this connection has to be computed with.
    nonce: String,
    /// The addresses of the connection: ours, and that of the client.
    here: IpAddr,
    client: IpAddr,
    session: Option<Session>,
}

struct Session {
    id: String,
    /// The profile whose stream this is.
    token: String,
    carrier: Carrier,
    /// The SSRC of the stream.
    source: u32,
    playing: Option<Playing>,
}

/// How the packets of a session reach the client.
enum Carrier {
    /// On the RTSP connection, on these channels for RTP and for RTCP.
    Interleaved(u8, u8),
    Datagrams(Datagrams),
}

/// A pair of UDP sockets, each connected to the port the client named for it.
struct Datagrams {
    rtp: UdpSocket,
    rtcp: UdpSocket,
}

impl Connection {
    fn playing(&mut self) -> Option<&mut Playing> {
        self.session.as_mut()?.playing.as_mut()
    }

    fn datagrams(&self) -> Option<&Datagrams> {
        match &self.session.as_ref()?.carrier {
            Carrier::Datagrams(datagrams) => Some(datagrams),
            Carrier::Interleaved(..) => None,
        }
    }

    /// The next picture of a playing connection. `None` when the stream is
    /// over: the profile or its encoder is gone, or the file can no longer be
    /// read.
    async fn picture(&mut self) -> Option<Batch> {
        let session = self.session.as_mut()?;
        let playing = session.playing.as_mut()?;
        let source = (self.lookup)(&session.token)?;
        playing.next(source).await
    }

    /// Send a picture, and the report before it, the way the session was set
    /// up. `None` when the client no longer takes what the connection carries.
    async fn send(&self, socket: &mut TcpStream, batch: &Batch) -> Option<()> {
        match &self.session.as_ref()?.carrier {
            Carrier::Interleaved(data, control) => {
                let reports = batch.report.iter().map(|report| (*control, report));
                let packets = batch.packets.iter().map(|packet| (*data, packet));
                let mut frames = Vec::new();
                for (channel, packet) in reports.chain(packets) {
                    frames.extend_from_slice(&[INTERLEAVED, channel]);
                    frames.extend_from_slice(&(packet.len() as u16).to_be_bytes());
                    frames.extend_from_slice(packet);
                }
                write(socket, &frames).await
            }
            Carrier::Datagrams(datagrams) => {
                // A datagram that cannot be sent is lost, as one can be lost
                // on its way.
                if let Some(report) = &batch.report {
                    let _ = datagrams.rtcp.send(report).await;
                }
                for packet in &batch.packets {
                    let _ = datagrams.rtp.send(packet).await;
                }
                Some(())
            }
        }
    }

    /// Ends when the client sends a datagram to the RTCP port: a receiver
    /// report, which shows that it is still there. Never ends for a session
    /// without datagrams.
    async fn heard(&self) {
        let Some(datagrams) = self.datagrams() else {
            return std::future::pending().await;
        };
        let mut report = [0; 1500];
        // An error here is the answer of the client's machine to a report it
        // has no port for. It comes once for each such report.
        while datagrams.rtcp.recv(&mut report).await.is_err() {}
    }

    /// A pair of UDP sockets on our address of the connection, for a client
    /// that listens on these two ports. They go to the address the connection
    /// comes from, whatever the request says: a stream is not to be sent to
    /// somebody who did not ask for it.
    async fn pair(&self, data: u16, control: u16) -> Option<Datagrams> {
        for _ in 0..PAIR_ATTEMPTS {
            let first = UdpSocket::bind((self.here, 0)).await.ok()?;
            let port = first.local_addr().ok()?.port();
            // Clients expect RTCP one port above RTP, and RTP on an even one.
            let Ok(second) = UdpSocket::bind((self.here, port ^ 1)).await else {
                continue;
            };
            let (rtp, rtcp) = if port % 2 == 0 {
                (first, second)
            } else {
                (second, first)
            };
            rtp.connect((self.client, data)).await.ok()?;
            rtcp.connect((self.client, control)).await.ok()?;
            return Some(Datagrams { rtp, rtcp });
        }
        None
    }

    /// The request has the login of a user of the camera, or the camera asks
    /// for none.
    fn admitted(&self, request: &Request<Vec<u8>>) -> bool {
        let Some(logins) = &self.logins else {
            return true;
        };
        let given = request.header(&headers::AUTHORIZATION);
        let given = given.and_then(|value| AuthorizationHeader::parse(value.as_str()).ok());
        let Some(given) = given else {
            return false;
        };
        let Some(password) = logins(&given.username) else {
            return false;
        };
        let method = HttpMethod(<&str>::from(request.method()).into());
        let context = AuthContext::new_with_method(
            given.username.as_str(),
            password.as_str(),
            given.uri.as_str(),
            None::<&[u8]>,
            method,
        );
        let mut expected = given.clone();
        expected.digest(&context);
        given.realm == SERVER && given.nonce == self.nonce && given.response == expected.response
    }

    async fn respond(&mut self, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        let mut response = self.answer(request).await;
        if let Some(sequence) = request.header(&headers::CSEQ) {
            response.insert_header(headers::CSEQ, sequence.as_str());
        }
        response.insert_header(headers::SERVER, SERVER);
        response
    }

    async fn answer(&mut self, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        if request.version() != Version::V1_0 {
            return plain(StatusCode::RTSPVersionNotSupported);
        }
        // A client asks what the server can do before it knows that it has to
        // log in.
        if request.method() != Method::Options && !self.admitted(request) {
            let challenge = format!("Digest realm=\"{SERVER}\", nonce=\"{}\"", self.nonce);
            return reply(StatusCode::Unauthorized)
                .header(headers::WWW_AUTHENTICATE, challenge)
                .build(Vec::new());
        }
        match request.method() {
            Method::Options => reply(StatusCode::Ok)
                .header(headers::PUBLIC, METHODS)
                .build(Vec::new()),
            Method::Describe => self.describe(request),
            Method::Setup => self.setup(request).await,
            Method::Play => self.play(request),
            Method::Pause => match self.named(request) {
                Some(session) => {
                    session.playing = None;
                    with_session(session)
                }
                None => plain(StatusCode::SessionNotFound),
            },
            Method::Teardown => match self.named(request) {
                Some(_) => {
                    self.session = None;
                    plain(StatusCode::Ok)
                }
                None => plain(StatusCode::SessionNotFound),
            },
            // What clients send to keep a session alive.
            Method::GetParameter | Method::SetParameter => plain(StatusCode::Ok),
            _ => reply(StatusCode::MethodNotAllowed)
                .header(headers::ALLOW, METHODS)
                .build(Vec::new()),
        }
    }

    fn describe(&self, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        let found = target(request).and_then(|(token, base)| Some(((self.lookup)(&token)?, base)));
        let Some((source, base)) = found else {
            return plain(StatusCode::NotFound);
        };
        reply(StatusCode::Ok)
            .header(headers::CONTENT_TYPE, "application/sdp")
            .header(headers::CONTENT_BASE, base.as_str())
            .build(description(&source).into_bytes())
    }

    async fn setup(&mut self, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        let Some((token, _)) = target(request).filter(|(token, _)| (self.lookup)(token).is_some())
        else {
            return plain(StatusCode::NotFound);
        };
        let wanted = match request.typed_header::<Transports>() {
            Ok(Some(transports)) => transports.iter().find_map(wanted),
            _ => None,
        };
        let (carrier, transport) = match wanted {
            Some(Wanted::Interleaved(data, control)) => (
                Carrier::Interleaved(data, control),
                format!("RTP/AVP/TCP;unicast;interleaved={data}-{control}"),
            ),
            Some(Wanted::Datagrams(data, control)) => {
                let Some(datagrams) = self.pair(data, control).await else {
                    return plain(StatusCode::InternalServerError);
                };
                let port = |socket: &UdpSocket| socket.local_addr().map_or(0, |at| at.port());
                let (ours, beside) = (port(&datagrams.rtp), port(&datagrams.rtcp));
                (
                    Carrier::Datagrams(datagrams),
                    format!(
                        "RTP/AVP;unicast;client_port={data}-{control};server_port={ours}-{beside}"
                    ),
                )
            }
            None => return plain(StatusCode::UnsupportedTransport),
        };
        let session = self.session.insert(Session {
            id: format!("{:016x}", rand::random::<u64>()),
            token,
            carrier,
            source: rand::random(),
            playing: None,
        });
        reply(StatusCode::Ok)
            .header(
                headers::TRANSPORT,
                format!("{transport};ssrc={:08X}", session.source),
            )
            .header(
                headers::SESSION,
                format!("{};timeout={}", session.id, self.patience.as_secs()),
            )
            .build(Vec::new())
    }

    fn play(&mut self, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        let lookup = self.lookup.clone();
        let Some(session) = self.named(request) else {
            return plain(StatusCode::SessionNotFound);
        };
        let found = target(request).and_then(|(_, base)| Some((lookup(&session.token)?, base)));
        let Some((source, base)) = found else {
            return plain(StatusCode::NotFound);
        };
        let playing = match session.playing.as_ref() {
            Some(playing) => playing,
            None => match Playing::new(source, session.source) {
                Some(playing) => session.playing.insert(playing),
                // The file was there when the camera started and is gone.
                None => return plain(StatusCode::InternalServerError),
            },
        };
        let first = format!(
            "url={base}{TRACK};seq={};rtptime={}",
            playing.packets.sequence(),
            playing.timestamp()
        );
        reply(StatusCode::Ok)
            .header(headers::SESSION, session.id.as_str())
            .header(headers::RANGE, "npt=0.000-")
            .header(headers::RTP_INFO, first)
            .build(Vec::new())
    }

    /// The session a request names, if it is the one of this connection.
    fn named(&mut self, request: &Request<Vec<u8>>) -> Option<&mut Session> {
        let named = request.header(&headers::SESSION)?.as_str();
        let id = named.split(';').next()?.trim();
        self.session.as_mut().filter(|session| session.id == id)
    }
}

fn with_session(session: &Session) -> Response<Vec<u8>> {
    reply(StatusCode::Ok)
        .header(headers::SESSION, session.id.as_str())
        .build(Vec::new())
}

/// The profile a request addresses, and the address of its stream: the one the
/// client used, ending in a slash, so that the track is found under it.
fn target(request: &Request<Vec<u8>>) -> Option<(String, Url)> {
    let uri = request.request_uri()?;
    let mut parts = uri
        .path()
        .strip_prefix(STREAM_PATH)?
        .split('/')
        .filter(|part| !part.is_empty());
    let encoded = parts.next()?;
    if !matches!(
        (parts.next(), parts.next()),
        (None, _) | (Some(TRACK), None)
    ) {
        return None;
    }
    let mut base = uri.clone();
    base.set_path(&format!("{STREAM_PATH}{encoded}/"));
    base.set_query(None);
    base.set_fragment(None);
    // A client may put its login in the address. It is not sent back.
    let _ = base.set_username("");
    let _ = base.set_password(None);
    Some((percent_decoded(encoded)?, base))
}

/// Undo the `%XX` of a path segment. `None` when it is not text.
fn percent_decoded(text: &str) -> Option<String> {
    let mut decoded = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, after @ ..] = rest {
        if *first == b'%' {
            let digits = after
                .get(..2)
                .filter(|pair| pair.iter().all(u8::is_ascii_hexdigit))?;
            decoded.push(u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?);
            rest = &after[2..];
        } else {
            decoded.push(*first);
            rest = after;
        }
    }
    String::from_utf8(decoded).ok()
}

/// What a client asks for that can be served, with where RTP and RTCP go.
#[derive(Debug, PartialEq)]
enum Wanted {
    /// These channels of the RTSP connection.
    Interleaved(u8, u8),
    /// These UDP ports of the client.
    Datagrams(u16, u16),
}

/// `None` for a transport that is not served: not plain RTP, or to a group
/// of receivers.
fn wanted(transport: &Transport) -> Option<Wanted> {
    let Transport::Rtp(rtp) = transport else {
        return None;
    };
    if rtp.profile != RtpProfile::Avp {
        return None;
    }
    match rtp.lower_transport {
        Some(RtpLowerTransport::Tcp) => {
            let (data, control) = rtp.params.interleaved.unwrap_or((0, None));
            Some(Wanted::Interleaved(
                data,
                control.unwrap_or(data.wrapping_add(1)),
            ))
        }
        // A transport that names no protocol under RTP means UDP.
        None | Some(RtpLowerTransport::Udp) if !rtp.params.multicast => {
            let (data, control) = rtp.params.client_port?;
            Some(Wanted::Datagrams(
                data,
                control.unwrap_or(data.wrapping_add(1)),
            ))
        }
        _ => None,
    }
}

/// The session description (SDP) of a stream.
fn description(source: &Source) -> String {
    let format = match source {
        Source::Picture(setup) => {
            let encoder = Encoder::new(setup.size, setup.rate);
            let mut format = h264_format(&encoder.parameter_sets());
            let _ = write!(format, "a=framerate:{}\r\n", setup.rate);
            format
        }
        Source::Movie(movie) => match movie.codec {
            Codec::H264 => h264_format(&movie.parameter_sets),
            Codec::H265 => h265_format(&movie.parameter_sets),
        },
    };
    format!(
        "v=0\r\n\
         o=- 0 0 IN IP4 0.0.0.0\r\n\
         s=Mock camera\r\n\
         c=IN IP4 0.0.0.0\r\n\
         t=0 0\r\n\
         a=control:*\r\n\
         a=range:npt=now-\r\n\
         m=video 0 RTP/AVP {payload}\r\n\
         {format}\
         a=control:{TRACK}\r\n",
        payload = rtp::PAYLOAD_TYPE,
    )
}

/// The lines that tell a receiver about H.264: the profile and level of the
/// first sequence parameter set, and all the parameter sets.
fn h264_format<S: AsRef<[u8]>>(sets: &[S]) -> String {
    const SEQUENCE_PARAMETER_SET: u8 = 7;
    let (payload, clock) = (rtp::PAYLOAD_TYPE, rtp::CLOCK_RATE);
    let mut format = format!(
        "a=rtpmap:{payload} H264/{clock}\r\n\
         a=fmtp:{payload} packetization-mode=1"
    );
    let sequence = sets.iter().find_map(|set| match set.as_ref() {
        [header, profile, constraints, level, ..]
            if header & NAL_TYPE == SEQUENCE_PARAMETER_SET =>
        {
            Some([*profile, *constraints, *level])
        }
        _ => None,
    });
    if let Some([profile, constraints, level]) = sequence {
        let _ = write!(
            format,
            ";profile-level-id={profile:02X}{constraints:02X}{level:02X}"
        );
    }
    if !sets.is_empty() {
        let sets: Vec<String> = sets.iter().map(|set| STANDARD.encode(set)).collect();
        let _ = write!(format, ";sprop-parameter-sets={}", sets.join(","));
    }
    format + "\r\n"
}

/// The lines that tell a receiver about H.265, with the parameter sets by
/// their kind.
fn h265_format(sets: &[Vec<u8>]) -> String {
    const KINDS: [(u8, &str); 3] = [(32, "sprop-vps"), (33, "sprop-sps"), (34, "sprop-pps")];
    let (payload, clock) = (rtp::PAYLOAD_TYPE, rtp::CLOCK_RATE);
    let parameters: Vec<String> = KINDS
        .iter()
        .filter_map(|&(kind, name)| {
            let of_kind: Vec<String> = sets
                .iter()
                .filter(|set| set.first().is_some_and(|header| header >> 1 & 0x3f == kind))
                .map(|set| STANDARD.encode(set))
                .collect();
            (!of_kind.is_empty()).then(|| format!("{name}={}", of_kind.join(",")))
        })
        .collect();
    let mut format = format!("a=rtpmap:{payload} H265/{clock}\r\n");
    if !parameters.is_empty() {
        let _ = write!(format, "a=fmtp:{payload} {}\r\n", parameters.join(";"));
    }
    format
}

/// A stream that is being sent.
struct Playing {
    feed: Feed,
    packets: Packetizer,
    /// When the next picture is sent.
    due: Instant,
    /// When the stream next reports on itself.
    report_due: Instant,
}

/// What a playing stream sends for one picture.
struct Batch {
    /// A sender report, when one is due. It goes first.
    report: Option<Vec<u8>>,
    /// The RTP packets of the picture.
    packets: Vec<Vec<u8>>,
}

/// Where the pictures of a playing stream come from.
enum Feed {
    Picture(Box<Drawn>),
    Movie(Reel),
}

/// One picture of a stream.
struct Shot {
    units: Vec<Vec<u8>>,
    /// Its RTP timestamp.
    timestamp: u32,
    /// The RTP time at which it is sent. A file that stores its pictures out
    /// of order sends some before they are shown.
    sent_at: u32,
    /// How long until the next picture is sent.
    lasts: Duration,
}

impl Playing {
    /// `None` when the file of a movie cannot be opened.
    fn new(source: Source, ssrc: u32) -> Option<Self> {
        let (codec, feed) = match source {
            Source::Picture(setup) => (Codec::H264, Feed::Picture(Box::new(Drawn::new(setup)))),
            Source::Movie(movie) => (movie.codec, Feed::Movie(Reel::new(movie)?)),
        };
        Some(Self {
            feed,
            packets: Packetizer::new(codec, ssrc, rand::random()),
            due: Instant::now(),
            report_due: Instant::now(),
        })
    }

    /// The RTP timestamp of the next picture.
    fn timestamp(&self) -> u32 {
        match &self.feed {
            Feed::Picture(drawn) => drawn.timestamp,
            Feed::Movie(reel) => reel.timestamp(),
        }
    }

    /// The next picture. `None` when the stream cannot go on.
    async fn next(&mut self, source: Source) -> Option<Batch> {
        let shot = match (&mut self.feed, source) {
            (Feed::Picture(drawn), Source::Picture(setup)) => drawn.next(setup),
            (Feed::Movie(reel), Source::Movie(_)) => reel.next().await?,
            // A camera plays a file or the test picture for as long as it runs.
            _ => return None,
        };
        // A late picture delays the ones after it. Sending them in a burst to
        // catch up is not what a camera does.
        let now = Instant::now();
        self.due = (self.due + shot.lasts).max(now);

        // The first report comes with the first picture: a receiver that
        // records wants the time of day of what it gets from the start.
        let report = (now >= self.report_due).then(|| {
            self.report_due = now + REPORT_EVERY;
            let time = SystemTime::now().duration_since(UNIX_EPOCH);
            self.packets
                .report(time.unwrap_or_default(), shot.sent_at, SERVER)
        });
        Some(Batch {
            report,
            packets: self.packets.packets(&shot.units, shot.timestamp),
        })
    }
}

/// The test picture, drawn and encoded for one viewer.
struct Drawn {
    setup: Setup,
    picture: Picture,
    encoder: Encoder,
    frame: Frame,
    /// Pictures sent.
    count: u64,
    /// Pictures to send before the next key picture.
    until_key: u32,
    /// The RTP timestamp of the next picture.
    timestamp: u32,
}

impl Drawn {
    fn new(setup: Setup) -> Self {
        let picture = Picture::new(setup.size, &setup.lines);
        Self {
            frame: picture.blank(),
            picture,
            encoder: Encoder::new(setup.size, setup.rate),
            setup,
            count: 0,
            until_key: 0,
            timestamp: rand::random(),
        }
    }

    /// The next picture. With another setup than before it is a key picture
    /// of the new one: what happens to a stream whose encoder settings change
    /// while it plays.
    fn next(&mut self, setup: Setup) -> Shot {
        if setup != self.setup {
            let (count, timestamp) = (self.count, self.timestamp);
            *self = Self {
                count,
                timestamp,
                ..Self::new(setup)
            };
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let seconds = now.map_or(0, |since| since.as_secs());
        self.picture.draw(&mut self.frame, seconds, self.count);
        let key = self.until_key == 0;
        self.until_key = if key { self.setup.gop } else { self.until_key } - 1;
        let shot = Shot {
            units: self.encoder.encode(&self.frame, key),
            timestamp: self.timestamp,
            sent_at: self.timestamp,
            lasts: Duration::from_secs_f32(1.0 / self.setup.rate),
        };
        self.count += 1;
        let step = (rtp::CLOCK_RATE as f32 / self.setup.rate).round() as u32;
        self.timestamp = self.timestamp.wrapping_add(step);
        shot
    }
}

/// A file that is played to one viewer, again from its start when it ends.
struct Reel {
    movie: Arc<Movie>,
    /// `None` while a picture is read.
    file: Option<File>,
    /// The sample that is sent next.
    next: usize,
    /// When that sample is decoded, in units of the timescale of the movie,
    /// counted from the first picture this viewer got.
    time: u64,
    /// The RTP timestamp of that first moment.
    start: u32,
}

impl Reel {
    fn new(movie: Arc<Movie>) -> Option<Self> {
        Some(Self {
            file: Some(movie.reader().ok()?),
            movie,
            next: 0,
            time: 0,
            start: rand::random(),
        })
    }

    /// The RTP timestamp of the next picture: when it is shown, which is not
    /// when it is sent in a file that stores pictures out of order.
    fn timestamp(&self) -> u32 {
        let sample = &self.movie.samples[self.next];
        self.clock(i128::from(self.time) + i128::from(sample.shown_after))
    }

    /// The RTP time of a moment that is given in units of the movie.
    fn clock(&self, moment: i128) -> u32 {
        let ticks = moment * i128::from(rtp::CLOCK_RATE) / i128::from(self.movie.timescale);
        self.start.wrapping_add(ticks as u32)
    }

    /// The next picture. `None` when the file can no longer be read.
    async fn next(&mut self) -> Option<Shot> {
        let sample = self.movie.samples[self.next];
        let (timestamp, sent_at) = (self.timestamp(), self.clock(self.time.into()));
        let (movie, mut file) = (self.movie.clone(), self.file.take()?);
        // Reading a file can take a while, on a network drive for one.
        let read = spawn_blocking(move || {
            let units = movie.units(&mut file, &sample);
            (file, units)
        });
        let (file, units) = read.await.ok()?;
        self.file = Some(file);
        let mut units = units.ok()?;
        if sample.key {
            // A viewer starts at a key picture and needs these before it.
            units.splice(0..0, self.movie.parameter_sets.iter().cloned());
        }
        self.time += u64::from(sample.duration);
        self.next = (self.next + 1) % self.movie.samples.len();
        const NANOSECONDS: u64 = 1_000_000_000;
        let lasts = u64::from(sample.duration) * NANOSECONDS / u64::from(self.movie.timescale);
        Some(Shot {
            units,
            timestamp,
            sent_at,
            lasts: Duration::from_nanos(lasts),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(method: Method, uri: &str) -> Request<Vec<u8>> {
        Request::builder(method, Version::V1_0)
            .request_uri(Url::parse(uri).unwrap())
            .build(Vec::new())
    }

    #[test]
    fn a_request_addresses_a_profile_by_the_last_part_of_its_path() {
        let found = |uri: &str| {
            target(&request(Method::Describe, uri))
                .map(|(token, base)| (token, base.as_str().to_owned()))
        };
        let stream = |token: &str, base: &str| Some((token.to_owned(), base.to_owned()));
        assert_eq!(
            found("rtsp://camera:8554/mock/stream/Profile_1"),
            stream("Profile_1", "rtsp://camera:8554/mock/stream/Profile_1/")
        );
        // The address of the stream with a slash, and that of its track.
        assert_eq!(
            found("rtsp://camera:8554/mock/stream/Profile_2/"),
            stream("Profile_2", "rtsp://camera:8554/mock/stream/Profile_2/")
        );
        assert_eq!(
            found("rtsp://camera:8554/mock/stream/Profile_2/track1"),
            stream("Profile_2", "rtsp://camera:8554/mock/stream/Profile_2/")
        );
        // A token is one path segment, however it is spelled; a login and a
        // query are not part of the address of the stream.
        assert_eq!(
            found("rtsp://admin:secret@camera/mock/stream/Lens%202%2Fmain%E4%B8%BB?x=1"),
            stream(
                "Lens 2/main主",
                "rtsp://camera/mock/stream/Lens%202%2Fmain%E4%B8%BB/"
            )
        );
        for other in [
            "rtsp://camera/mock/stream/",
            "rtsp://camera/mock/stream",
            "rtsp://camera/mock/h265",
            "rtsp://camera/mock/stream/Profile_1/track2",
            "rtsp://camera/mock/stream/Profile_1/track1/more",
            "rtsp://camera/mock/stream/%ZZ",
            "rtsp://camera/mock/stream/%FF",
            "rtsp://camera/mock/stream/%4",
        ] {
            assert_eq!(found(other), None, "{other}");
        }
    }

    #[test]
    fn a_transport_is_the_connection_itself_or_a_pair_of_ports_of_the_client() {
        let asked = |header: &str| {
            let request = Request::builder(Method::Setup, Version::V1_0)
                .header(headers::TRANSPORT, header)
                .build(Vec::new());
            let transports = request.typed_header::<Transports>().unwrap().unwrap();
            transports.iter().find_map(wanted)
        };
        let (on_connection, to_ports) = (Wanted::Interleaved, Wanted::Datagrams);
        for (header, channels) in [
            ("RTP/AVP/TCP;unicast;interleaved=0-1", (0, 1)),
            ("RTP/AVP/TCP;unicast;interleaved=4-5", (4, 5)),
            ("RTP/AVP/TCP;unicast;interleaved=6", (6, 7)),
            ("RTP/AVP/TCP;unicast", (0, 1)),
        ] {
            assert_eq!(asked(header), Some(on_connection(channels.0, channels.1)));
        }
        for (header, ports) in [
            ("RTP/AVP;unicast;client_port=5000-5001", (5000, 5001)),
            ("RTP/AVP/UDP;unicast;client_port=5002-5010", (5002, 5010)),
            ("RTP/AVP;unicast;client_port=5004", (5004, 5005)),
            ("RTP/AVP;client_port=5006-5007", (5006, 5007)),
        ] {
            assert_eq!(asked(header), Some(to_ports(ports.0, ports.1)), "{header}");
        }
        // The first that can be served, of several.
        assert_eq!(
            asked("RTP/AVP;unicast;client_port=5000-5001,RTP/AVP/TCP;unicast;interleaved=2-3"),
            Some(to_ports(5000, 5001))
        );
        assert_eq!(
            asked("RTP/SAVP;unicast;client_port=5000-5001,RTP/AVP/TCP;unicast;interleaved=2-3"),
            Some(on_connection(2, 3))
        );
        // No port to send to, a group of receivers, and RTP of another kind.
        for header in [
            "RTP/AVP;unicast",
            "RTP/AVP;multicast;client_port=5000-5001",
            "RTP/AVP;multicast;destination=239.0.0.9;port=5000-5001;ttl=4",
            "RTP/SAVP/TCP;unicast;interleaved=0-1",
        ] {
            assert_eq!(asked(header), None, "{header}");
        }
    }

    /// A small test picture, eight times a second.
    fn pictures() -> Source {
        let size = crate::mock::video::h264::Size::new(176, 144);
        Source::Picture(Setup {
            size: size.expect("a size H.264 can carry"),
            rate: 8.0,
            gop: 4,
            lines: vec!["under test".into()],
        })
    }

    #[tokio::test(start_paused = true)]
    async fn a_stream_reports_at_its_start_and_every_five_seconds_on_what_it_sent() {
        const SOURCE: u32 = 0x5566_7788;
        let mut playing = Playing::new(pictures(), SOURCE).expect("a test picture");
        let (mut packets, mut octets) = (0, 0);
        let mut reported = Vec::new();
        for picture in 0..100 {
            sleep_until(playing.due).await;
            let batch = playing.next(pictures()).await.expect("a picture");
            let word = |bytes: &[u8], at: usize| {
                u32::from_be_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
            };
            if let Some(report) = &batch.report {
                // Whose report it is, the RTP time of this picture, and what
                // was sent before it.
                assert_eq!(
                    [4, 16, 20, 24].map(|at| word(report, at)),
                    [SOURCE, word(&batch.packets[0], 4), packets, octets],
                    "picture {picture}"
                );
                reported.push(picture);
            }
            packets += batch.packets.len() as u32;
            octets += batch
                .packets
                .iter()
                .map(|packet| packet.len() as u32 - 12)
                .sum::<u32>();
        }
        assert_eq!(reported, [0, 40, 80]);
        assert!(octets > packets && packets >= 100);
    }

    /// The patience of the connections of these tests.
    const SHORT: Duration = Duration::from_millis(1500);
    /// How much later than it should something may happen on a busy machine.
    const LATE: Duration = Duration::from_secs(3);

    /// A connection to a server with little patience.
    async fn connected() -> TcpStream {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let address = listener.local_addr().expect("its address");
        tokio::spawn(async move {
            let (socket, _) = listener.accept().await.expect("a client");
            serve(socket, Arc::new(|_| Some(pictures())), None, SHORT).await
        });
        TcpStream::connect(address).await.expect("connect")
    }

    /// Send a request that gets no body, and return the head of the answer.
    async fn asked(socket: &mut TcpStream, request: &str) -> String {
        socket.write_all(request.as_bytes()).await.expect("send");
        let mut answer = Vec::new();
        while !answer.ends_with(b"\r\n\r\n") {
            let byte = socket.read_u8().await.expect("an answer");
            answer.push(byte);
        }
        String::from_utf8(answer).expect("text")
    }

    /// When the server closes the connection. What it sent before is dropped.
    async fn closed(socket: &mut TcpStream) -> Instant {
        let ended = async {
            let mut dropped = [0; 4096];
            while matches!(socket.read(&mut dropped).await, Ok(count) if count > 0) {}
        };
        let ended = timeout(SHORT * 2 + LATE, ended).await;
        ended.expect("the connection stayed open");
        Instant::now()
    }

    fn between<'a>(text: &'a str, before: &str, after: &str) -> &'a str {
        let rest = text.split_once(before).expect("the start").1;
        rest.split_once(after).expect("the end").0
    }

    #[tokio::test]
    async fn a_connection_that_does_not_play_is_closed_when_it_falls_silent() {
        let mut socket = connected().await;
        let options = "OPTIONS rtsp://127.0.0.1/mock/stream/any RTSP/1.0\r\nCSeq: 1\r\n\r\n";
        // The server counts the silence from the request, not from its answer,
        // so this clock starts before the request goes out.
        let asked_at = Instant::now();
        let answer = asked(&mut socket, options).await;
        assert!(answer.starts_with("RTSP/1.0 200 OK\r\n"));
        let silent = closed(&mut socket).await - asked_at;
        assert!((SHORT..SHORT + LATE).contains(&silent), "{silent:?}");
    }

    #[tokio::test]
    async fn a_stream_on_the_connection_goes_on_without_a_word_from_the_client() {
        let mut socket = connected().await;
        let stream = "rtsp://127.0.0.1/mock/stream/any";
        let transport = "Transport: RTP/AVP/TCP;unicast;interleaved=0-1";
        let setup = format!("SETUP {stream} RTSP/1.0\r\nCSeq: 1\r\n{transport}\r\n\r\n");
        let setup = asked(&mut socket, &setup).await;
        // The session says how long the client may be silent.
        assert_eq!(
            between(&setup, "Session: ", "\r\n")
                .split_once(';')
                .map(|parts| parts.1),
            Some("timeout=1")
        );
        let session = between(&setup, "Session: ", ";");
        asked(
            &mut socket,
            &format!("PLAY {stream} RTSP/1.0\r\nCSeq: 2\r\nSession: {session}\r\n\r\n"),
        )
        .await;

        // Twice the patience later the pictures still come.
        let until = Instant::now() + SHORT * 2;
        let mut taken = [0; 4096];
        while Instant::now() < until {
            let read = timeout(SHORT, socket.read(&mut taken)).await;
            assert!(
                matches!(read, Ok(Ok(count)) if count > 0),
                "the stream ended"
            );
        }
    }

    #[tokio::test]
    async fn a_stream_over_udp_ends_when_the_client_sends_no_request_and_no_report() {
        let mut socket = connected().await;
        let rtp = UdpSocket::bind("127.0.0.1:0").await.expect("a port");
        let rtcp = UdpSocket::bind("127.0.0.1:0").await.expect("a port");
        let port = |socket: &UdpSocket| socket.local_addr().expect("an address").port();
        let stream = "rtsp://127.0.0.1/mock/stream/any";
        let transport = format!(
            "Transport: RTP/AVP;unicast;client_port={}-{}",
            port(&rtp),
            port(&rtcp)
        );
        let setup = format!("SETUP {stream} RTSP/1.0\r\nCSeq: 1\r\n{transport}\r\n\r\n");
        let setup = asked(&mut socket, &setup).await;
        let session = between(&setup, "Session: ", ";");
        let beside: u16 = between(&setup, "server_port=", ";")
            .split_once('-')
            .expect("two ports")
            .1
            .parse()
            .expect("a port");
        asked(
            &mut socket,
            &format!("PLAY {stream} RTSP/1.0\r\nCSeq: 2\r\nSession: {session}\r\n\r\n"),
        )
        .await;

        // A receiver report, two thirds of the patience in. What it says is
        // not read: that it came is what counts.
        sleep(SHORT * 2 / 3).await;
        let report = [0x80, 201, 0, 1, 0, 0, 0, 9];
        // The server counts the silence from when the report reaches it, so
        // this clock starts before the report goes out.
        let reported = Instant::now();
        rtcp.send_to(&report, ("127.0.0.1", beside))
            .await
            .expect("send");

        // The stream came as datagrams all the while.
        let mut datagram = [0; 2048];
        let length = rtp.recv(&mut datagram).await.expect("a packet");
        assert_eq!((datagram[0], datagram[1] & 0x7f), (0x80, rtp::PAYLOAD_TYPE));
        assert!(length > 12);

        let silent = closed(&mut socket).await - reported;
        assert!((SHORT..SHORT + LATE).contains(&silent), "{silent:?}");
        // With the connection the datagrams end: what was on its way is
        // taken, and then none comes.
        sleep(Duration::from_millis(300)).await;
        while rtp.try_recv(&mut datagram).is_ok() {}
        let more = timeout(Duration::from_millis(600), rtp.recv(&mut datagram)).await;
        assert!(more.is_err(), "the stream went on");
    }
}
