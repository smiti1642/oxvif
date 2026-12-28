//! The RTSP server of a mock camera.
//!
//! Every profile has its own address,
//! `rtsp://<host>:<port>/mock/stream/<ProfileToken>`. Video goes over the RTSP
//! connection itself (interleaved, RFC 2326 section 10.12). A client that asks
//! for UDP is refused with 461 and asks again.
//!
//! Each playing connection has its own picture and its own encoder, so each
//! starts with a key picture and none waits for another.

use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::Url;
use rtsp_types::{
    Message, Method, ParseError, Request, Response, StatusCode, Version,
    headers::{self, RtpLowerTransport, RtpProfile, Transport, Transports},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::{JoinHandle, JoinSet},
    time::{Instant, Interval, MissedTickBehavior, interval, sleep, sleep_until, timeout},
};

use super::{
    Setup,
    h264::{Encoder, Frame},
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
/// A connection that is not playing is closed after this long without a request.
const IDLE: Duration = Duration::from_secs(60);
/// A client that does not take what it is sent is dropped after this long.
const STALLED: Duration = Duration::from_secs(10);
/// The wait after a failed accept, which most often means no sockets are left.
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);
/// What an interleaved frame starts with, before the channel and the length.
const INTERLEAVED: u8 = b'$';

/// Finds what the stream of a profile is made from: `None` when the profile
/// has no stream.
pub(crate) type Lookup = Arc<dyn Fn(&str) -> Option<Setup> + Send + Sync>;

/// The listening server. Dropping it closes every connection.
pub(crate) struct Server {
    task: JoinHandle<()>,
}

impl Server {
    pub(crate) fn spawn(listener: TcpListener, lookup: Lookup) -> Self {
        Self {
            task: tokio::spawn(accept(listener, lookup)),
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

async fn accept(listener: TcpListener, lookup: Lookup) {
    // Dropped with this task, and that ends every connection.
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((socket, _)) if connections.len() < CONNECTIONS => {
                    // A picture is written whole. Waiting to fill a segment
                    // would only hold its last packet back.
                    let _ = socket.set_nodelay(true);
                    connections.spawn(serve(socket, lookup.clone()));
                }
                Ok(_) => {}
                Err(_) => sleep(ACCEPT_PAUSE).await,
            },
            Some(_) = connections.join_next() => {}
        }
    }
}

/// Serve one connection until it ends. `None` is how every path out of it
/// ends: there is nobody to report an error to.
async fn serve(mut socket: TcpStream, lookup: Lookup) -> Option<()> {
    let mut connection = Connection {
        lookup,
        session: None,
    };
    let mut received = Vec::new();
    let mut chunk = [0; 4096];
    let mut idle = Instant::now() + IDLE;
    loop {
        loop {
            match Message::<Vec<u8>>::parse(&received) {
                Ok((message, used)) => {
                    received.drain(..used);
                    // Anything but a request is a receiver report on the RTCP
                    // channel, or an answer to a question nobody asked.
                    if let Message::Request(request) = message {
                        idle = Instant::now() + IDLE;
                        write(&mut socket, &bytes(&connection.respond(&request))?).await?;
                    }
                }
                Err(ParseError::Incomplete(_)) if received.len() < MESSAGE_BYTES => break,
                Err(_) => {
                    write(&mut socket, &bytes(&plain(StatusCode::BadRequest))?).await?;
                    return None;
                }
            }
        }
        let waiting = connection.playing().is_none();
        tokio::select! {
            read = socket.read(&mut chunk) => match read {
                Ok(count) if count > 0 => received.extend_from_slice(&chunk[..count]),
                _ => return None,
            },
            () = due(&mut connection) => write(&mut socket, &connection.picture()?).await?,
            () = sleep_until(idle), if waiting => return None,
        }
    }
}

