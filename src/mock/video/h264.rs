//! H.264 written without an encoder.
//!
//! Every macroblock of a picture is written in one of three ways, and none of
//! them needs a transform, a quantiser or coefficient coding:
//!
//! | kind | when | cost |
//! | --- | --- | --- |
//! | skip | the same as in the previous picture | a few bits for a whole run |
//! | flat | exactly what a decoder predicts from the macroblocks to the left and above (Intra 16x16, DC, no residual) | a byte or two |
//! | PCM | anything else: the samples as they are | 384 bytes |
//!
//! The writer predicts as a decoder does and uses "flat" only where the
//! prediction is the macroblock, so every picture decodes to exactly the
//! samples it was made from. A picture of plain filled areas is small; noise
//! is not.
//!
//! The stream is Constrained Baseline with one slice a picture, pictures that
//! leave the decoder in the order they arrive, and the deblocking filter off.

#[cfg(test)]
mod tests;

/// Luma samples along one side of a macroblock.
const SIDE: usize = 16;
/// Chroma samples along one side of a macroblock (4:2:0).
const CHROMA_SIDE: usize = SIDE / 2;
/// Chroma samples along one side of the four blocks that are predicted apart.
const QUARTER: usize = CHROMA_SIDE / 2;
/// The prediction where a macroblock has no neighbour to predict from.
const MID_GREY: u8 = 128;

/// Most macroblocks in a picture: the largest frame of level 5.2.
const MAX_MACROBLOCKS: usize = 36_864;
/// Most macroblocks along one side of a picture at level 5.2.
const MAX_MACROBLOCKS_ACROSS: usize = 543;

const PROFILE_BASELINE: u8 = 66;
/// `constraint_set0_flag` and `constraint_set1_flag`: Constrained Baseline.
const CONSTRAINED: u8 = 0b1100_0000;
/// `log2_max_frame_num_minus4`: `frame_num` takes 8 bits.
const FRAME_NUM_BITS_MINUS_4: u32 = 4;
const FRAME_NUM_BITS: u32 = FRAME_NUM_BITS_MINUS_4 + 4;
/// `idr_pic_id` may be at most 65535.
const IDR_IDS: u32 = 1 << 16;

/// NAL unit headers: `nal_ref_idc` in bits 5 and 6, the type in the low five.
const NAL_SPS: u8 = 3 << 5 | 7;
const NAL_PPS: u8 = 3 << 5 | 8;
const NAL_IDR: u8 = 3 << 5 | 5;
const NAL_SLICE: u8 = 2 << 5 | 1;
/// The low five bits of a NAL unit header.
pub(crate) const NAL_TYPE: u8 = 0b1_1111;

/// `slice_type` when every slice of the picture has that type.
const SLICE_ALL_P: u32 = 5;
const SLICE_ALL_I: u32 = 7;

/// `mb_type` in an I slice. In a P slice the intra types follow the five P types.
const MB_INTRA_16X16_DC: u32 = 3;
const MB_PCM: u32 = 25;
const P_TYPES: u32 = 5;

/// `(level_idc, most macroblocks a frame, most macroblocks a second)`.
const LEVELS: [(u8, usize, usize); 10] = [
    (13, 396, 11_880),
    (22, 1_620, 20_250),
    (30, 1_620, 40_500),
    (31, 3_600, 108_000),
    (32, 5_120, 216_000),
    (40, 8_192, 245_760),
    (42, 8_704, 522_240),
    (50, 22_080, 589_824),
    (51, 36_864, 983_040),
    (52, 36_864, 2_073_600),
];

/// The visible size of a picture in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Size {
    width: u32,
    height: u32,
}

impl Size {
    /// `None` for a size this stream cannot carry: zero, odd, or more than
    /// level 5.2 allows.
    pub(crate) fn new(width: u32, height: u32) -> Option<Self> {
        let size = Self { width, height };
        let side = |pixels: u32| pixels > 0 && pixels.is_multiple_of(2);
        (side(width)
            && side(height)
            && size.columns() <= MAX_MACROBLOCKS_ACROSS
            && size.rows() <= MAX_MACROBLOCKS_ACROSS
            && size.columns() * size.rows() <= MAX_MACROBLOCKS)
            .then_some(size)
    }

    pub(crate) fn width(self) -> u32 {
        self.width
    }

    pub(crate) fn height(self) -> u32 {
        self.height
    }

