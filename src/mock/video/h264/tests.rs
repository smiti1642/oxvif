//! Tests of the H.264 writer.
//!
//! [`Decoder`] below decodes exactly the three kinds of macroblock the writer
//! uses and shares no code with it. It catches mistakes in the bookkeeping:
//! runs of skipped macroblocks, alignment, which neighbours count. It cannot
//! catch a rule of the standard that writer and decoder both have wrong. The
//! headers are therefore read back with `h264-reader`, and the plan
//! (`docs/active/mock-video-plan_zh.md`, V0) records the same macroblock rules
//! decoded by VLC with every sample equal.
//!
//! To put this writer in front of a real decoder again:
//!
//! ```sh
//! OXVIF_H264_DUMP=<directory> cargo test --all-features --lib \
//!   dump_a_stream_for_an_external_decoder -- --ignored
//! ```
//!
//! It writes `stream.h264` (Annex B) and `expected.yuv` (the visible part of
//! each picture, planar 4:2:0). Decode the first to raw pictures and compare
//! the bytes.

use h264_reader::{
    Context,
    nal::{
        NalHeader,
        pps::PicParameterSet,
        slice::{SliceFamily, SliceHeader},
        sps::{PicOrderCntType, SeqParameterSet},
    },
    rbsp::{BitReader, decode_nal},
};

use super::*;

const GREY: Colour = Colour {
    y: 60,
    cb: 110,
    cr: 150,
};

/// The payload of a NAL unit: no header, no emulation prevention.
fn payload(unit: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(unit.len());
    let mut zeros = 0;
    for &byte in &unit[1..] {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        out.push(byte);
    }
    out
}

struct Reader {
    data: Vec<u8>,
    at: usize,
    /// The position of the stop bit.
    end: usize,
}

impl Reader {
    fn new(unit: &[u8]) -> Self {
        let data = payload(unit);
        let last = *data.last().expect("a payload");
        assert_ne!(last, 0, "a payload ends with the stop bit");
        let end = data.len() * 8 - 1 - last.trailing_zeros() as usize;
        Self { data, at: 0, end }
    }

    fn bit(&mut self) -> u32 {
        assert!(self.at < self.end, "read past the stop bit");
        let bit = self.data[self.at / 8] >> (7 - self.at % 8) & 1;
        self.at += 1;
        u32::from(bit)
    }

    fn bits(&mut self, count: u32) -> u32 {
        (0..count).fold(0, |value, _| value << 1 | self.bit())
    }

    fn unsigned(&mut self) -> u32 {
        let mut zeros = 0;
        while self.bit() == 0 {
            zeros += 1;
        }
        (1 << zeros) - 1 + self.bits(zeros)
    }

    fn signed(&mut self) -> i32 {
        let code = self.unsigned();
        let magnitude = code.div_ceil(2) as i32;
        if code % 2 == 1 { magnitude } else { -magnitude }
    }

    fn more(&self) -> bool {
        self.at < self.end
    }

