//! Writes the MP4 files the video of the mock is tested with.
//!
//! The boxes are written by `mp4-atom`, which shares no code with the reader
//! in `src/mock/video/mp4.rs`. That reader's own tests and
//! `tests/mock_video.rs` both include this file.
// Each of the two uses a part of it.
#![allow(dead_code)]

use mp4_atom::{
    Avc1, Avcc, Co64, Codec, Ctts, CttsEntry, Dinf, Dref, DrefEntry, Encode, Ftyp, Hdlr, Hev1,
    Hvc1, HvcCArray, Hvcc, Mdat, Mdhd, Mdia, Minf, Moov, Mvhd, Smhd, Stbl, Stco, Stsc, StscEntry,
    Stsd, Stss, Stsz, StszSamples, Stts, SttsEntry, Tkhd, Trak, Url, Visual, Vmhd, Vp09,
};

/// One picture of a test file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Its NAL units.
    pub units: Vec<Vec<u8>>,
    pub duration: u32,
    /// How long after its decoding time it is shown.
    pub shown_after: i32,
    pub key: bool,
}

/// How the video track of a test file is coded, with its parameter sets.
#[derive(Clone, Debug)]
pub enum Coding {
    /// `avc1`: a sequence and a picture parameter set.
    H264([Vec<u8>; 2]),
    /// `hvc1`: a video, a sequence and a picture parameter set.
    H265([Vec<u8>; 3]),
    /// `hev1`, which may leave the parameter sets to the pictures.
    H265InBand,
    /// A track no test of the mock can play.
    Vp9,
}

/// A file with one video track, and the choices a writer of such a file has.
#[derive(Clone, Debug)]
pub struct Movie {
    pub coding: Coding,
    /// Width and height, as the index states them.
    pub size: (u16, u16),
    pub timescale: u32,
    /// The bytes of the length before each NAL unit: 1, 2 or 4.
    pub length_size: usize,
    pub pictures: Vec<Picture>,
    /// How many pictures each chunk holds, in turn. The last number is also
    /// that of every chunk after it.
    pub chunks: Vec<u32>,
    /// Bytes of something else between two chunks, as where sound is stored
    /// between the pictures.
    pub between_chunks: usize,
    /// The index before the pictures, as in a file made for streaming. A
    /// recorder writes it last.
    pub index_first: bool,
    /// Chunk offsets of eight bytes, as in a file of more than 4 GiB.
    pub wide_offsets: bool,
    /// A sound track before the video track.
    pub sound_first: bool,
}

impl Movie {
    /// These pictures as H.264 in the plainest layout: a millisecond the unit
    /// of time, lengths of four bytes, one chunk, the index last.
    pub fn plain(pictures: Vec<Picture>) -> Self {
        Self {
            coding: Coding::H264([vec![0x67, 66, 0xC0, 30, 0xAA], vec![0x68, 0xCE, 0x38]]),
            size: (320, 180),
            timescale: 1000,
            length_size: 4,
            pictures,
            chunks: vec![u32::MAX],
            between_chunks: 0,
            index_first: false,
            wide_offsets: false,
            sound_first: false,
        }
    }

    /// The bytes of one picture as the file stores it: each NAL unit after
    /// its length.
    fn stored(&self, picture: &Picture) -> Vec<u8> {
        let mut stored = Vec::new();
        for unit in &picture.units {
            let length = (unit.len() as u32).to_be_bytes();
            stored.extend_from_slice(&length[4 - self.length_size..]);
            stored.extend_from_slice(unit);
        }
        stored
    }

    /// The file.
    pub fn bytes(&self) -> Vec<u8> {
        let stored: Vec<Vec<u8>> = self.pictures.iter().map(|p| self.stored(p)).collect();

        // The pictures in their chunks, and where in `data` each chunk starts.
        let mut data = Vec::new();
        let mut starts = Vec::new();
        let mut runs: Vec<StscEntry> = Vec::new();
        let mut placed = 0;
        while placed < stored.len() {
            let chunk = starts.len();
            let holds = self.chunks[chunk.min(self.chunks.len() - 1)];
            let holds = (holds as usize).min(stored.len() - placed);
            if chunk > 0 {
                data.extend(std::iter::repeat_n(0xEE, self.between_chunks));
            }
            starts.push(data.len() as u64);
            for picture in &stored[placed..placed + holds] {
                data.extend_from_slice(picture);
            }
            placed += holds;
            if runs
                .last()
                .is_none_or(|run| run.samples_per_chunk != holds as u32)
            {
                runs.push(StscEntry {
                    first_chunk: chunk as u32 + 1,
                    samples_per_chunk: holds as u32,
                    sample_description_index: 1,
                });
            }
        }

        let ftyp = encoded(&Ftyp {
            major_brand: b"isom".into(),
            minor_version: 0,
            compatible_brands: vec![b"isom".into()],
        });
        // The index is as long whatever the offsets in it are, so write it
        // once to learn where the pictures come to lie.
        let index = encoded(&self.index(&stored, &runs, &starts, 0));
        const BOX_HEADER: u64 = 8;
        let before_data = if self.index_first {
            (ftyp.len() + index.len()) as u64
        } else {
            ftyp.len() as u64
        };
        let index = encoded(&self.index(&stored, &runs, &starts, before_data + BOX_HEADER));
        let data = encoded(&Mdat { data });

        if self.index_first {
            [ftyp, index, data].concat()
        } else {
            [ftyp, data, index].concat()
        }
    }