    /// Macroblocks across.
    fn columns(self) -> usize {
        (self.width as usize).div_ceil(SIDE)
    }

    /// Macroblocks down.
    fn rows(self) -> usize {
        (self.height as usize).div_ceil(SIDE)
    }
}

/// One colour, as the stream stores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Colour {
    pub(crate) y: u8,
    pub(crate) cb: u8,
    pub(crate) cr: u8,
}

/// One picture as planar YUV 4:2:0, padded to whole macroblocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    columns: usize,
    rows: usize,
    y: Vec<u8>,
    cb: Vec<u8>,
    cr: Vec<u8>,
}

#[cfg(test)]
impl Frame {
    /// The top left `width` by `height` pixels as planar 4:2:0, the form an
    /// external decoder writes: the picture without what pads it to whole
    /// macroblocks.
    pub(crate) fn planar(&self, width: usize, height: usize) -> Vec<u8> {
        let mut planar = Vec::new();
        for (plane, side, across, down) in [
            (&self.y, SIDE, width, height),
            (&self.cb, SIDE / 2, width / 2, height / 2),
            (&self.cr, SIDE / 2, width / 2, height / 2),
        ] {
            for line in plane.chunks(self.columns * side).take(down) {
                planar.extend_from_slice(&line[..across]);
            }
        }
        planar
    }
}

impl Frame {
    pub(crate) fn new(size: Size, colour: Colour) -> Self {
        let (columns, rows) = (size.columns(), size.rows());
        let luma = columns * rows * SIDE * SIDE;
        Self {
            columns,
            rows,
            y: vec![colour.y; luma],
            cb: vec![colour.cb; luma / 4],
            cr: vec![colour.cr; luma / 4],
        }
    }

    /// Fill a rectangle given in pixels. What falls outside the picture is
    /// left out. The colour covers every chroma sample the rectangle touches.
    pub(crate) fn fill(
        &mut self,
        left: usize,
        top: usize,
        width: usize,
        height: usize,
        colour: Colour,
    ) {
        let stride = self.columns * SIDE;
        let right = (left + width).min(stride);
        let bottom = (top + height).min(self.rows * SIDE);
        if left >= right || top >= bottom {
            return;
        }
        for row in top..bottom {
            self.y[row * stride + left..row * stride + right].fill(colour.y);
        }
        let stride = stride / 2;
        for row in top / 2..bottom.div_ceil(2) {
            let cells = row * stride + left / 2..row * stride + right.div_ceil(2);
            self.cb[cells.clone()].fill(colour.cb);
            self.cr[cells].fill(colour.cr);
        }
    }

    /// Every sample: luma, then the two chroma planes.
    #[cfg(test)]
    pub(crate) fn samples(&self) -> impl Iterator<Item = u8> {
        self.y.iter().chain(&self.cb).chain(&self.cr).copied()
    }

    fn planes(&self) -> [(&[u8], usize); 3] {
        [
            (&self.y, SIDE),
            (&self.cb, CHROMA_SIDE),
            (&self.cr, CHROMA_SIDE),
        ]
    }

    /// Whether a macroblock is the same here and in `other`.
    fn same(&self, other: &Self, column: usize, row: usize) -> bool {
        self.planes()
            .into_iter()
            .zip(other.planes())
            .all(|((here, side), (there, _))| {
                let stride = self.columns * side;
                lines(here, stride, side, column, row).eq(lines(there, stride, side, column, row))
            })
    }

    /// Whether a decoder's DC prediction of a macroblock is the macroblock.
    fn predicted(&self, column: usize, row: usize) -> bool {
        let stride = self.columns * SIDE;
        let (x, y) = (column * SIDE, row * SIDE);
        let above = (row > 0).then(|| across(&self.y, stride, x, y - 1, SIDE));
        let left = (column > 0).then(|| down(&self.y, stride, x - 1, y, SIDE));
        let grey = mean([above, left], SIDE);
        lines(&self.y, stride, SIDE, column, row).all(|line| line.iter().all(|&s| s == grey))
            && [&self.cb, &self.cr]
                .into_iter()
                .all(|plane| self.chroma_predicted(plane, column, row))
    }