    fn bytes(&mut self, count: usize) -> Vec<u8> {
        while !self.at.is_multiple_of(8) {
            assert_eq!(self.bit(), 0, "alignment bits are zero");
        }
        let start = self.at / 8;
        self.at += count * 8;
        assert!(self.at <= self.end);
        self.data[start..start + count].to_vec()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Skip,
    Flat,
    Pcm,
}

/// What a decoder predicts for a macroblock, written into `frame`.
fn predict(frame: &mut Frame, column: usize, row: usize) {
    let stride = frame.columns * 16;
    let (x0, y0) = (column * 16, row * 16);
    let mut total = 0;
    let mut edges = 0;
    if row > 0 {
        for i in 0..16 {
            total += u32::from(frame.y[(y0 - 1) * stride + x0 + i]);
        }
        edges += 1;
    }
    if column > 0 {
        for i in 0..16 {
            total += u32::from(frame.y[(y0 + i) * stride + x0 - 1]);
        }
        edges += 1;
    }
    let value = match edges {
        2 => (total + 16) >> 5,
        1 => (total + 8) >> 4,
        _ => 128,
    } as u8;
    for line in 0..16 {
        frame.y[(y0 + line) * stride + x0..][..16].fill(value);
    }

    let stride = frame.columns * 8;
    let (x0, y0) = (column * 8, row * 8);
    for plane in [&mut frame.cb, &mut frame.cr] {
        let mut values = [[0u8; 2]; 2];
        for (by, line) in values.iter_mut().enumerate() {
            for (bx, value) in line.iter_mut().enumerate() {
                let above = (row > 0).then(|| {
                    (0..4)
                        .map(|i| u32::from(plane[(y0 - 1) * stride + x0 + bx * 4 + i]))
                        .sum::<u32>()
                });
                let left = (column > 0).then(|| {
                    (0..4)
                        .map(|i| u32::from(plane[(y0 + by * 4 + i) * stride + x0 - 1]))
                        .sum::<u32>()
                });
                let one = |sum: u32| ((sum + 2) >> 2) as u8;
                *value = match (bx == by, above, left) {
                    (true, Some(a), Some(l)) => ((a + l + 4) >> 3) as u8,
                    (_, Some(a), None) => one(a),
                    (_, None, Some(l)) => one(l),
                    (_, None, None) => 128,
                    // Off the diagonal: the top right block reads above, the
                    // bottom left one reads beside.
                    (false, Some(a), Some(l)) => one(if bx == 1 { a } else { l }),
                };
            }
        }
        for line in 0..8 {
            for sample in 0..8 {
                plane[(y0 + line) * stride + x0 + sample] = values[line / 4][sample / 4];
            }
        }
    }
}

#[derive(Default)]
struct Decoder {
    columns: usize,
    rows: usize,
    size: Option<(u32, u32)>,
    picture: Option<Frame>,
    /// How the macroblocks of the last picture were written.
    kinds: Vec<Kind>,
    frame_num: Option<u32>,
}

impl Decoder {
    /// Feed one NAL unit. A slice gives back its picture.
    fn unit(&mut self, unit: &[u8]) -> Option<Frame> {
        match unit[0] {
            NAL_SPS => {
                self.sequence(unit);
                None
            }
            NAL_PPS => None,
            NAL_IDR | NAL_SLICE => Some(self.slice(unit)),
            other => panic!("unexpected NAL unit {other:#x}"),
        }
    }

    fn sequence(&mut self, unit: &[u8]) {
        let mut bits = Reader::new(unit);
        assert_eq!(bits.bits(8), 66);
        bits.bits(16);
        assert_eq!(bits.unsigned(), 0);
        assert_eq!(bits.unsigned() + 4, FRAME_NUM_BITS);
        assert_eq!(bits.unsigned(), 2);
        assert_eq!(bits.unsigned(), 1);
        assert_eq!(bits.bit(), 0);
        self.columns = bits.unsigned() as usize + 1;
        self.rows = bits.unsigned() as usize + 1;
        assert_eq!(bits.bits(2), 0b11);
        let (mut right, mut bottom) = (0, 0);
        if bits.bit() == 1 {
            assert_eq!(bits.unsigned(), 0);
            right = bits.unsigned();
            assert_eq!(bits.unsigned(), 0);
            bottom = bits.unsigned();
        }
        self.size = Some((
            self.columns as u32 * 16 - right * 2,
            self.rows as u32 * 16 - bottom * 2,
        ));
        self.picture = None;
    }