    fn index(&self, stored: &[Vec<u8>], runs: &[StscEntry], starts: &[u64], data: u64) -> Moov {
        let (width, height) = self.size;
        let visual = Visual {
            // The first, and only, place the track says its samples are in.
            data_reference_index: 1,
            width,
            height,
            ..Visual::default()
        };
        let codec = match &self.coding {
            Coding::H264([sequence, picture]) => Codec::Avc1(Avc1 {
                visual,
                avcc: Avcc {
                    configuration_version: 1,
                    avc_profile_indication: sequence[1],
                    profile_compatibility: sequence[2],
                    avc_level_indication: sequence[3],
                    length_size: self.length_size as u8,
                    sequence_parameter_sets: vec![sequence.clone()],
                    picture_parameter_sets: vec![picture.clone()],
                    ext: None,
                },
                ..Avc1::default()
            }),
            Coding::H265(sets) => Codec::Hvc1(Hvc1 {
                visual,
                hvcc: Hvcc {
                    configuration_version: 1,
                    length_size_minus_one: self.length_size as u8 - 1,
                    arrays: [32, 33, 34]
                        .into_iter()
                        .zip(sets)
                        .map(|(nal_unit_type, set)| HvcCArray {
                            completeness: true,
                            nal_unit_type,
                            nalus: vec![set.clone()],
                        })
                        .collect(),
                    ..Hvcc::default()
                },
                ..Hvc1::default()
            }),
            Coding::H265InBand => Codec::Hev1(Hev1 {
                visual,
                hvcc: Hvcc {
                    configuration_version: 1,
                    length_size_minus_one: self.length_size as u8 - 1,
                    ..Hvcc::default()
                },
                ..Hev1::default()
            }),
            Coding::Vp9 => Codec::Vp09(Vp09 {
                visual,
                ..Vp09::default()
            }),
        };

        let sizes: Vec<u32> = stored.iter().map(|picture| picture.len() as u32).collect();
        let same_size = sizes.len() > 1 && sizes.iter().all(|&size| size == sizes[0]);
        let offsets: Vec<u64> = starts.iter().map(|start| data + start).collect();
        let pictures = &self.pictures;
        let stbl = Stbl {
            stsd: Stsd {
                codecs: vec![codec],
            },
            stts: Stts {
                entries: runs_of(pictures.iter().map(|picture| picture.duration))
                    .map(|(sample_count, sample_delta)| SttsEntry {
                        sample_count,
                        sample_delta,
                    })
                    .collect(),
            },
            ctts: pictures
                .iter()
                .any(|picture| picture.shown_after != 0)
                .then(|| Ctts {
                    entries: runs_of(pictures.iter().map(|picture| picture.shown_after))
                        .map(|(sample_count, after)| CttsEntry {
                            sample_count,
                            sample_offset: after.into(),
                        })
                        .collect(),
                }),
            stss: (!pictures.iter().all(|picture| picture.key)).then(|| Stss {
                entries: (1..)
                    .zip(pictures)
                    .filter(|(_, picture)| picture.key)
                    .map(|(number, _)| number)
                    .collect(),
            }),
            stsc: Stsc {
                entries: runs.to_vec(),
            },
            stsz: Stsz {
                samples: if same_size {
                    StszSamples::Identical {
                        count: sizes.len() as u32,
                        size: sizes[0],
                    }
                } else {
                    StszSamples::Different { sizes }
                },
            },
            stco: (!self.wide_offsets).then(|| Stco {
                entries: offsets.iter().map(|&offset| offset as u32).collect(),
            }),
            co64: self.wide_offsets.then(|| Co64 {
                entries: offsets.clone(),
            }),
            ..Stbl::default()
        };

        let duration = pictures.iter().map(|picture| u64::from(picture.duration));
        let duration: u64 = duration.sum();
        let track = |handler: &[u8; 4], stbl: Stbl| Trak {
            tkhd: Tkhd {
                track_id: if handler == b"vide" { 1 } else { 2 },
                duration: Some(duration),
                enabled: true,
                in_movie: true,
                width: width.into(),
                height: height.into(),
                ..Tkhd::default()
            },
            mdia: Mdia {
                mdhd: Mdhd {
                    timescale: self.timescale,
                    duration: Some(duration),
                    ..Mdhd::default()
                },
                hdlr: Hdlr {
                    handler: handler.into(),
                    name: String::new(),
                },
                minf: Minf {
                    vmhd: (handler == b"vide").then(Vmhd::default),
                    smhd: (handler == b"soun").then(Smhd::default),
                    dinf: Dinf {
                        dref: Dref {
                            // No location: the samples are in this file.
                            entries: vec![DrefEntry::Url(Url::default())],
                        },
                    },
                    stbl,
                    ..Minf::default()
                },
                ..Mdia::default()
            },
            ..Trak::default()
        };
        let mut tracks = vec![track(b"vide", stbl)];
        if self.sound_first {
            tracks.insert(0, track(b"soun", Stbl::default()));
        }
        Moov {
            mvhd: Mvhd {
                timescale: self.timescale,
                duration: Some(duration),
                next_track_id: 3,
                ..Mvhd::default()
            },
            trak: tracks,
            ..Moov::default()
        }
    }
}

fn encoded(atom: &impl Encode) -> Vec<u8> {
    let mut bytes = Vec::new();
    atom.encode(&mut bytes).expect("a box that can be written");
    bytes
}

/// Equal neighbours as a count and the value.
fn runs_of<T: PartialEq + Copy>(values: impl Iterator<Item = T>) -> impl Iterator<Item = (u32, T)> {
    let mut runs: Vec<(u32, T)> = Vec::new();
    for value in values {
        match runs.last_mut() {
            Some((count, last)) if *last == value => *count += 1,
            _ => runs.push((1, value)),
        }
    }
    runs.into_iter()
}