    /// Chroma is predicted in four blocks. The two on the diagonal use both
    /// edges of the macroblock. The other two use the edge they touch, and the
    /// other edge only where theirs is missing.
    fn chroma_predicted(&self, plane: &[u8], column: usize, row: usize) -> bool {
        let stride = self.columns * CHROMA_SIDE;
        let (x, y) = (column * CHROMA_SIDE, row * CHROMA_SIDE);
        let above = |offset| (row > 0).then(|| across(plane, stride, x + offset, y - 1, QUARTER));
        let left = |offset| (column > 0).then(|| down(plane, stride, x - 1, y + offset, QUARTER));
        let quarters = [
            mean([above(0), left(0)], QUARTER),
            first([above(QUARTER), left(0)], QUARTER),
            first([left(QUARTER), above(0)], QUARTER),
            mean([above(QUARTER), left(QUARTER)], QUARTER),
        ];
        lines(plane, stride, CHROMA_SIDE, column, row)
            .enumerate()
            .all(|(line, samples)| {
                let half = line / QUARTER * 2;
                samples[..QUARTER].iter().all(|&s| s == quarters[half])
                    && samples[QUARTER..].iter().all(|&s| s == quarters[half + 1])
            })
    }
}

/// The lines of one macroblock of a plane.
fn lines(
    plane: &[u8],
    stride: usize,
    side: usize,
    column: usize,
    row: usize,
) -> impl Iterator<Item = &[u8]> {
    (0..side).map(move |line| {
        let start = (row * side + line) * stride + column * side;
        &plane[start..start + side]
    })
}

/// The sum of `count` samples along a row, from (`x`, `y`).
fn across(plane: &[u8], stride: usize, x: usize, y: usize, count: usize) -> u32 {
    let start = y * stride + x;
    plane[start..start + count]
        .iter()
        .map(|&s| u32::from(s))
        .sum()
}

/// The sum of `count` samples down a column, from (`x`, `y`).
fn down(plane: &[u8], stride: usize, x: usize, y: usize, count: usize) -> u32 {
    (y..y + count)
        .map(|line| u32::from(plane[line * stride + x]))
        .sum()
}

/// The rounded mean of the edges a block has, each the sum of `count`
/// samples. Mid grey where it has none.
fn mean(edges: [Option<u32>; 2], count: usize) -> u8 {
    let count = count as u32;
    let mean = match edges {
        [Some(one), Some(other)] => (one + other + count) / (2 * count),
        [Some(only), None] | [None, Some(only)] => (only + count / 2) / count,
        [None, None] => return MID_GREY,
    };
    mean as u8
}

/// The rounded mean of the first edge a block has.
fn first(edges: [Option<u32>; 2], count: usize) -> u8 {
    match edges {
        [Some(edge), _] | [None, Some(edge)] => mean([Some(edge), None], count),
        [None, None] => MID_GREY,
    }
}

/// A bit writer with the two Exp-Golomb codes of the standard.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    pending: u8,
    filled: u8,
}

impl Bits {
    fn bit(&mut self, bit: bool) {
        self.pending = self.pending << 1 | u8::from(bit);
        self.filled += 1;
        if self.filled == u8::BITS as u8 {
            self.bytes.push(self.pending);
            self.pending = 0;
            self.filled = 0;
        }
    }

    /// The low `count` bits of `value`, highest first.
    fn bits(&mut self, count: u32, value: u32) {
        for shift in (0..count).rev() {
            self.bit(value >> shift & 1 == 1);
        }
    }

    /// `ue(v)`.
    fn unsigned(&mut self, value: u32) {
        let code = value + 1;
        let length = u32::BITS - code.leading_zeros();
        self.bits(length - 1, 0);
        self.bits(length, code);
    }

    /// `se(v)`.
    fn signed(&mut self, value: i32) {
        let magnitude = value.unsigned_abs() * 2;
        self.unsigned(if value > 0 { magnitude - 1 } else { magnitude });
    }

    fn align(&mut self) {
        while self.filled != 0 {
            self.bit(false);
        }
    }

    /// Whole bytes, for a writer that is on a byte boundary.
    fn extend<'a>(&mut self, lines: impl Iterator<Item = &'a [u8]>) {
        debug_assert_eq!(self.filled, 0);
        for line in lines {
            self.bytes.extend_from_slice(line);
        }
    }

    /// The payload, closed with the stop bit.
    fn finish(mut self) -> Vec<u8> {
        self.bit(true);
        self.align();
        self.bytes
    }
}

