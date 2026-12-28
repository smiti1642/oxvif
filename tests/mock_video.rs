//! The video of a mock camera, played over a real TCP connection.
//!
//! The client here is written against the RTSP and RTP specifications and
//! shares no code with the server, and the parameter sets are read with
//! `h264-reader`. What it cannot show is that a picture *looks* right: that is
//! what the decoder in `src/mock/video/h264/tests.rs` and the external decoder
//! check described there are for.
//!
//! The files a camera plays are written by `mp4-atom` (`support/movie.rs`),
//! which shares no code with the reader either.
//!
//! Run with: `cargo test --all-features --test mock_video`
#![cfg(feature = "mock-server")]

#[path = "support/movie.rs"]
mod movie;

use std::{
    io::Write as _,
    time::{Duration, Instant},
};

use h264_reader::{
    nal::sps::SeqParameterSet,
    rbsp::{BitReader, decode_nal},
};
use oxvif::mock::{DeviceState, MockServer};
use oxvif::{OnvifClient, OnvifSession};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

/// No step of these tests waits longer than this.
const PATIENCE: Duration = Duration::from_secs(10);
/// More frames than a stream sends while a reply or the end of a connection
/// is on its way. A test that sees this many fails; it does not wait for ever.
const FRAMES_IN_PASSING: usize = 200;

const NAL_SPS: u8 = 7;
const NAL_PPS: u8 = 8;
const NAL_IDR: u8 = 5;
const NAL_SLICE: u8 = 1;

/// The default device with small, fast streams, so a debug build keeps up.
/// `Profile_1` has `VEC_1` and `Profile_2` has `VEC_2`, and they differ.
fn small_streams() -> DeviceState {
    let mut state = DeviceState::default();
    for (token, width, height, rate, gop) in [
        ("VEC_1", 320, 180, 20.0, 4),
        ("VEC_2", 176, 144, 10.0, 1000),
    ] {
        let encoder = state.video_encoders.iter_mut().find(|e| e.token == token);
        let encoder = encoder.expect("a default encoder");
        (encoder.width, encoder.height) = (width, height);
        (encoder.frame_rate_limit, encoder.gov_length) = (rate, gop);
    }
    state
}

async fn camera(state: DeviceState) -> (MockServer, OnvifSession) {
    let server = MockServer::builder()
        .initial_state(state)
        .start()
        .await
        .expect("start mock server");
    let session = OnvifSession::builder(server.device_url())
        .build()
        .await
        .expect("build session");
    (server, session)
}

/// The address of a profile's stream, which both media services must agree on.
async fn stream_address(session: &OnvifSession, token: &str) -> String {
    let client = OnvifClient::new("");
    let capabilities = session.capabilities();
    let media = capabilities.media.url.as_deref().expect("Media1");
    let media2 = capabilities.media2.url.as_deref().expect("Media2");
    let one = client.get_stream_uri(media, token).await.expect("Media1");
    let two = client.get_stream_uri_media2(media2, token).await;
    assert_eq!(one.uri, two.expect("Media2"), "both services, one stream");
    one.uri
}

#[track_caller]
fn assert_fault(error: oxvif::OnvifError, code: &str, reason: &str) {
    match error {
        oxvif::OnvifError::Soap(oxvif::soap::SoapError::Fault {
            code: got_code,
            reason: got_reason,
            ..
        }) => assert_eq!((got_code.as_str(), got_reason.as_str()), (code, reason)),
        other => panic!("expected a fault, got {other:?}"),
    }
}

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Reply {
    #[track_caller]
    fn header(&self, name: &str) -> &str {
        let found = self
            .headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name));
        &found.unwrap_or_else(|| panic!("no {name} header")).1
    }
}

/// One RTP packet, taken apart.
struct Packet {
    marker: bool,
    payload_type: u8,
    sequence: u16,
    timestamp: u32,
    source: u32,
    payload: Vec<u8>,
}

/// The packets of one picture and the NAL units they carry.
struct Picture {
    packets: Vec<Packet>,
    units: Vec<Vec<u8>>,
}

impl Picture {
    fn kinds(&self) -> Vec<u8> {
        self.units.iter().map(|unit| unit[0] & 0x1f).collect()
    }

    fn timestamp(&self) -> u32 {
        self.packets[0].timestamp
    }
}

/// A minimal RTSP client that plays over the RTSP connection.
struct Player {
    socket: TcpStream,
    buffer: Vec<u8>,
    /// The stream is H.265 (RFC 7798) and not H.264 (RFC 6184).
    h265: bool,
    sequence: u32,
    /// Interleaved frames that arrived while a reply was awaited.
    frames: std::collections::VecDeque<(u8, Vec<u8>)>,
}

impl Player {
    async fn connect(address: &str) -> Self {
        let authority = address.strip_prefix("rtsp://").expect("an rtsp address");
        let authority = authority.split('/').next().expect("host and port");
        let socket = timeout(PATIENCE, TcpStream::connect(authority)).await;
        Self {
            socket: socket.expect("connect in time").expect("connect"),
            buffer: Vec::new(),
            h265: false,
            sequence: 0,
            frames: Default::default(),
        }
    }

    async fn more(&mut self) -> bool {
        let mut chunk = [0; 8192];
        let read = timeout(PATIENCE, self.socket.read(&mut chunk)).await;
        match read.expect("the server answers in time") {
            Ok(count) if count > 0 => {
                self.buffer.extend_from_slice(&chunk[..count]);
                true
            }
            _ => false,
        }
    }