    fn slice(&mut self, unit: &[u8]) -> Frame {
        let key = unit[0] == NAL_IDR;
        let mut bits = Reader::new(unit);
        assert_eq!(bits.unsigned(), 0);
        assert_eq!(bits.unsigned(), if key { 7 } else { 5 });
        assert_eq!(bits.unsigned(), 0);
        let frame_num = bits.bits(FRAME_NUM_BITS);
        let expected = match (key, self.frame_num) {
            (true, _) => 0,
            (false, Some(last)) => (last + 1) % (1 << FRAME_NUM_BITS),
            (false, None) => panic!("a P picture with nothing before it"),
        };
        assert_eq!(
            frame_num, expected,
            "frame_num counts up from each key picture"
        );
        self.frame_num = Some(frame_num);
        if key {
            bits.unsigned();
            assert_eq!(bits.bits(2), 0);
        } else {
            assert_eq!(bits.bits(3), 0);
        }
        assert_eq!(bits.signed(), 0);
        assert_eq!(bits.unsigned(), 1);

        let total = self.columns * self.rows;
        let blank = Frame {
            columns: self.columns,
            rows: self.rows,
            y: vec![0; total * 256],
            cb: vec![0; total * 64],
            cr: vec![0; total * 64],
        };
        // A skipped macroblock is whatever the previous picture had there.
        let mut frame = if key {
            blank
        } else {
            self.picture.clone().expect("a previous picture")
        };
        self.kinds = vec![Kind::Skip; total];
        let mut address = 0;
        let mut more = true;
        while more {
            if !key {
                let run = bits.unsigned() as usize;
                address += run;
                if run > 0 {
                    more = bits.more();
                }
            }
            if more {
                assert!(address < total, "a macroblock past the end of the picture");
                let (column, row) = (address % self.columns, address / self.columns);
                let kind = bits.unsigned() - if key { 0 } else { 5 };
                match kind {
                    3 => {
                        assert_eq!(bits.unsigned(), 0, "chroma is predicted DC");
                        assert_eq!(bits.signed(), 0, "the quantiser does not change");
                        let pcm = |at: usize| self.kinds[at] == Kind::Pcm;
                        let busy = (column > 0 && pcm(address - 1))
                            || (row > 0 && pcm(address - self.columns));
                        if busy {
                            assert_eq!(bits.bits(6), 0b00_0011);
                        } else {
                            assert_eq!(bits.bit(), 1);
                        }
                        predict(&mut frame, column, row);
                        self.kinds[address] = Kind::Flat;
                    }
                    25 => {
                        let samples = bits.bytes(384);
                        let mut samples = samples.chunks(16);
                        for line in 0..16 {
                            let start = (row * 16 + line) * self.columns * 16 + column * 16;
                            frame.y[start..start + 16].copy_from_slice(samples.next().unwrap());
                        }
                        // Each 16 byte chunk now holds two chroma lines.
                        for plane in [&mut frame.cb, &mut frame.cr] {
                            for pair in 0..4 {
                                let chunk = samples.next().unwrap();
                                for half in 0..2 {
                                    let line = pair * 2 + half;
                                    let start = (row * 8 + line) * self.columns * 8 + column * 8;
                                    plane[start..start + 8]
                                        .copy_from_slice(&chunk[half * 8..half * 8 + 8]);
                                }
                            }
                        }
                        self.kinds[address] = Kind::Pcm;
                    }
                    other => panic!("unexpected macroblock type {other}"),
                }
                more = bits.more();
                address += 1;
            }
        }
        assert_eq!(address, total, "the slice covers the whole picture");
        self.picture = Some(frame.clone());
        frame
    }
}

/// A small generator with a fixed seed, so a failure repeats.
struct Noise(u64);

impl Noise {
    fn byte(&mut self) -> u8 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 24) as u8
    }

    fn below(&mut self, limit: usize) -> usize {
        (usize::from(self.byte()) << 8 | usize::from(self.byte())) % limit.max(1)
    }
}

/// Fill a macroblock with noise.
fn scramble(frame: &mut Frame, noise: &mut Noise, column: usize, row: usize) {
    for line in 0..16 {
        let start = (row * 16 + line) * frame.columns * 16 + column * 16;
        frame.y[start..start + 16].fill_with(|| noise.byte());
    }
    for plane in [&mut frame.cb, &mut frame.cr] {
        for line in 0..8 {
            let start = (row * 8 + line) * frame.columns * 8 + column * 8;
            plane[start..start + 8].fill_with(|| noise.byte());
        }
    }
}

