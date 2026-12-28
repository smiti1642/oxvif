//! The reader against files written by another library
//! (`tests/support/movie.rs`), in the layouts recorders and converters use.
//!
//! No file here holds pictures a decoder could show. For a check with a
//! player, [`dump_a_file_for_an_external_player`] writes one from the test
//! picture, with the samples a decoder must give back:
//!
//! ```sh
//! OXVIF_MP4_DUMP=<directory> cargo test --all-features --lib \
//!     mock::video::mp4::tests::dump -- --ignored
//! ```
//!
//! `movie.mp4` is 640x360 at 25 pictures a second, four seconds long, and
//! `expected.yuv` holds its 100 pictures as planar 4:2:0. The stream is
//! lossless, so a decoder gives back exactly those bytes, from the file and
//! from a mock camera that plays it.

use std::io::Write as _;

use super::written::{Coding, Movie as Written, Picture};
use super::*;

/// A picture whose NAL units have these sizes. `seed` makes its bytes its own.
fn picture(seed: u8, sizes: &[usize], key: bool) -> Picture {
    let units = sizes.iter().enumerate().map(|(unit, &size)| {
        (0..size)
            .map(|byte| seed.wrapping_mul(31).wrapping_add((unit * 7 + byte) as u8))
            .collect()
    });
    Picture {
        units: units.collect(),
        duration: 40,
        shown_after: 0,
        key,
    }
}

fn file(bytes: &[u8]) -> tempfile::NamedTempFile {
    let mut file = tempfile::NamedTempFile::new().expect("a temporary file");
    file.write_all(bytes).expect("write it");
    file
}

fn refusal(bytes: &[u8]) -> String {
    let error = Movie::open(file(bytes).path()).expect_err("a file that cannot be played");
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    error.to_string()
}

/// What the reader finds: the fields of every picture, and its NAL units
/// read from the file.
fn read_back(written: &Written) -> (Movie, Vec<Picture>) {
    let stored = file(&written.bytes());
    let movie = Movie::open(stored.path()).expect("a file that can be played");
    let mut reader = movie.reader().expect("open it again");
    let pictures = movie.samples.iter().map(|sample| Picture {
        units: movie.units(&mut reader, sample).expect("its NAL units"),
        duration: sample.duration,
        shown_after: sample.shown_after,
        key: sample.key,
    });
    let pictures = pictures.collect();
    (movie, pictures)
}

/// Eight pictures as a camera with B pictures stores them: two key pictures,
/// durations that are not all the same, and pictures shown later than stored.
fn eight_pictures() -> Vec<Picture> {
    let mut pictures: Vec<Picture> = (0..8)
        .map(|index| picture(index, &[3 + index as usize, 900, 1], index % 4 == 0))
        .collect();
    for (index, picture) in pictures.iter_mut().enumerate() {
        picture.duration = [3000, 3000, 3003][index % 3];
        picture.shown_after = [6000, 0, -3000, 9000][index % 4];
    }
    pictures
}

#[test]
fn a_track_reads_back_as_it_was_written() {
    let plain = Written::plain(eight_pictures());
    let layouts = [
        plain.clone(),
        // Made for streaming: the index first. Sound between the chunks, and
        // chunks that do not all hold the same number of pictures.
        Written {
            timescale: 90_000,
            length_size: 2,
            chunks: vec![2, 2, 1, 3],
            between_chunks: 5,
            index_first: true,
            sound_first: true,
            ..plain.clone()
        },
        Written {
            chunks: vec![3],
            between_chunks: 1,
            wide_offsets: true,
            ..plain.clone()
        },
        // One chunk a picture, which is what many recorders write.
        Written {
            chunks: vec![1],
            between_chunks: 2,
            index_first: true,
            ..plain.clone()
        },
        // Pictures of one size are stored as one size and a count.
        Written {
            length_size: 1,
            pictures: (0..5)
                .map(|index| picture(index, &[200, 9], true))
                .collect(),
            chunks: vec![2],
            ..plain.clone()
        },
    ];
    for written in layouts {
        let (movie, pictures) = read_back(&written);
        assert_eq!(pictures, written.pictures, "{written:?}");
        assert_eq!(movie.codec, Codec::H264);
        assert_eq!(movie.timescale, written.timescale);
        let Coding::H264(sets) = &written.coding else {
            unreachable!()
        };
        assert_eq!(movie.parameter_sets, sets);
    }
}