    /// The next thing the server sent: an interleaved frame or a reply.
    /// `None` when it closed the connection.
    async fn next(&mut self) -> Option<Result<(u8, Vec<u8>), Reply>> {
        loop {
            if self.buffer.first() == Some(&b'$') {
                if self.buffer.len() >= 4 {
                    let length = usize::from(u16::from_be_bytes([self.buffer[2], self.buffer[3]]));
                    if self.buffer.len() >= 4 + length {
                        let frame: Vec<u8> = self.buffer.drain(..4 + length).collect();
                        return Some(Ok((frame[1], frame[4..].to_vec())));
                    }
                }
            } else if let Some(end) = self.buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8(self.buffer[..end].to_vec()).expect("a text head");
                let mut lines = head.split("\r\n");
                let status = lines.next().expect("a status line");
                let status = status.strip_prefix("RTSP/1.0 ").expect("an RTSP/1.0 reply");
                let status = status[..3].parse().expect("a status code");
                let headers: Vec<(String, String)> = lines
                    .map(|line| line.split_once(':').expect("a header"))
                    .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
                    .collect();
                let length = headers
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case("Content-Length"))
                    .map_or(0, |(_, value)| value.parse().expect("a length"));
                if self.buffer.len() >= end + 4 + length {
                    let message: Vec<u8> = self.buffer.drain(..end + 4 + length).collect();
                    let body = String::from_utf8(message[end + 4..].to_vec()).expect("text");
                    return Some(Err(Reply {
                        status,
                        headers,
                        body,
                    }));
                }
            }
            if !self.more().await {
                return None;
            }
        }
    }

    async fn request(&mut self, method: &str, address: &str, headers: &[(&str, &str)]) -> Reply {
        self.sequence += 1;
        let mut text = format!("{method} {address} RTSP/1.0\r\nCSeq: {}\r\n", self.sequence);
        for (name, value) in headers {
            text.push_str(&format!("{name}: {value}\r\n"));
        }
        text.push_str("\r\n");
        self.socket.write_all(text.as_bytes()).await.expect("send");
        loop {
            match self
                .next()
                .await
                .expect("a reply before the connection closes")
            {
                Ok(frame) => {
                    self.frames.push_back(frame);
                    assert!(self.frames.len() < FRAMES_IN_PASSING, "no reply came");
                }
                Err(reply) => {
                    assert_eq!(reply.header("CSeq"), self.sequence.to_string());
                    assert_eq!(reply.header("Server"), "oxvif-mock");
                    return reply;
                }
            }
        }
    }

    /// The connection ends, after no more than the frames already on their
    /// way.
    async fn ends(&mut self) {
        let mut frames = 0;
        while let Some(sent) = self.next().await {
            assert!(sent.is_ok(), "only pictures already on their way");
            frames += 1;
            assert!(frames < FRAMES_IN_PASSING, "the stream went on");
        }
    }

    /// The next RTP packet on `channel`.
    async fn packet(&mut self, channel: u8) -> Packet {
        let (on, data) = match self.frames.pop_front() {
            Some(frame) => frame,
            None => match self.next().await.expect("a packet before the stream ends") {
                Ok(frame) => frame,
                Err(reply) => panic!("an unasked reply, status {}", reply.status),
            },
        };
        assert_eq!(on, channel, "the channel SETUP agreed on");
        assert_eq!(data[0], 0x80, "RTP version 2, nothing optional");
        Packet {
            marker: data[1] & 0x80 != 0,
            payload_type: data[1] & 0x7f,
            sequence: u16::from_be_bytes([data[2], data[3]]),
            timestamp: u32::from_be_bytes([data[4], data[5], data[6], data[7]]),
            source: u32::from_be_bytes([data[8], data[9], data[10], data[11]]),
            payload: data[12..].to_vec(),
        }
    }

    /// The packets up to the next marker, and their NAL units.
    async fn picture(&mut self, channel: u8) -> Picture {
        let mut packets: Vec<Packet> = Vec::new();
        let mut units: Vec<Vec<u8>> = Vec::new();
        // A unit sent in fragments whose last fragment has not come.
        let mut open = false;
        loop {
            let packet = self.packet(channel).await;
            let payload = &packet.payload;
            assert!(
                payload.len() + 12 <= 1400,
                "a packet fits an Ethernet frame"
            );
            if let Some(first) = packets.first() {
                assert_eq!(
                    packet.timestamp, first.timestamp,
                    "the marker ends a picture before the next one starts"
                );
            }
            // The type of the payload, and for a fragment the header of the
            // unit it is a part of and the bytes before the fragment itself.
            let (kind, fragment) = if self.h265 {
                let kind = payload[0] >> 1 & 0x3f;
                let unit = [payload[0] & 0x81 | (payload[2] & 0x3f) << 1, payload[1]];
                (kind, (kind == 49).then(|| (unit.to_vec(), 3)))
            } else {
                let kind = payload[0] & 0x1f;
                let unit = [payload[0] & 0xe0 | payload[1] & 0x1f];
                (kind, (kind == 28).then(|| (unit.to_vec(), 2)))
            };
            match fragment {
                Some((unit, header)) => {
                    let flags = payload[header - 1];
                    let (start, end) = (flags & 0x80 != 0, flags & 0x40 != 0);
                    assert_eq!(start, !open, "a unit starts once, in its first fragment");
                    if start {
                        units.push(unit);
                    }
                    let unit = units.last_mut().expect("a unit that was started");
                    unit.extend_from_slice(&payload[header..]);
                    open = !end;
                }
                None => {
                    let single = if self.h265 { 0..=47 } else { 1..=23 };
                    assert!(single.contains(&kind), "unexpected payload type {kind}");
                    assert!(!open, "a unit in fragments ends before the next unit");
                    units.push(payload.clone());
                }
            }
            let last = packet.marker;
            packets.push(packet);
            if last {
                assert!(
                    !open,
                    "the last fragment of a unit says that it is the last"
                );
                return Picture { packets, units };
            }
        }
    }

    /// DESCRIBE, SETUP and PLAY. Gives the description, the SETUP reply and
    /// the PLAY reply.
    async fn play(&mut self, address: &str) -> (Reply, Reply, Reply) {
        let described = self
            .request("DESCRIBE", address, &[("Accept", "application/sdp")])
            .await;
        assert_eq!(described.status, 200);
        let base = described.header("Content-Base").to_owned();
        let track = format!("{base}track1");
        let transport = ("Transport", "RTP/AVP/TCP;unicast;interleaved=0-1");
        let set_up = self.request("SETUP", &track, &[transport]).await;
        assert_eq!(set_up.status, 200);
        let session = session_id(&set_up);
        let playing = self.request("PLAY", &base, &[("Session", &session)]).await;
        assert_eq!(playing.status, 200);
        (described, set_up, playing)
    }
}