/// A picture with all three kinds in it: plain areas, noise, and macroblocks
/// that are what a decoder predicts from noisy neighbours.
fn mixed(size: Size, noise: &mut Noise, step: usize) -> (Frame, Vec<usize>) {
    let (columns, rows) = (size.columns(), size.rows());
    let mut frame = Frame::new(size, GREY);
    frame.fill(
        step * 7 % (columns * 16),
        20,
        18,
        18,
        Colour {
            y: 200,
            cb: 90,
            cr: 200,
        },
    );
    let mut noisy = vec![false; columns * rows];
    for _ in 0..(columns * rows / 5).max(1) {
        let at = noise.below(columns * rows);
        scramble(&mut frame, noise, at % columns, at / columns);
        noisy[at] = true;
    }
    // In raster order, so each prediction reads finished neighbours.
    let mut predicted = Vec::new();
    for at in 0..columns * rows {
        let beside = at % columns > 0 && noisy[at - 1];
        let over = at >= columns && noisy[at - columns];
        if !noisy[at] && (beside || over) && at % 3 != 0 {
            predict(&mut frame, at % columns, at / columns);
            predicted.push(at);
        }
    }
    (frame, predicted)
}

fn decode_all(decoder: &mut Decoder, units: &[Vec<u8>]) -> Frame {
    let pictures: Vec<Frame> = units.iter().filter_map(|unit| decoder.unit(unit)).collect();
    assert_eq!(pictures.len(), 1, "one picture an access unit");
    pictures.into_iter().next().unwrap()
}

#[test]
fn exp_golomb_codes_are_those_of_the_standard() {
    let written = |write: &dyn Fn(&mut Bits)| {
        let mut bits = Bits::default();
        write(&mut bits);
        let filled = bits.filled;
        (bits.finish(), filled)
    };
    // Code, then the stop bit, then zeros.
    assert_eq!(written(&|b| b.unsigned(0)), (vec![0b1100_0000], 1));
    assert_eq!(written(&|b| b.unsigned(1)), (vec![0b0101_0000], 3));
    assert_eq!(written(&|b| b.unsigned(2)), (vec![0b0111_0000], 3));
    assert_eq!(written(&|b| b.unsigned(3)), (vec![0b0010_0100], 5));
    assert_eq!(
        written(&|b| b.unsigned(25)),
        (vec![0b0000_1101, 0b0100_0000], 1)
    );
    assert_eq!(written(&|b| b.signed(0)), (vec![0b1100_0000], 1));
    assert_eq!(written(&|b| b.signed(1)), (vec![0b0101_0000], 3));
    assert_eq!(written(&|b| b.signed(-1)), (vec![0b0111_0000], 3));
    assert_eq!(written(&|b| b.signed(2)), (vec![0b0010_0100], 5));
    assert_eq!(written(&|b| b.signed(-2)), (vec![0b0010_1100], 5));
}

#[test]
fn a_nal_unit_cannot_be_read_as_a_start_code() {
    assert_eq!(
        nal(0x65, &[0, 0, 0, 0, 0, 1]),
        [0x65, 0, 0, 3, 0, 0, 3, 0, 1]
    );
    assert_eq!(
        nal(0x65, &[0, 0, 2, 0, 0, 3]),
        [0x65, 0, 0, 3, 2, 0, 0, 3, 3]
    );
    assert_eq!(nal(0x65, &[0, 0, 4, 0, 1]), [0x65, 0, 0, 4, 0, 1]);

    let mut noise = Noise(0x9E37_79B9_7F4A_7C15);
    // Mostly small values, so runs of zeros are common.
    let raw: Vec<u8> = (0..4096).map(|_| noise.byte() % 5).collect();
    let unit = nal(0x41, &raw);
    assert!(
        !unit.windows(3).any(|w| w[0] == 0 && w[1] == 0 && w[2] <= 2),
        "no start code inside the unit"
    );
    assert_eq!(payload(&unit), raw);
}