/// A NAL unit: the header, then the payload with a `0x03` wherever it would
/// otherwise read as a start code.
fn nal(header: u8, payload: &[u8]) -> Vec<u8> {
    let mut unit = Vec::with_capacity(payload.len() + payload.len() / 128 + 1);
    unit.push(header);
    let mut zeros = 0;
    for &byte in payload {
        if zeros >= 2 && byte <= 3 {
            unit.push(3);
            zeros = 0;
        }
        unit.push(byte);
        zeros = if byte == 0 { zeros + 1 } else { 0 };
    }
    unit
}

/// The lowest level whose frame size and macroblock rate hold this stream.
fn level(size: Size, frame_rate: f32) -> u8 {
    let macroblocks = size.columns() * size.rows();
    let rate = (macroblocks as f32 * frame_rate).ceil() as usize;
    LEVELS
        .iter()
        .find(|&&(_, frame, second)| macroblocks <= frame && rate <= second)
        .map_or(LEVELS[LEVELS.len() - 1].0, |&(level, ..)| level)
}

fn sequence_parameters(size: Size, frame_rate: f32) -> Vec<u8> {
    /// Ticks a second per frame a second. A frame is two ticks.
    const TICKS: f32 = 2000.0;
    const UNITS_IN_TICK: u32 = 1000;

    let mut bits = Bits::default();
    bits.bits(8, u32::from(PROFILE_BASELINE));
    bits.bits(8, u32::from(CONSTRAINED));
    bits.bits(8, u32::from(level(size, frame_rate)));
    bits.unsigned(0); // seq_parameter_set_id
    bits.unsigned(FRAME_NUM_BITS_MINUS_4);
    bits.unsigned(2); // pic_order_cnt_type: output order is decoding order
    bits.unsigned(1); // max_num_ref_frames
    bits.bit(false); // gaps_in_frame_num_value_allowed_flag
    bits.unsigned(size.columns() as u32 - 1);
    bits.unsigned(size.rows() as u32 - 1);
    bits.bit(true); // frame_mbs_only_flag
    bits.bit(true); // direct_8x8_inference_flag
    // Cropping is counted in pairs of pixels.
    let right = (size.columns() * SIDE) as u32 - size.width;
    let bottom = (size.rows() * SIDE) as u32 - size.height;
    bits.bit(right + bottom > 0);
    if right + bottom > 0 {
        bits.unsigned(0);
        bits.unsigned(right / 2);
        bits.unsigned(0);
        bits.unsigned(bottom / 2);
    }
    bits.bit(true); // vui_parameters_present_flag
    bits.bits(4, 0); // no aspect ratio, overscan, signal type or chroma location
    bits.bit(true); // timing_info_present_flag
    bits.bits(u32::BITS, UNITS_IN_TICK);
    bits.bits(u32::BITS, (frame_rate * TICKS).round() as u32);
    bits.bit(true); // fixed_frame_rate_flag
    bits.bits(3, 0); // no HRD parameters, no pic_struct
    bits.bit(true); // bitstream_restriction_flag
    bits.bit(true); // motion_vectors_over_pic_boundaries_flag
    bits.unsigned(0); // max_bytes_per_pic_denom: no limit
    bits.unsigned(0); // max_bits_per_mb_denom: no limit
    bits.unsigned(16); // log2_max_mv_length_horizontal
    bits.unsigned(16); // log2_max_mv_length_vertical
    bits.unsigned(0); // max_num_reorder_frames: a decoder need not hold pictures back
    bits.unsigned(1); // max_dec_frame_buffering
    nal(NAL_SPS, &bits.finish())
}

fn picture_parameters() -> Vec<u8> {
    let mut bits = Bits::default();
    bits.unsigned(0); // pic_parameter_set_id
    bits.unsigned(0); // seq_parameter_set_id
    bits.bit(false); // entropy_coding_mode_flag: CAVLC
    bits.bit(false); // bottom_field_pic_order_in_frame_present_flag
    bits.unsigned(0); // num_slice_groups_minus1
    bits.unsigned(0); // num_ref_idx_l0_default_active_minus1
    bits.unsigned(0); // num_ref_idx_l1_default_active_minus1
    bits.bit(false); // weighted_pred_flag
    bits.bits(2, 0); // weighted_bipred_idc
    bits.signed(0); // pic_init_qp_minus26
    bits.signed(0); // pic_init_qs_minus26
    bits.signed(0); // chroma_qp_index_offset
    bits.bit(true); // deblocking_filter_control_present_flag
    bits.bit(false); // constrained_intra_pred_flag
    bits.bit(false); // redundant_pic_cnt_present_flag
    nal(NAL_PPS, &bits.finish())
}