fn session_id(reply: &Reply) -> String {
    let id = reply.header("Session").split(';').next().expect("an id");
    id.to_owned()
}

/// The value of `name=` in a `;`-separated list.
#[track_caller]
fn parameter<'a>(list: &'a str, name: &str) -> &'a str {
    let found = list
        .split(';')
        .find_map(|part| part.trim().strip_prefix(name)?.strip_prefix('='));
    found.unwrap_or_else(|| panic!("no {name} in {list}"))
}

fn dimensions(sps: &[u8]) -> (u32, u32) {
    assert_eq!(sps[0] & 0x1f, NAL_SPS);
    let payload = decode_nal(sps).expect("a NAL unit");
    let sps = SeqParameterSet::from_bits(BitReader::new(&payload[..])).expect("an SPS");
    sps.pixel_dimensions().expect("dimensions")
}

fn base64(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut bits, mut count) = (0u32, 0);
    for byte in text.bytes().filter(|&byte| byte != b'=') {
        let value = ALPHABET.iter().position(|&c| c == byte).expect("base64");
        bits = bits << 6 | value as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    out
}

#[tokio::test]
async fn a_stream_address_plays_the_h264_its_description_announces() {
    let (server, session) = camera(small_streams()).await;
    let address = stream_address(&session, "Profile_1").await;
    assert_eq!(
        address,
        format!(
            "rtsp://127.0.0.1:{}/mock/stream/Profile_1",
            server.rtsp_port()
        )
    );

    let mut player = Player::connect(&address).await;
    let options = player.request("OPTIONS", &address, &[]).await;
    assert_eq!(options.status, 200);
    assert_eq!(
        options.header("Public"),
        "OPTIONS, DESCRIBE, SETUP, PLAY, PAUSE, TEARDOWN, GET_PARAMETER, SET_PARAMETER"
    );

    let (described, set_up, playing) = player.play(&address).await;
    assert_eq!(described.header("Content-Type"), "application/sdp");
    assert_eq!(described.header("Content-Base"), format!("{address}/"));
    let sdp: Vec<&str> = described.body.split("\r\n").collect();
    for line in [
        "m=video 0 RTP/AVP 96",
        "a=rtpmap:96 H264/90000",
        "a=framerate:20",
        "a=control:track1",
    ] {
        assert!(sdp.contains(&line), "{line} in {sdp:?}");
    }
    let format = sdp.iter().find_map(|line| line.strip_prefix("a=fmtp:96 "));
    let format = format.expect("a format line");
    assert_eq!(parameter(format, "packetization-mode"), "1");
    let sets: Vec<Vec<u8>> = parameter(format, "sprop-parameter-sets")
        .split(',')
        .map(base64)
        .collect();
    assert_eq!(sets.len(), 2);
    assert_eq!(dimensions(&sets[0]), (320, 180));
    assert_eq!(sets[1][0] & 0x1f, NAL_PPS);
    let profile_level = format!("{:02X}{:02X}{:02X}", sets[0][1], sets[0][2], sets[0][3]);
    assert_eq!(parameter(format, "profile-level-id"), profile_level);
    assert_eq!(&profile_level[..4], "42C0", "Constrained Baseline");

    let transport = set_up.header("Transport");
    assert!(
        transport.starts_with("RTP/AVP/TCP;unicast;interleaved=0-1;"),
        "{transport}"
    );
    let source = u32::from_str_radix(parameter(transport, "ssrc"), 16).expect("an SSRC");
    assert_eq!(parameter(set_up.header("Session"), "timeout"), "60");
    assert_eq!(playing.header("Session"), session_id(&set_up));
    let first = playing.header("RTP-Info");
    assert_eq!(parameter(first, "url"), format!("{address}/track1"));
    let first_sequence: u16 = parameter(first, "seq").parse().expect("a sequence number");
    let first_time: u32 = parameter(first, "rtptime").parse().expect("a timestamp");

    // A key picture every four pictures, at 20 pictures a second.
    let mut pictures = Vec::new();
    for _ in 0..9 {
        pictures.push(player.picture(0).await);
    }
    let kinds: Vec<Vec<u8>> = pictures.iter().map(Picture::kinds).collect();
    let key = vec![NAL_SPS, NAL_PPS, NAL_IDR];
    let between = vec![NAL_SLICE];
    for (index, kinds) in kinds.iter().enumerate() {
        let expected = if index % 4 == 0 { &key } else { &between };
        assert_eq!(kinds, expected, "picture {index}");
    }
    // The stream starts with the parameter sets the description gave.
    assert_eq!(pictures[0].units[..2], sets[..]);
    assert_eq!(pictures[4].units[..2], sets[..]);

    let mut sequence = first_sequence;
    for (index, picture) in pictures.iter().enumerate() {
        let time = first_time.wrapping_add(index as u32 * 90_000 / 20);
        assert_eq!(picture.timestamp(), time, "picture {index}");
        for (place, packet) in picture.packets.iter().enumerate() {
            assert_eq!(packet.sequence, sequence, "picture {index} packet {place}");
            sequence = sequence.wrapping_add(1);
            assert_eq!(packet.timestamp, time, "one timestamp a picture");
            assert_eq!(packet.payload_type, 96);
            assert_eq!(packet.source, source, "the SSRC of SETUP");
            assert_eq!(packet.marker, place == picture.packets.len() - 1);
        }
    }

    let session = session_id(&set_up);
    let ended = player
        .request("TEARDOWN", &address, &[("Session", &session)])
        .await;
    assert_eq!(ended.status, 200);
    // The session is gone with it.
    let again = player
        .request("PLAY", &address, &[("Session", &session)])
        .await;
    assert_eq!(again.status, 454);
}