#[test]
fn every_picture_decodes_to_the_samples_it_was_made_from() {
    let mut seen = [0usize; 3];
    for (width, height) in [(160, 90), (176, 144), (34, 18), (16, 16), (1366, 768)] {
        let size = Size::new(width, height).unwrap();
        let mut noise = Noise(0x2545_F491_4F6C_DD1D ^ u64::from(width));
        let mut encoder = Encoder::new(size, 10.0);
        let mut decoder = Decoder::default();
        let mut last = None;
        for step in 0..9 {
            // Picture 4 repeats picture 3; picture 6 is a key picture.
            let (frame, predicted) = match (step, &last) {
                (4, Some(same)) => (Frame::clone(same), Vec::new()),
                _ => mixed(size, &mut noise, step),
            };
            let key = step == 6;
            let units = encoder.encode(&frame, key);
            assert_eq!(units.len(), if step == 0 || key { 3 } else { 1 });
            let decoded = decode_all(&mut decoder, &units);
            assert_eq!(decoder.size, Some((width, height)));
            assert!(decoded == frame, "{width}x{height} picture {step} differs");
            if step == 4 {
                assert!(decoder.kinds.iter().all(|&kind| kind == Kind::Skip));
                assert!(units[0].len() < 16, "a repeated picture is a few bytes");
            }
            if step == 0 || key {
                // Only in a key picture is a macroblock that equals its
                // prediction certain to be written, and written flat.
                for at in predicted {
                    assert_eq!(decoder.kinds[at], Kind::Flat, "macroblock {at}");
                }
            }
            for kind in &decoder.kinds {
                seen[*kind as usize] += 1;
            }
            last = Some(frame);
        }
    }
    assert!(
        seen.iter().all(|&count| count > 100),
        "all three kinds: {seen:?}"
    );
}

#[test]
fn a_plain_picture_costs_about_a_byte_a_macroblock() {
    let size = Size::new(1920, 1080).unwrap();
    let macroblocks = size.columns() * size.rows();
    let mut encoder = Encoder::new(size, 25.0);
    let mut frame = Frame::new(size, GREY);

    let key = encoder.encode(&frame, true);
    // The first macroblock has nothing to be predicted from and is PCM.
    assert!(key[2].len() > macroblocks);
    assert!(key[2].len() < macroblocks + 500, "{} bytes", key[2].len());

    let repeat = encoder.encode(&frame, false);
    assert!(repeat[0].len() < 16, "{} bytes", repeat[0].len());

    // One macroblock changes: it is PCM, and nothing else is written.
    frame.fill(
        320,
        160,
        16,
        16,
        Colour {
            y: 200,
            cb: 90,
            cr: 200,
        },
    );
    let moved = encoder.encode(&frame, false);
    assert!(
        (384..400).contains(&moved[0].len()),
        "{} bytes",
        moved[0].len()
    );

    // It changes back: the macroblock is predicted from its neighbours.
    frame.fill(320, 160, 16, 16, GREY);
    let back = encoder.encode(&frame, false);
    assert!(back[0].len() < 16, "{} bytes", back[0].len());
}

#[test]
fn a_size_the_stream_cannot_carry_is_refused() {
    assert!(Size::new(1920, 1080).is_some());
    assert!(Size::new(2, 2).is_some());
    for (width, height) in [(0, 1080), (1920, 0), (1921, 1080), (1920, 1081)] {
        assert_eq!(Size::new(width, height), None, "{width}x{height}");
    }
    // 543 macroblocks a side is the limit, and 36864 in all.
    assert!(Size::new(543 * 16, 16).is_some());
    assert_eq!(Size::new(544 * 16, 16), None);
    assert!(Size::new(4096, 2304).is_some());
    assert_eq!(Size::new(4096, 2320), None);
}