/// Ends when the next picture of a playing connection is due. Never ends for
/// one that is not playing.
async fn due(connection: &mut Connection) {
    match connection.playing() {
        Some(playing) => {
            playing.timer.tick().await;
        }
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
    session: Option<Session>,
}

struct Session {
    id: String,
    /// The profile whose stream this is.
    token: String,
    /// The interleaved channels of RTP and of RTCP.
    channels: (u8, u8),
    /// The SSRC of the stream.
    source: u32,
    playing: Option<Playing>,
}

impl Connection {
    fn playing(&mut self) -> Option<&mut Playing> {
        self.session.as_mut()?.playing.as_mut()
    }

    /// The next picture of a playing connection, as interleaved RTP. `None`
    /// when the stream is over: the profile or its encoder is gone.
    fn picture(&mut self) -> Option<Vec<u8>> {
        let session = self.session.as_mut()?;
        let playing = session.playing.as_mut()?;
        let setup = (self.lookup)(&session.token)?;
        if setup != playing.setup {
            playing.restart(setup);
        }
        Some(playing.next(session.channels.0))
    }

    fn respond(&mut self, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        let mut response = self.answer(request);
        if let Some(sequence) = request.header(&headers::CSEQ) {
            response.insert_header(headers::CSEQ, sequence.as_str());
        }
        response.insert_header(headers::SERVER, SERVER);
        response
    }

    fn answer(&mut self, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        if request.version() != Version::V1_0 {
            return plain(StatusCode::RTSPVersionNotSupported);
        }
        match request.method() {
            Method::Options => reply(StatusCode::Ok)
                .header(headers::PUBLIC, METHODS)
                .build(Vec::new()),
            Method::Describe => self.describe(request),
            Method::Setup => self.setup(request),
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
        let Some((setup, base)) = found else {
            return plain(StatusCode::NotFound);
        };
        reply(StatusCode::Ok)
            .header(headers::CONTENT_TYPE, "application/sdp")
            .header(headers::CONTENT_BASE, base.as_str())
            .build(description(&setup).into_bytes())
    }

    fn setup(&mut self, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        let Some((token, _)) = target(request).filter(|(token, _)| (self.lookup)(token).is_some())
        else {
            return plain(StatusCode::NotFound);
        };
        let channels = match request.typed_header::<Transports>() {
            Ok(Some(transports)) => transports.iter().find_map(interleaved),
            _ => None,
        };
        let Some(channels) = channels else {
            return plain(StatusCode::UnsupportedTransport);
        };
        let session = self.session.insert(Session {
            id: format!("{:016x}", rand::random::<u64>()),
            token,
            channels,
            source: rand::random(),
            playing: None,
        });
        reply(StatusCode::Ok)
            .header(
                headers::TRANSPORT,
                format!(
                    "RTP/AVP/TCP;unicast;interleaved={}-{};ssrc={:08X}",
                    channels.0, channels.1, session.source
                ),
            )
            .header(
                headers::SESSION,
                format!("{};timeout={}", session.id, IDLE.as_secs()),
            )
            .build(Vec::new())
    }

    fn play(&mut self, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        let lookup = self.lookup.clone();
        let Some(session) = self.named(request) else {
            return plain(StatusCode::SessionNotFound);
        };
        let found = target(request).and_then(|(_, base)| Some((lookup(&session.token)?, base)));
        let Some((setup, base)) = found else {
            return plain(StatusCode::NotFound);
        };
        let source = session.source;
        let playing = session
            .playing
            .get_or_insert_with(|| Playing::new(setup, source));
        let first = format!(
            "url={base}{TRACK};seq={};rtptime={}",
            playing.packets.sequence(),
            playing.timestamp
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

/// The channels of a transport that puts RTP on the RTSP connection.
fn interleaved(transport: &Transport) -> Option<(u8, u8)> {
    let Transport::Rtp(rtp) = transport else {
        return None;
    };
    if rtp.profile != RtpProfile::Avp || rtp.lower_transport != Some(RtpLowerTransport::Tcp) {
        return None;
    }
    let (data, control) = rtp.params.interleaved.unwrap_or((0, None));
    Some((data, control.unwrap_or(data.wrapping_add(1))))
}

/// The session description (SDP) of a stream.
fn description(setup: &Setup) -> String {
    let encoder = Encoder::new(setup.size, setup.rate);
    let [sequence, picture] = encoder.parameter_sets().map(|set| STANDARD.encode(set));
    let [profile, constraints, level] = encoder.profile_level_id();
    format!(
        "v=0\r\n\
         o=- 0 0 IN IP4 0.0.0.0\r\n\
         s=Mock camera\r\n\
         c=IN IP4 0.0.0.0\r\n\
         t=0 0\r\n\
         a=control:*\r\n\
         a=range:npt=now-\r\n\
         m=video 0 RTP/AVP {payload}\r\n\
         a=rtpmap:{payload} H264/{clock}\r\n\
         a=fmtp:{payload} packetization-mode=1;\
         profile-level-id={profile:02X}{constraints:02X}{level:02X};\
         sprop-parameter-sets={sequence},{picture}\r\n\
         a=framerate:{rate}\r\n\
         a=control:{TRACK}\r\n",
        payload = rtp::PAYLOAD_TYPE,
        clock = rtp::CLOCK_RATE,
        rate = setup.rate,
    )
}

/// A stream that is being sent.
struct Playing {
    setup: Setup,
    picture: Picture,
    encoder: Encoder,
    frame: Frame,
    packets: Packetizer,
    timer: Interval,
    /// Pictures sent.
    count: u64,
    /// Pictures to send before the next key picture.
    until_key: u32,
    /// The RTP timestamp of the next picture.
    timestamp: u32,
}

impl Playing {
    fn new(setup: Setup, source: u32) -> Self {
        let (picture, encoder, timer) = parts(&setup);
        Self {
            frame: picture.blank(),
            picture,
            encoder,
            timer,
            setup,
            packets: Packetizer::new(source, rand::random()),
            count: 0,
            until_key: 0,
            timestamp: rand::random(),
        }
    }

    /// Go on with another setup, from a key picture: what happens to a stream
    /// whose encoder settings change while it plays.
    fn restart(&mut self, setup: Setup) {
        let (picture, encoder, timer) = parts(&setup);
        self.frame = picture.blank();
        (self.picture, self.encoder, self.timer, self.setup) = (picture, encoder, timer, setup);
        self.until_key = 0;
    }

    /// The next picture, as interleaved RTP on `channel`.
    fn next(&mut self, channel: u8) -> Vec<u8> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let seconds = now.map_or(0, |since| since.as_secs());
        self.picture.draw(&mut self.frame, seconds, self.count);
        let key = self.until_key == 0;
        self.until_key = if key { self.setup.gop } else { self.until_key } - 1;
        let units = self.encoder.encode(&self.frame, key);
        let packets = self.packets.packets(&units, self.timestamp);
        self.count += 1;
        let step = (rtp::CLOCK_RATE as f32 / self.setup.rate).round() as u32;
        self.timestamp = self.timestamp.wrapping_add(step);

        let mut frames = Vec::with_capacity(packets.iter().map(|packet| packet.len() + 4).sum());
        for packet in packets {
            frames.extend_from_slice(&[INTERLEAVED, channel]);
            frames.extend_from_slice(&(packet.len() as u16).to_be_bytes());
            frames.extend_from_slice(&packet);
        }
        frames
    }
}

fn parts(setup: &Setup) -> (Picture, Encoder, Interval) {
    let mut timer = interval(Duration::from_secs_f32(1.0 / setup.rate));
    // A late picture delays the ones after it. Sending them in a burst to
    // catch up is not what a camera does.
    timer.set_missed_tick_behavior(MissedTickBehavior::Delay);
    (
        Picture::new(setup.size, &setup.lines),
        Encoder::new(setup.size, setup.rate),
        timer,
    )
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
    fn only_rtp_over_the_rtsp_connection_is_a_transport() {
        let channels = |header: &str| {
            let request = Request::builder(Method::Setup, Version::V1_0)
                .header(headers::TRANSPORT, header)
                .build(Vec::new());
            let transports = request.typed_header::<Transports>().unwrap().unwrap();
            transports.iter().find_map(interleaved)
        };
        assert_eq!(
            channels("RTP/AVP/TCP;unicast;interleaved=0-1"),
            Some((0, 1))
        );
        assert_eq!(
            channels("RTP/AVP/TCP;unicast;interleaved=4-5"),
            Some((4, 5))
        );
        assert_eq!(channels("RTP/AVP/TCP;unicast;interleaved=6"), Some((6, 7)));
        assert_eq!(channels("RTP/AVP/TCP;unicast"), Some((0, 1)));
        // The first that can be served, of several.
        assert_eq!(
            channels("RTP/AVP;unicast;client_port=5000-5001,RTP/AVP/TCP;unicast;interleaved=2-3"),
            Some((2, 3))
        );
        assert_eq!(channels("RTP/AVP;unicast;client_port=5000-5001"), None);
        assert_eq!(channels("RTP/AVP/UDP;unicast;client_port=5000-5001"), None);
        assert_eq!(channels("RTP/SAVP/TCP;unicast;interleaved=0-1"), None);
    }
}