#[tokio::test]
async fn each_profile_plays_the_stream_of_its_own_encoder() {
    let (_server, session) = camera(small_streams()).await;
    for (token, size, step) in [
        ("Profile_1", (320, 180), 90_000 / 20),
        ("Profile_2", (176, 144), 90_000 / 10),
    ] {
        let address = stream_address(&session, token).await;
        assert!(
            address.ends_with(&format!("/mock/stream/{token}")),
            "{address}"
        );
        let mut player = Player::connect(&address).await;
        player.play(&address).await;
        let first = player.picture(0).await;
        assert_eq!(first.kinds(), [NAL_SPS, NAL_PPS, NAL_IDR], "{token}");
        assert_eq!(dimensions(&first.units[0]), size, "{token}");
        let second = player.picture(0).await;
        assert_eq!(
            second.timestamp().wrapping_sub(first.timestamp()),
            step,
            "{token}"
        );
    }
}

#[tokio::test]
async fn a_playing_stream_follows_a_change_of_its_encoder() {
    let (server, session) = camera(small_streams()).await;
    // Profile_2 has a key picture every 1000 pictures: none comes by itself.
    let address = stream_address(&session, "Profile_2").await;
    let mut player = Player::connect(&address).await;
    player.play(&address).await;
    let first = player.picture(0).await;
    assert_eq!(dimensions(&first.units[0]), (176, 144));
    for _ in 0..2 {
        assert_eq!(player.picture(0).await.kinds(), [NAL_SLICE]);
    }

    server.device().modify(|state| {
        let encoder = state.video_encoders.iter_mut().find(|e| e.token == "VEC_2");
        let encoder = encoder.expect("VEC_2");
        (encoder.width, encoder.height) = (352, 288);
    });
    // Pictures already on their way may still come. Then the stream starts
    // again with the parameter sets of the new size.
    let mut waited = 0;
    let changed = loop {
        let picture = player.picture(0).await;
        if picture.kinds() != [NAL_SLICE] {
            break picture;
        }
        waited += 1;
        assert!(waited < 5, "the change did not reach the stream");
    };
    assert_eq!(changed.kinds(), [NAL_SPS, NAL_PPS, NAL_IDR]);
    assert_eq!(dimensions(&changed.units[0]), (352, 288));

    // A profile that loses its encoder has no stream: the connection ends.
    server.device().modify(|state| {
        let profile = state
            .profiles
            .profiles
            .iter_mut()
            .find(|p| p.token == "Profile_2");
        profile.expect("Profile_2").video_encoder_config_token = None;
    });
    player.ends().await;
}

#[tokio::test]
async fn pause_stops_the_pictures_and_play_starts_with_a_key_picture() {
    let (_server, session) = camera(small_streams()).await;
    let address = stream_address(&session, "Profile_2").await;
    let mut player = Player::connect(&address).await;
    let (_, set_up, _) = player.play(&address).await;
    let session = session_id(&set_up);
    assert_eq!(player.picture(0).await.kinds(), [NAL_SPS, NAL_PPS, NAL_IDR]);
    assert_eq!(player.picture(0).await.kinds(), [NAL_SLICE]);

    let paused = player
        .request("PAUSE", &address, &[("Session", &session)])
        .await;
    assert_eq!(paused.status, 200);
    player.frames.clear();
    // Three picture times pass and nothing comes.
    let quiet = timeout(Duration::from_millis(300), player.next()).await;
    assert!(quiet.is_err(), "a paused stream sends nothing");

    // A request that keeps the session alive is answered meanwhile.
    let kept = player
        .request("GET_PARAMETER", &address, &[("Session", &session)])
        .await;
    assert_eq!(kept.status, 200);

    let resumed = player
        .request("PLAY", &address, &[("Session", &session)])
        .await;
    assert_eq!(resumed.status, 200);
    // Key pictures are 1000 apart, so this one is there because of PLAY.
    assert_eq!(player.picture(0).await.kinds(), [NAL_SPS, NAL_PPS, NAL_IDR]);
}