#[test]
fn the_headers_read_back_with_another_parser() {
    for (width, height, rate, level) in [
        (1920, 1080, 25.0, 40),
        (1366, 768, 29.97, 32),
        (160, 90, 10.0, 13),
        (2592, 1944, 25.0, 50),
        (704, 576, 25.0, 30),
    ] {
        let size = Size::new(width, height).unwrap();
        let mut encoder = Encoder::new(size, rate);
        let frame = Frame::new(size, GREY);
        let first = encoder.encode(&frame, false);
        let second = encoder.encode(&frame, false);
        let third = encoder.encode(&frame, true);
        assert_eq!(encoder.profile_level_id(), [66, 0xC0, level]);
        assert_eq!(encoder.parameter_sets(), [&first[0][..], &first[1][..]]);

        let rbsp = |unit: &[u8]| decode_nal(unit).unwrap().into_owned();
        let sps = SeqParameterSet::from_bits(BitReader::new(&rbsp(&first[0])[..])).unwrap();
        assert_eq!(sps.pixel_dimensions().unwrap(), (width, height));
        assert_eq!(u8::from(sps.profile_idc), 66);
        assert_eq!(sps.level_idc, level);
        assert_eq!(sps.pic_order_cnt, PicOrderCntType::TypeTwo);
        assert_eq!(sps.max_num_ref_frames, 1);
        let vui = sps.vui_parameters.clone().expect("VUI");
        let timing = vui.timing_info.expect("timing");
        let frames_a_second = timing.time_scale as f32 / (2.0 * timing.num_units_in_tick as f32);
        assert!((frames_a_second - rate).abs() < 0.001, "{frames_a_second}");
        let limits = vui.bitstream_restrictions.expect("restrictions");
        assert_eq!(limits.max_num_reorder_frames, 0);
        assert_eq!(limits.max_dec_frame_buffering, 1);

        let mut context = Context::new();
        context.put_seq_param_set(sps);
        let pps =
            PicParameterSet::from_bits(&context, BitReader::new(&rbsp(&first[1])[..])).unwrap();
        assert!(!pps.entropy_coding_mode_flag);
        assert!(pps.deblocking_filter_control_present_flag);
        assert!(!pps.constrained_intra_pred_flag);
        context.put_pic_param_set(pps);

        let header = |unit: &[u8]| {
            let payload = rbsp(unit);
            let (header, ..) = SliceHeader::from_bits(
                &context,
                &mut BitReader::new(&payload[..]),
                NalHeader::new(unit[0]).unwrap(),
                None,
            )
            .unwrap();
            header
        };
        let key = header(&first[2]);
        assert_eq!(key.slice_type.family, SliceFamily::I);
        assert_eq!((key.frame_num, key.idr_pic_id), (0, Some(0)));
        assert_eq!(key.disable_deblocking_filter_idc, 1);
        let next = header(&second[0]);
        assert_eq!(next.slice_type.family, SliceFamily::P);
        assert_eq!((next.frame_num, next.idr_pic_id), (1, None));
        assert_eq!(next.disable_deblocking_filter_idc, 1);
        // Two key pictures in a row may not share an id.
        let again = header(&third[2]);
        assert_eq!((again.frame_num, again.idr_pic_id), (0, Some(1)));
    }
}

#[test]
#[ignore = "writes files for an external decoder: see the top of this file"]
fn dump_a_stream_for_an_external_decoder() {
    let directory = std::env::var_os("OXVIF_H264_DUMP").expect("OXVIF_H264_DUMP is a directory");
    let directory = std::path::Path::new(&directory);
    // Neither side is a whole number of macroblocks, so both edges are cropped.
    let (width, height) = (180, 100);
    let size = Size::new(width, height).unwrap();
    let mut noise = Noise(0x0DDB_1A5E_5BAD_5EED);
    let mut encoder = Encoder::new(size, 10.0);
    let (mut stream, mut expected) = (Vec::new(), Vec::new());
    for step in 0..12 {
        let (frame, _) = mixed(size, &mut noise, step);
        for unit in encoder.encode(&frame, false) {
            stream.extend_from_slice(&[0, 0, 0, 1]);
            stream.extend_from_slice(&unit);
        }
        for (plane, side, across, down) in [
            (&frame.y, 16, width as usize, height as usize),
            (&frame.cb, 8, width as usize / 2, height as usize / 2),
            (&frame.cr, 8, width as usize / 2, height as usize / 2),
        ] {
            for line in plane.chunks(frame.columns * side).take(down) {
                expected.extend_from_slice(&line[..across]);
            }
        }
    }
    std::fs::write(directory.join("stream.h264"), stream).unwrap();
    std::fs::write(directory.join("expected.yuv"), expected).unwrap();
}