#[test]
fn an_h265_track_gives_its_three_kinds_of_parameter_set() {
    let sets = [
        vec![0x40, 0x01, 0x0c, 0x11],
        vec![0x42, 0x01, 0x01, 0x22, 0x33],
        vec![0x44, 0x01, 0xc0],
    ];
    let written = Written {
        coding: Coding::H265(sets.clone()),
        ..Written::plain(eight_pictures())
    };
    let (movie, pictures) = read_back(&written);
    assert_eq!(movie.codec, Codec::H265);
    assert_eq!(movie.parameter_sets, sets);
    assert_eq!(pictures, written.pictures);

    // A track that keeps its parameter sets in the pictures names none.
    let in_band = Written {
        coding: Coding::H265InBand,
        ..written
    };
    let (movie, pictures) = read_back(&in_band);
    assert_eq!(movie.codec, Codec::H265);
    assert_eq!(movie.parameter_sets, Vec::<Vec<u8>>::new());
    assert_eq!(pictures, in_band.pictures);
}

#[test]
fn a_track_starts_at_its_first_key_picture() {
    let mut pictures = eight_pictures();
    for (index, picture) in pictures.iter_mut().enumerate() {
        picture.key = index == 2 || index == 6;
    }
    let written = Written::plain(pictures);
    let (_, read) = read_back(&written);
    assert_eq!(read, written.pictures[2..]);
}

#[test]
fn a_file_that_cannot_be_played_says_why() {
    let plain = Written::plain(eight_pictures());

    assert_eq!(
        refusal(b"These are the minutes of a meeting, not a film."),
        "the box at byte 0 does not fit the file: not an MP4 or MOV file, or a damaged one"
    );

    // A recording that was cut off before its index was written.
    let bytes = plain.bytes();
    let index = bytes.windows(4).position(|kind| kind == b"moov").unwrap() - 4;
    assert_eq!(
        refusal(&bytes[..index]),
        "no `moov` box: not an MP4 or MOV file, or one whose recording did not end properly"
    );

    // A download that was cut off: the index is whole, the pictures are not.
    let streaming = Written {
        index_first: true,
        ..plain.clone()
    };
    let bytes = streaming.bytes();
    let data = bytes.windows(4).position(|kind| kind == b"mdat").unwrap() - 4;
    let mut cut = bytes[..bytes.len() - 10].to_vec();
    // The box says how long it is. A file cut by a failed copy does not.
    let length = (cut.len() - data) as u32;
    cut[data..data + 4].copy_from_slice(&length.to_be_bytes());
    assert_eq!(
        refusal(&cut),
        "picture 8 lies beyond the end of the file: the file is incomplete"
    );

    let other = Written {
        coding: Coding::Vp9,
        ..plain.clone()
    };
    assert_eq!(
        refusal(&other.bytes()),
        "the video track is `vp09`; only H.264 and H.265 are sent"
    );

    let mut sound_only = plain.bytes();
    let handler = sound_only.windows(4).position(|kind| kind == b"vide");
    sound_only[handler.unwrap()..][..4].copy_from_slice(b"soun");
    assert_eq!(refusal(&sound_only), "the file has no video track");

    let mut no_key = plain.clone();
    no_key
        .pictures
        .iter_mut()
        .for_each(|picture| picture.key = false);
    assert_eq!(
        refusal(&no_key.bytes()),
        "the video track has no key picture"
    );

    let mut still = plain.clone();
    still
        .pictures
        .iter_mut()
        .for_each(|picture| picture.duration = 0);
    assert_eq!(
        refusal(&still.bytes()),
        "the pictures of the video track have no duration"
    );

    // A fragmented file has an index without pictures.
    let empty = Written {
        pictures: Vec::new(),
        ..plain
    };
    assert_eq!(
        refusal(&empty.bytes()),
        "the video track has no pictures. A fragmented file, which keeps them in `moof` boxes, \
         is not read"
    );
}