#[tokio::test]
async fn what_is_not_a_stream_is_refused() {
    let mut state = small_streams();
    let mut bare = state.profiles.profiles[0].clone();
    bare.token = "NoVideo".into();
    bare.video_encoder_config_token = None;
    state.profiles.profiles.push(bare);
    let (_server, session) = camera(state).await;

    let client = OnvifClient::new("");
    let capabilities = session.capabilities();
    let media = capabilities.media.url.as_deref().expect("Media1");
    let media2 = capabilities.media2.url.as_deref().expect("Media2");
    for (token, code, reason) in [
        ("Lens_9", "ter:NoProfile", "Profile not found: Lens_9"),
        (
            "NoVideo",
            "ter:IncompleteConfiguration",
            "Profile NoVideo has no video encoder configuration",
        ),
    ] {
        let one = client.get_stream_uri(media, token).await.unwrap_err();
        assert_fault(one, code, reason);
        let two = client
            .get_stream_uri_media2(media2, token)
            .await
            .unwrap_err();
        assert_fault(two, code, reason);
    }

    let address = stream_address(&session, "Profile_1").await;
    let root = address
        .strip_suffix("/mock/stream/Profile_1")
        .expect("the address");
    let mut player = Player::connect(&address).await;
    for other in [
        "/mock/stream/Lens_9",
        "/mock/stream/NoVideo",
        "/mock/stream/",
        "/mock/h265",
        "/mock/stream/Profile_1/track2",
    ] {
        let other = format!("{root}{other}");
        assert_eq!(
            player.request("DESCRIBE", &other, &[]).await.status,
            404,
            "{other}"
        );
        let transport = ("Transport", "RTP/AVP/TCP;unicast;interleaved=0-1");
        assert_eq!(
            player.request("SETUP", &other, &[transport]).await.status,
            404,
            "{other}"
        );
    }

    // UDP is refused in the way that makes a client ask again for TCP.
    let track = format!("{address}/track1");
    let udp = ("Transport", "RTP/AVP;unicast;client_port=50000-50001");
    assert_eq!(player.request("SETUP", &track, &[udp]).await.status, 461);
    assert_eq!(player.request("SETUP", &track, &[]).await.status, 461);

    // Nothing plays without a session, or with the session of somebody else.
    assert_eq!(player.request("PLAY", &address, &[]).await.status, 454);
    let tcp = ("Transport", "RTP/AVP/TCP;unicast;interleaved=2-3");
    let set_up = player.request("SETUP", &track, &[tcp]).await;
    assert_eq!(set_up.status, 200);
    assert!(set_up.header("Transport").contains(";interleaved=2-3;"));
    for method in ["PLAY", "PAUSE", "TEARDOWN"] {
        let other = player
            .request(method, &address, &[("Session", "0000000000000000")])
            .await;
        assert_eq!(other.status, 454, "{method}");
    }

    let announced = player.request("ANNOUNCE", &address, &[]).await;
    assert_eq!(announced.status, 405);
    assert!(
        announced
            .header("Allow")
            .starts_with("OPTIONS, DESCRIBE, SETUP, PLAY")
    );

    // After all that the session still plays, on the channels it asked for.
    let session = session_id(&set_up);
    assert_eq!(
        player
            .request("PLAY", &address, &[("Session", &session)])
            .await
            .status,
        200
    );
    assert_eq!(player.picture(2).await.kinds(), [NAL_SPS, NAL_PPS, NAL_IDR]);

    // What is not RTSP is answered once and the connection closed.
    let mut stranger = Player::connect(&address).await;
    stranger
        .socket
        .write_all(b"GET / HTTP/1.1\r\n\r\n")
        .await
        .expect("send");
    let refused = stranger
        .next()
        .await
        .expect("an answer")
        .expect_err("a reply");
    assert_eq!(refused.status, 400);
    assert!(
        stranger.next().await.is_none(),
        "then the connection is closed"
    );
}

#[tokio::test]
async fn a_token_of_any_text_is_one_part_of_the_address() {
    let mut state = small_streams();
    let mut odd = state.profiles.profiles[0].clone();
    odd.token = "Lens 2/main&主".into();
    state.profiles.profiles.push(odd);
    let (_server, session) = camera(state).await;

    let address = stream_address(&session, "Lens 2/main&主").await;
    assert!(
        address.ends_with("/mock/stream/Lens%202%2Fmain%26%E4%B8%BB"),
        "{address}"
    );
    let mut player = Player::connect(&address).await;
    let (described, ..) = player.play(&address).await;
    assert_eq!(described.header("Content-Base"), format!("{address}/"));
    // It shares the encoder of Profile_1.
    assert_eq!(dimensions(&player.picture(0).await.units[0]), (320, 180));
}

