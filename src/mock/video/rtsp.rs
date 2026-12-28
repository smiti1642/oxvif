//! The RTSP server of a mock camera.
//!
//! Every profile has its own address,
//! `rtsp://<host>:<port>/mock/stream/<ProfileToken>`. Video goes over the RTSP
//! connection itself (interleaved, RFC 2326 section 10.12). A client that asks
//! for UDP is refused with 461 and asks again.
//!
//! Each playing connection has its own picture and its own encoder, or its own
//! place in the file, so each starts with a key picture and none waits for
//! another.

use std::{
    fmt::Write as _,
    fs::File,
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
pub(crate) type Lookup = Arc<dyn Fn(&str) -> Option<Source> + Send + Sync>;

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
            () = due(&mut connection) => {
                write(&mut socket, &connection.picture().await?).await?;
            }
            () = sleep_until(idle), if waiting => return None,
        }
    }
}

/// Ends when the next picture of a playing connection is due. Never ends for
/// one that is not playing.
async fn due(connection: &mut Connection) {
    match connection.playing() {
        Some(playing) => sleep_until(playing.due).await,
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
    /// when the stream is over: the profile or its encoder is gone, or the
    /// file can no longer be read.
    async fn picture(&mut self) -> Option<Vec<u8>> {
        let session = self.session.as_mut()?;
        let playing = session.playing.as_mut()?;
        let source = (self.lookup)(&session.token)?;
        playing.next(source, session.channels.0).await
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
        let Some((source, base)) = found else {
            return plain(StatusCode::NotFound);
        };
        reply(StatusCode::Ok)
            .header(headers::CONTENT_TYPE, "application/sdp")
            .header(headers::CONTENT_BASE, base.as_str())
            .build(description(&source).into_bytes())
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
        })
    }

    /// The RTP timestamp of the next picture.
    fn timestamp(&self) -> u32 {
        match &self.feed {
            Feed::Picture(drawn) => drawn.timestamp,
            Feed::Movie(reel) => reel.timestamp(),
        }
    }

    /// The next picture, as interleaved RTP on `channel`. `None` when the
    /// stream cannot go on.
    async fn next(&mut self, source: Source, channel: u8) -> Option<Vec<u8>> {
        let shot = match (&mut self.feed, source) {
            (Feed::Picture(drawn), Source::Picture(setup)) => drawn.next(setup),
            (Feed::Movie(reel), Source::Movie(_)) => reel.next().await?,
            // A camera plays a file or the test picture for as long as it runs.
            _ => return None,
        };
        // A late picture delays the ones after it. Sending them in a burst to
        // catch up is not what a camera does.
        self.due = (self.due + shot.lasts).max(Instant::now());

        let packets = self.packets.packets(&shot.units, shot.timestamp);
        let mut frames = Vec::with_capacity(packets.iter().map(|packet| packet.len() + 4).sum());
        for packet in packets {
            frames.extend_from_slice(&[INTERLEAVED, channel]);
            frames.extend_from_slice(&(packet.len() as u16).to_be_bytes());
            frames.extend_from_slice(&packet);
        }
        Some(frames)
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
        let shown = i128::from(self.time) + i128::from(sample.shown_after);
        let ticks = shown * i128::from(rtp::CLOCK_RATE) / i128::from(self.movie.timescale);
        self.start.wrapping_add(ticks as u32)
    }

    /// The next picture. `None` when the file can no longer be read.
    async fn next(&mut self) -> Option<Shot> {
        let sample = self.movie.samples[self.next];
        let timestamp = self.timestamp();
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
