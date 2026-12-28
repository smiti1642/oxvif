//! Video from a mock camera.
//!
//! A profile that has a video encoder has a stream. Its picture is drawn by
//! [`picture`], written as H.264 by [`h264`], packed by [`rtp`] and served by
//! [`rtsp`].

pub(crate) mod h264;
pub(crate) mod picture;
pub(crate) mod rtp;
pub(crate) mod rtsp;

use crate::mock::state::DeviceState;

/// The pictures a second of a stream are kept within these.
const SLOWEST: f32 = 1.0;
const FASTEST: f32 = 60.0;
/// The rate of a stream whose encoder has none that is a number.
const USUAL_RATE: f32 = 25.0;
/// The one encoding the built-in picture is sent in.
const SENT_AS: &str = "H264";

/// What a stream is made from. A playing stream whose setup changes goes on
/// from a key picture with the new one.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Setup {
    pub(crate) size: h264::Size,
    /// Pictures a second.
    pub(crate) rate: f32,
    /// Pictures from one key picture to the next: at least one.
    pub(crate) gop: u32,
    /// What the picture says about its stream.
    pub(crate) lines: Vec<String>,
}

/// What the stream of a profile is made from. `None` for a profile that is not
/// there, that has no video encoder, or whose picture size H.264 cannot carry.
pub(crate) fn setup(state: &DeviceState, token: &str) -> Option<Setup> {
    let profile = state
        .profiles
        .profiles
        .iter()
        .find(|profile| profile.token == token)?;
    let wanted = profile.video_encoder_config_token.as_deref()?;
    let encoder = state
        .video_encoders
        .iter()
        .find(|encoder| encoder.token == wanted)?;
    let size = h264::Size::new(encoder.width, encoder.height)?;
    let rate = if encoder.frame_rate_limit.is_finite() {
        encoder.frame_rate_limit.clamp(SLOWEST, FASTEST)
    } else {
        USUAL_RATE
    };
    let mut lines = vec![
        state.hostname.clone(),
        format!("{} ({})", profile.name, profile.token),
        format!("{}x{} {rate} fps H.264", encoder.width, encoder.height),
    ];
    // The encoder settings stay as they were set. The picture says what is sent.
    if encoder.encoding != SENT_AS {
        lines.push(format!("set to {}, sent as H.264", encoder.encoding));
    }
    Some(Setup {
        size,
        rate,
        gop: encoder.gov_length.max(1),
        lines,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::state::VideoEncoderState;

    fn encoder<'a>(state: &'a mut DeviceState, token: &str) -> &'a mut VideoEncoderState {
        let found = state.video_encoders.iter_mut().find(|e| e.token == token);
        found.unwrap()
    }

    #[test]
    fn a_stream_follows_the_video_encoder_of_its_profile() {
        // In the default state Profile_1 has VEC_1 and Profile_2 has VEC_2.
        let mut state = DeviceState {
            hostname: "lab-cam-7".into(),
            ..DeviceState::default()
        };
        let main = encoder(&mut state, "VEC_1");
        (main.width, main.height) = (1280, 720);
        (main.frame_rate_limit, main.gov_length) = (12.5, 40);
        let sub = encoder(&mut state, "VEC_2");
        (sub.width, sub.height) = (640, 360);
        (sub.frame_rate_limit, sub.gov_length) = (500.0, 0);
        sub.encoding = "H265".into();
        let name = |token: &str| {
            let profile = state.profiles.profiles.iter().find(|p| p.token == token);
            profile.unwrap().name.clone()
        };

        assert_eq!(
            setup(&state, "Profile_1"),
            Some(Setup {
                size: h264::Size::new(1280, 720).unwrap(),
                rate: 12.5,
                gop: 40,
                lines: vec![
                    "lab-cam-7".into(),
                    format!("{} (Profile_1)", name("Profile_1")),
                    "1280x720 12.5 fps H.264".into(),
                ],
            })
        );
        // The rate and the distance between key pictures are kept in range,
        // and the picture says that an H.265 encoder is sent as H.264.
        assert_eq!(
            setup(&state, "Profile_2"),
            Some(Setup {
                size: h264::Size::new(640, 360).unwrap(),
                rate: 60.0,
                gop: 1,
                lines: vec![
                    "lab-cam-7".into(),
                    format!("{} (Profile_2)", name("Profile_2")),
                    "640x360 60 fps H.264".into(),
                    "set to H265, sent as H.264".into(),
                ],
            })
        );

        assert_eq!(setup(&state, "Profile_9"), None, "no such profile");
        encoder(&mut state, "VEC_1").frame_rate_limit = f32::NAN;
        assert_eq!(
            setup(&state, "Profile_1").map(|setup| setup.rate),
            Some(25.0)
        );
        encoder(&mut state, "VEC_1").width = 1281;
        assert_eq!(
            setup(&state, "Profile_1"),
            None,
            "a size H.264 cannot carry"
        );
        state.profiles.profiles[1].video_encoder_config_token = None;
        assert_eq!(setup(&state, "Profile_2"), None, "no video encoder");
    }
}