/// A picture of a test file: NAL units of these sizes, the first with this
/// header. `seed` makes its bytes its own.
fn stored(seed: u8, header: &[u8], sizes: &[usize], key: bool) -> movie::Picture {
    let units = sizes.iter().enumerate().map(|(unit, &size)| {
        let body = (0..size).map(|byte| seed.wrapping_mul(29).wrapping_add((unit + byte) as u8));
        header.iter().copied().chain(body).collect()
    });
    movie::Picture {
        units: units.collect(),
        duration: 40,
        shown_after: 0,
        key,
    }
}

fn written(file: &movie::Movie) -> tempfile::NamedTempFile {
    let mut on_disk = tempfile::NamedTempFile::new().expect("a temporary file");
    on_disk.write_all(&file.bytes()).expect("write it");
    on_disk
}

async fn camera_playing(file: &std::path::Path) -> (MockServer, OnvifSession) {
    let server = MockServer::builder()
        .video_file(file)
        .start()
        .await
        .expect("start mock server");
    let session = OnvifSession::builder(server.device_url())
        .build()
        .await
        .expect("build session");
    (server, session)
}

#[tokio::test]
async fn a_video_file_is_sent_as_it_is_stored_and_again_from_its_start() {
    const IDR: [u8; 1] = [0x65];
    const SLICE: [u8; 1] = [0x41];
    // Two key pictures in five, one unit too large for a packet, durations
    // that differ, and pictures shown in another order than they are stored.
    let mut pictures = vec![
        stored(1, &IDR, &[3000, 12], true),
        stored(2, &SLICE, &[90], false),
        stored(3, &SLICE, &[1], false),
        stored(4, &IDR, &[700], true),
        stored(5, &SLICE, &[40, 41], false),
    ];
    for (picture, (duration, shown_after)) in
        pictures
            .iter_mut()
            .zip([(30, 60), (35, 0), (25, -20), (30, 60), (40, 0)])
    {
        (picture.duration, picture.shown_after) = (duration, shown_after);
    }
    let file = movie::Movie {
        chunks: vec![2],
        between_chunks: 3,
        ..movie::Movie::plain(pictures.clone())
    };
    let movie::Coding::H264(sets) = file.coding.clone() else {
        unreachable!()
    };
    let on_disk = written(&file);
    let (_server, session) = camera_playing(on_disk.path()).await;

    // The file is the stream of every profile, whatever its encoder says.
    let address = stream_address(&session, "Profile_1").await;
    let other = stream_address(&session, "Profile_2").await;
    let mut player = Player::connect(&address).await;
    let of_other = player.request("DESCRIBE", &other, &[]).await;

    let started = Instant::now();
    let (described, _, playing) = player.play(&address).await;
    assert_eq!(described.body, of_other.body);
    let sdp: Vec<&str> = described.body.split("\r\n").collect();
    for line in [
        "m=video 0 RTP/AVP 96",
        "a=rtpmap:96 H264/90000",
        // Profile, constraints and level of the file's parameter set, then
        // both parameter sets.
        "a=fmtp:96 packetization-mode=1;profile-level-id=42C01E;\
         sprop-parameter-sets=Z0LAHqo=,aM44",
        "a=control:track1",
    ] {
        assert!(sdp.contains(&line), "{line} in {sdp:?}");
    }
    assert_eq!(base64("Z0LAHqo="), sets[0]);
    assert_eq!(base64("aM44"), sets[1]);
    // The rate of the pictures is that of the file, which the description
    // does not state.
    assert!(!described.body.contains("a=framerate"), "{sdp:?}");

    let first = playing.header("RTP-Info");
    let first_time: u32 = parameter(first, "rtptime").parse().expect("a timestamp");
    let mut sequence: u16 = parameter(first, "seq").parse().expect("a sequence number");

    // Two and a half times through the file.
    let mut decoded_at = 0_i64;
    for index in 0..12 {
        let stored = &pictures[index % pictures.len()];
        let sent = player.picture(0).await;
        // A viewer may start at any key picture, so each brings the
        // parameter sets.
        let mut units = if stored.key {
            sets.to_vec()
        } else {
            Vec::new()
        };
        units.extend(stored.units.iter().cloned());
        assert_eq!(sent.units, units, "picture {index}");

        // A millisecond in the file is 90 ticks of the RTP clock. The
        // timestamp says when a picture is shown, and PLAY gave that of the
        // first picture.
        let shown_at = decoded_at + i64::from(stored.shown_after - pictures[0].shown_after);
        let shown_at = shown_at * 90;
        assert_eq!(
            sent.timestamp(),
            first_time.wrapping_add(shown_at as u32),
            "picture {index}"
        );
        decoded_at += i64::from(stored.duration);

        for packet in &sent.packets {
            assert_eq!(packet.payload_type, 96);
            assert_eq!(packet.sequence, sequence, "picture {index}");
            sequence = sequence.wrapping_add(1);
        }
    }
    // Twelve pictures were sent, so eleven have had their time.
    let eleven: u64 = (0..11)
        .map(|index| u64::from(pictures[index % 5].duration))
        .sum();
    assert!(
        started.elapsed() >= Duration::from_millis(eleven),
        "pictures are sent at the pace of the file, not as fast as it reads"
    );
}