/// Writes pictures of one size as one H.264 stream.
pub(crate) struct Encoder {
    size: Size,
    sequence: Vec<u8>,
    picture: Vec<u8>,
    previous: Option<Frame>,
    frame_num: u32,
    idr_id: u32,
    /// For each macroblock of the picture being written, whether it is PCM.
    pcm: Vec<bool>,
}

impl Encoder {
    pub(crate) fn new(size: Size, frame_rate: f32) -> Self {
        Self {
            size,
            sequence: sequence_parameters(size, frame_rate),
            picture: picture_parameters(),
            previous: None,
            frame_num: 0,
            idr_id: 0,
            pcm: vec![false; size.columns() * size.rows()],
        }
    }

    /// The sequence and picture parameter sets, as NAL units.
    pub(crate) fn parameter_sets(&self) -> [&[u8]; 2] {
        [&self.sequence, &self.picture]
    }

    /// The NAL units of one picture, in order. A key picture stands alone and
    /// starts with the parameter sets; the first picture is always one.
    ///
    /// `frame` must have the size the encoder was made for.
    pub(crate) fn encode(&mut self, frame: &Frame, key: bool) -> Vec<Vec<u8>> {
        debug_assert_eq!(
            (frame.columns, frame.rows),
            (self.size.columns(), self.size.rows())
        );
        let previous = self.previous.take().filter(|_| !key);
        let slice = self.slice(frame, previous.as_ref());
        self.frame_num = (self.frame_num + 1) % (1 << FRAME_NUM_BITS);
        match previous {
            Some(mut kept) => {
                kept.clone_from(frame);
                self.previous = Some(kept);
                vec![slice]
            }
            None => {
                self.previous = Some(frame.clone());
                vec![self.sequence.clone(), self.picture.clone(), slice]
            }
        }
    }

    fn slice(&mut self, frame: &Frame, previous: Option<&Frame>) -> Vec<u8> {
        let key = previous.is_none();
        if key {
            self.frame_num = 0;
        }
        let mut bits = Bits::default();
        bits.unsigned(0); // first_mb_in_slice
        bits.unsigned(if key { SLICE_ALL_I } else { SLICE_ALL_P });
        bits.unsigned(0); // pic_parameter_set_id
        bits.bits(FRAME_NUM_BITS, self.frame_num);
        if key {
            bits.unsigned(self.idr_id);
            self.idr_id = (self.idr_id + 1) % IDR_IDS;
            bits.bit(false); // no_output_of_prior_pics_flag
            bits.bit(false); // long_term_reference_flag
        } else {
            bits.bit(false); // num_ref_idx_active_override_flag
            bits.bit(false); // ref_pic_list_modification_flag_l0
            bits.bit(false); // adaptive_ref_pic_marking_mode_flag
        }
        bits.signed(0); // slice_qp_delta
        bits.unsigned(1); // disable_deblocking_filter_idc: off

        let intra = if key { 0 } else { P_TYPES };
        let columns = frame.columns;
        self.pcm.fill(false);
        let mut skipped = 0;
        for row in 0..frame.rows {
            for column in 0..columns {
                if previous.is_some_and(|previous| frame.same(previous, column, row)) {
                    skipped += 1;
                    continue;
                }
                if !key {
                    bits.unsigned(skipped); // mb_skip_run
                    skipped = 0;
                }
                let index = row * columns + column;
                if frame.predicted(column, row) {
                    bits.unsigned(MB_INTRA_16X16_DC + intra);
                    bits.unsigned(0); // intra_chroma_pred_mode: DC
                    bits.signed(0); // mb_qp_delta
                    // coeff_token for "no coefficients". Its code depends on
                    // how many coefficients the neighbours have: a PCM
                    // neighbour counts as 16, the other two kinds as none.
                    let busy = (column > 0 && self.pcm[index - 1])
                        || (row > 0 && self.pcm[index - columns]);
                    if busy {
                        bits.bits(6, 0b00_0011);
                    } else {
                        bits.bit(true);
                    }
                } else {
                    bits.unsigned(MB_PCM + intra);
                    bits.align(); // pcm_alignment_zero_bit
                    for (plane, side) in frame.planes() {
                        bits.extend(lines(plane, columns * side, side, column, row));
                    }
                    self.pcm[index] = true;
                }
            }
        }
        if skipped > 0 {
            bits.unsigned(skipped);
        }
        nal(if key { NAL_IDR } else { NAL_SLICE }, &bits.finish())
    }
}