#[test]
fn a_picture_that_is_not_nal_units_is_an_error() {
    let written = Written {
        length_size: 2,
        ..Written::plain(vec![picture(1, &[300, 20], true)])
    };
    let stored = file(&written.bytes());
    let movie = Movie::open(stored.path()).unwrap();
    // Read with lengths of four bytes where the file has two: the first
    // length then takes in two bytes of the unit and reaches past the picture.
    let movie = Movie {
        length_size: 4,
        ..movie
    };
    let error = movie
        .units(&mut movie.reader().unwrap(), &movie.samples[0])
        .unwrap_err();
    assert_eq!(error.to_string(), "a sample does not divide into NAL units");
}

fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut bytes = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    bytes.extend_from_slice(kind);
    bytes.extend_from_slice(body);
    bytes
}

/// `mp4-atom` writes none of these three, and files have them.
#[test]
fn the_older_and_the_longer_forms_of_a_box_are_read() {
    // A media header of version 0, with times of four bytes.
    let handler = boxed(b"hdlr", &[&[0; 8][..], b"vide", &[0; 13]].concat());
    let header = [&[0; 4][..], &[0; 8], &48_000_u32.to_be_bytes(), &[0; 8]];
    let media = [handler, boxed(b"mdhd", &header.concat())].concat();
    let track = boxed(b"mdia", &media);
    assert_eq!(video(&track).map(|track| track.timescale), Some(48_000));

    // A box whose size is in eight bytes, before the index.
    let mut long = vec![0, 0, 0, 1];
    long.extend_from_slice(b"free");
    long.extend_from_slice(&21_u64.to_be_bytes());
    long.extend_from_slice(b"12345");
    let mut stored = file(&[long, boxed(b"moov", b"the index")].concat());
    let length = stored.as_file().metadata().unwrap().len();
    assert_eq!(index(stored.as_file_mut(), length).unwrap(), b"the index");

    // A last box that says it goes on to the end of the file.
    let mut to_the_end = boxed(b"ftyp", b"isom");
    to_the_end.extend_from_slice(&[0, 0, 0, 0]);
    to_the_end.extend_from_slice(b"moovall that is left");
    let mut stored = file(&to_the_end);
    let length = stored.as_file().metadata().unwrap().len();
    assert_eq!(
        index(stored.as_file_mut(), length).unwrap(),
        b"all that is left"
    );
}

#[test]
#[ignore = "writes files for an external player: see the top of this file"]
fn dump_a_file_for_an_external_player() {
    use crate::mock::video::{h264, picture};

    let directory = std::env::var_os("OXVIF_MP4_DUMP").expect("OXVIF_MP4_DUMP is a directory");
    let directory = std::path::Path::new(&directory);
    let (width, height, rate) = (640_u16, 360_u16, 25);
    let size = h264::Size::new(width.into(), height.into()).unwrap();
    let drawn = picture::Picture::new(size, &["A video file".into(), "640x360 25 fps".into()]);
    let mut frame = drawn.blank();
    let mut encoder = h264::Encoder::new(size, rate as f32);
    let sets = encoder.parameter_sets().map(<[u8]>::to_vec);

    let (mut pictures, mut expected) = (Vec::new(), Vec::new());
    for count in 0..100 {
        drawn.draw(&mut frame, 1_800_000_000 + count / rate, count);
        let key = count % rate == 0;
        let mut units = encoder.encode(&frame, key);
        if key {
            // The file keeps the parameter sets in its index.
            assert_eq!(units[..2], sets);
            units.drain(..2);
        }
        pictures.push(Picture {
            units,
            duration: 90_000 / rate as u32,
            shown_after: 0,
            key,
        });
        expected.extend(frame.planar(width.into(), height.into()));
    }
    let written = Written {
        coding: Coding::H264(sets),
        size: (width, height),
        timescale: 90_000,
        chunks: vec![rate as u32],
        ..Written::plain(pictures)
    };
    std::fs::write(directory.join("movie.mp4"), written.bytes()).unwrap();
    std::fs::write(directory.join("expected.yuv"), expected).unwrap();
}