#[tokio::test]
async fn an_h265_file_is_announced_and_packed_as_h265() {
    // An IDR picture and a trailing picture, in layer 0.
    const IDR: [u8; 2] = [19 << 1, 1];
    const TRAILING: [u8; 2] = [1 << 1, 1];
    let sets = [
        vec![32 << 1, 1, 0x0c, 0x01],
        vec![33 << 1, 1, 0x01, 0x60, 0x00],
        vec![34 << 1, 1, 0xc1],
    ];
    let pictures = vec![
        stored(7, &IDR, &[5000, 30], true),
        stored(8, &TRAILING, &[64], false),
        stored(9, &TRAILING, &[2900], false),
    ];
    let file = movie::Movie {
        coding: movie::Coding::H265(sets.clone()),
        timescale: 90_000,
        ..movie::Movie::plain(pictures.clone())
    };
    let on_disk = written(&file);
    let (_server, session) = camera_playing(on_disk.path()).await;
    let address = stream_address(&session, "Profile_1").await;

    let mut player = Player::connect(&address).await;
    player.h265 = true;
    let (described, _, playing) = player.play(&address).await;
    let sdp: Vec<&str> = described.body.split("\r\n").collect();
    for line in [
        "m=video 0 RTP/AVP 96",
        "a=rtpmap:96 H265/90000",
        "a=fmtp:96 sprop-vps=QAEMAQ==;sprop-sps=QgEBYAA=;sprop-pps=RAHB",
    ] {
        assert!(sdp.contains(&line), "{line} in {sdp:?}");
    }
    for (text, set) in ["QAEMAQ==", "QgEBYAA=", "RAHB"].into_iter().zip(&sets) {
        assert_eq!(&base64(text), set);
    }

    let first_time: u32 = parameter(playing.header("RTP-Info"), "rtptime")
        .parse()
        .expect("a timestamp");
    for index in 0..7 {
        let stored = &pictures[index % pictures.len()];
        let sent = player.picture(0).await;
        let mut units = if stored.key {
            sets.to_vec()
        } else {
            Vec::new()
        };
        units.extend(stored.units.iter().cloned());
        assert_eq!(sent.units, units, "picture {index}");
        // The file counts time at the rate of the RTP clock.
        assert_eq!(
            sent.timestamp(),
            first_time.wrapping_add(index as u32 * 40),
            "picture {index}"
        );
        // 5000 and 2900 bytes do not fit a packet: these went in fragments.
        let fragments = sent.packets.iter().filter(|p| p.payload[0] >> 1 == 49);
        let expected = match index % 3 {
            0 => 5002_usize.div_ceil(1400 - 12 - 3),
            1 => 0,
            _ => 2902_usize.div_ceil(1400 - 12 - 3),
        };
        assert_eq!(fragments.count(), expected, "picture {index}");
    }
}

#[tokio::test]
async fn a_file_plays_on_the_profiles_that_have_a_stream_address() {
    let file = movie::Movie::plain(vec![stored(1, &[0x65], &[50], true)]);
    let on_disk = written(&file);
    let mut state = DeviceState::default();
    // A size the test picture cannot have. The file does not ask.
    state.video_encoders[0].width = 1281;
    state.profiles.profiles[1].video_encoder_config_token = None;
    let (one, two) = {
        let profiles = &state.profiles.profiles;
        (profiles[0].token.clone(), profiles[1].token.clone())
    };
    let server = MockServer::builder()
        .initial_state(state)
        .video_file(on_disk.path())
        .start()
        .await
        .expect("start mock server");

    let root = format!("rtsp://127.0.0.1:{}/mock/stream", server.rtsp_port());
    let mut player = Player::connect(&root).await;
    for (token, status) in [(one.as_str(), 200), (two.as_str(), 404), ("Lens_9", 404)] {
        let address = format!("{root}/{token}");
        let described = player.request("DESCRIBE", &address, &[]).await;
        assert_eq!(described.status, status, "{token}");
    }
}

/// What the settings page is told about the streams of a camera.
async fn streams_on_the_page(server: &MockServer) -> serde_json::Value {
    let address = server.base_url().trim_start_matches("http://");
    let mut connection = TcpStream::connect(address).await.expect("the camera");
    let request =
        format!("GET /mock/web/state HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n");
    connection.write_all(request.as_bytes()).await.expect("ask");
    let mut answer = String::new();
    connection
        .read_to_string(&mut answer)
        .await
        .expect("an answer");
    let (head, body) = answer.split_once("\r\n\r\n").expect("a body");
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    let mut document: serde_json::Value = serde_json::from_str(body).expect("JSON");
    document["meta"].take()
}

#[tokio::test]
async fn the_settings_page_is_told_where_each_stream_is_and_what_plays() {
    let mut state = DeviceState::default();
    // A size the test picture cannot have, and a profile without a stream.
    state.video_encoders[0].width = 1281;
    let unsized_encoder = state.video_encoders[0].token.clone();
    state.profiles.profiles[1].video_encoder_config_token = None;
    let silent = state.profiles.profiles[1].token.clone();
    let profiles = state.profiles.profiles.clone();

    let file = movie::Movie::plain(vec![stored(1, &[0x65], &[50], true)]);
    let directory = tempfile::tempdir().expect("a directory");
    let on_disk = directory.path().join("yard-91.mp4");
    std::fs::write(&on_disk, file.bytes()).expect("write it");

    for film in [None, Some("yard-91.mp4")] {
        let mut builder = MockServer::builder().initial_state(state.clone());
        if film.is_some() {
            builder = builder.video_file(&on_disk);
        }
        let server = builder.start().await.expect("start mock server");
        let session = OnvifSession::builder(server.device_url()).build().await;
        let session = session.expect("build session");

        let mut expected = Vec::new();
        for profile in profiles.iter().filter(|profile| profile.token != silent) {
            let fits = profile.video_encoder_config_token.as_deref() != Some(&*unsized_encoder);
            expected.push(serde_json::json!({
                "profile": profile.token,
                "address": stream_address(&session, &profile.token).await,
                "plays": film.is_some() || fits,
            }));
        }
        assert!(expected.iter().any(|stream| stream["plays"] == false) || film.is_some());
        assert!(expected.len() > 1, "the fixture needs two streams");

        let meta = streams_on_the_page(&server).await;
        assert_eq!(
            meta["streams"],
            serde_json::Value::Array(expected),
            "{film:?}"
        );
        // The name only: the directory is not the business of who opens the page.
        assert_eq!(meta["video_file"], serde_json::json!(film));
    }
}

#[tokio::test]
async fn a_file_that_cannot_be_played_stops_the_camera_from_starting() {
    let mut notes = tempfile::NamedTempFile::new().expect("a temporary file");
    notes
        .write_all(b"These are the minutes of a meeting, not a film.")
        .expect("write it");
    let error = MockServer::builder()
        .video_file(notes.path())
        .start()
        .await
        .err()
        .expect("no camera");
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert_eq!(
        error.to_string(),
        format!(
            "video file {}: the box at byte 0 does not fit the file: not an MP4 or MOV file, \
             or a damaged one",
            notes.path().display()
        )
    );

    let missing = notes.path().with_extension("mp4");
    let error = MockServer::builder()
        .video_file(&missing)
        .start()
        .await
        .err()
        .expect("no camera");
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    // What follows the name is the text of the operating system.
    let named = format!("video file {}: ", missing.display());
    assert!(error.to_string().starts_with(&named), "{error}");
}

#[tokio::test]
async fn a_file_that_goes_away_ends_its_streams() {
    let pictures = vec![stored(1, &[0x65], &[200], true)];
    let file = movie::Movie::plain(pictures);
    let on_disk = written(&file);
    let (_server, session) = camera_playing(on_disk.path()).await;
    let address = stream_address(&session, "Profile_1").await;

    // Cut short: the camera can open the file, and the picture is not there.
    let cut = &file.bytes()[..100];
    std::fs::write(on_disk.path(), cut).expect("cut the file short");
    let mut player = Player::connect(&address).await;
    player.play(&address).await;
    player.ends().await;

    // Removed: there is nothing to play, and the camera says the fault is
    // its own.
    let path = on_disk.path().to_owned();
    drop(on_disk);
    assert!(!path.exists());
    let mut player = Player::connect(&address).await;
    let described = player.request("DESCRIBE", &address, &[]).await;
    assert_eq!(described.status, 200, "the camera knows what the file held");
    let transport = ("Transport", "RTP/AVP/TCP;unicast;interleaved=0-1");
    let track = format!("{address}/track1");
    let set_up = player.request("SETUP", &track, &[transport]).await;
    let session = ("Session", session_id(&set_up));
    let playing = player
        .request("PLAY", &address, &[(session.0, &session.1)])
        .await;
    assert_eq!(playing.status, 500);
}

#[tokio::test]
async fn shutdown_ends_the_streams_and_frees_the_port() {
    let (server, session) = camera(small_streams()).await;
    let address = stream_address(&session, "Profile_1").await;
    let port = server.rtsp_port();
    let mut player = Player::connect(&address).await;
    player.play(&address).await;
    player.picture(0).await;

    server.shutdown().await.expect("shutdown");
    tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .expect("the port is free again");
    player.ends().await;
}

#[tokio::test]
async fn the_rtsp_port_can_be_chosen() {
    // Find a free port, then ask for exactly that one.
    let free = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
    let port = free.local_addr().expect("its address").port();
    drop(free);
    let server = MockServer::builder()
        .rtsp_port(port)
        .start()
        .await
        .expect("start mock server");
    assert_eq!(server.rtsp_port(), port);
    assert_ne!(server.port(), port, "HTTP has a port of its own");
    let mut player = Player::connect(&format!("rtsp://127.0.0.1:{port}/")).await;
    let address = format!("rtsp://127.0.0.1:{port}/mock/stream/Profile_1");
    assert_eq!(player.request("OPTIONS", &address, &[]).await.status, 200);
}

/// The stream probe of this crate, which health checks run, plays the stream.
#[cfg(feature = "stream-probe")]
#[tokio::test]
async fn the_stream_probe_of_this_crate_sees_a_packet() {
    use oxvif::stream_probe::{StreamOutcome, StreamProbeOptions, VideoCodec, probe};

    let (server, session) = camera(small_streams()).await;
    let address = stream_address(&session, "Profile_1").await;
    let options = StreamProbeOptions {
        observe_packet: true,
        ..StreamProbeOptions::default()
    };
    let report = probe(&address, server.device_url(), None, &options).await;
    assert_eq!(report.codec, Some(VideoCodec::H264));
    for (stage, outcome) in [
        ("connection", report.connection),
        ("options", report.options),
        ("describe", report.describe),
        ("setup", report.setup),
        ("play", report.play),
        ("packet", report.packet),
        ("teardown", report.teardown),
    ] {
        assert_eq!(outcome, StreamOutcome::Passed, "{stage}");
    }
}
