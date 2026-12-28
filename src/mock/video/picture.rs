//! The picture a mock camera shows when it has no video file.
//!
//! Plain filled areas and a little text, so that almost every macroblock is
//! flat or unchanged (see [`h264`](super::h264)). Three things change: a clock,
//! a counter of pictures, and a marker that moves one macroblock a picture, so
//! a viewer can tell a live stream from a frozen one and measure its delay.

use super::h264::{Colour, Frame, Size};
use crate::mock::font::{CHAR_H, CHAR_W, glyph};
use crate::mock::snapshot::unix_to_utc;

/// The side of a macroblock. Things that sit on this grid cost least.
const GRID: usize = 16;
const BARS: usize = 8;
/// Text is this many glyph rows apart.
const LINE_PITCH: usize = 2;
/// Below this height the text is drawn at the size of the font.
const SMALL_HEIGHT: usize = 288;
/// The height and the width that one step of text scale stand for.
const HEIGHT_PER_SCALE: f32 = 540.0;
const WIDTH_PER_SCALE: usize = 320;
/// Text is never larger than this. Every macroblock a glyph touches is sent
/// as samples, so larger text costs more than it shows.
const LARGEST_SCALE: usize = 4;

const BACKGROUND: Colour = Colour {
    y: 40,
    cb: 128,
    cr: 128,
};
const TEXT: Colour = Colour {
    y: 235,
    cb: 128,
    cr: 128,
};
const MARKER: Colour = Colour {
    y: 210,
    cb: 16,
    cr: 146,
};
/// Colour bars at 75 %: white, yellow, cyan, green, magenta, red, blue, black.
const BAR_COLOURS: [(u8, u8, u8); BARS] = [
    (180, 128, 128),
    (162, 44, 142),
    (131, 156, 44),
    (112, 72, 58),
    (84, 184, 198),
    (65, 100, 212),
    (35, 212, 114),
    (16, 128, 128),
];

/// The test picture for one stream.
pub(crate) struct Picture {
    background: Frame,
    width: usize,
    scale: usize,
    left: usize,
    clock_top: usize,
    counter_top: usize,
    marker: usize,
    marker_top: usize,
}

impl Picture {
    /// `lines` are drawn once and stay; text that does not fit is cut off.
    pub(crate) fn new(size: Size, lines: &[String]) -> Self {
        let (width, height) = (size.width() as usize, size.height() as usize);
        let by_height = if height < SMALL_HEIGHT {
            1
        } else {
            2 * ((height as f32 / HEIGHT_PER_SCALE).round() as usize).max(1)
        };
        let scale = by_height
            .min((width / WIDTH_PER_SCALE).max(1))
            .min(LARGEST_SCALE);
        let cell = CHAR_H * scale;
        let mut background = Frame::new(size, BACKGROUND);

        let bar_height = (height / BARS / GRID * GRID).max(GRID);
        let bar_width = width / BARS / GRID * GRID;
        for (bar, &(y, cb, cr)) in BAR_COLOURS.iter().enumerate() {
            let left = bar * bar_width;
            // The last bar takes what the others, cut to whole macroblocks, leave.
            let across = if bar + 1 == BARS {
                width - left
            } else {
                bar_width
            };
            background.fill(left, 0, across, bar_height, Colour { y, cb, cr });
        }

        let left = cell.max(GRID);
        let line_top = |line: usize| bar_height + cell.max(GRID) + line * LINE_PITCH * cell;
        for (line, words) in lines.iter().enumerate() {
            text(&mut background, left, line_top(line), scale, words);
        }
        let marker = cell.max(GRID);
        Self {
            background,
            width,
            scale,
            left,
            clock_top: line_top(lines.len()),
            counter_top: line_top(lines.len() + 1),
            marker,
            marker_top: height.saturating_sub(2 * marker) / GRID * GRID,
        }
    }

    /// A frame of the right size to draw into.
    pub(crate) fn blank(&self) -> Frame {
        self.background.clone()
    }

    /// Picture number `count` of a stream, at `seconds` since the Unix epoch.
    pub(crate) fn draw(&self, into: &mut Frame, seconds: u64, count: u64) {
        into.clone_from(&self.background);
        text(into, self.left, self.clock_top, self.scale, &clock(seconds));
        let counter = format!("picture {count:06}");
        text(into, self.left, self.counter_top, self.scale, &counter);
        let marker_left = self.marker_left(count);
        into.fill(
            marker_left,
            self.marker_top,
            self.marker,
            self.marker,
            MARKER,
        );
    }

    /// The marker crosses the picture one macroblock a picture, then starts again.
    fn marker_left(&self, count: u64) -> usize {
        let steps = self.width.saturating_sub(self.marker) / GRID + 1;
        (count % steps as u64) as usize * GRID
    }
}

fn clock(seconds: u64) -> String {
    let (year, month, day, hour, minute, second) = unix_to_utc(seconds as i64);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

/// Draw `words` with the top left of the first glyph at (`left`, `top`).
fn text(frame: &mut Frame, left: usize, top: usize, scale: usize, words: &str) {
    for (place, character) in words.chars().enumerate() {
        for (row, bits) in glyph(character).into_iter().enumerate() {
            for column in (0..CHAR_W).filter(|column| bits >> (CHAR_W - 1 - column) & 1 == 1) {
                frame.fill(
                    left + (place * CHAR_W + column) * scale,
                    top + row * scale,
                    scale,
                    scale,
                    TEXT,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::h264::Encoder;
    use super::*;

    fn size(width: u32, height: u32) -> Size {
        Size::new(width, height).unwrap()
    }

    /// How many samples differ.
    fn difference(one: &Frame, other: &Frame) -> usize {
        one.samples()
            .zip(other.samples())
            .filter(|(a, b)| a != b)
            .count()
    }

    #[test]
    fn fixed_text_is_drawn_in_the_font_at_the_scale_of_the_picture() {
        let lit = |character: char| -> usize {
            glyph(character)
                .iter()
                .map(|row| row.count_ones() as usize)
                .sum()
        };
        // 640x360 draws at twice the size of the font, 1920x1080 at four times.
        for (width, height, scale) in [
            (640, 360, 2),
            (1920, 1080, 4),
            (2592, 1944, 4),
            (160, 90, 1),
        ] {
            let blank = Picture::new(size(width, height), &[" ".into()]).blank();
            for character in ['A', 'g', '#'] {
                let drawn = Picture::new(size(width, height), &[character.to_string()]).blank();
                assert_eq!(
                    difference(&blank, &drawn),
                    lit(character) * scale * scale,
                    "{character} at {width}x{height}"
                );
            }
        }
    }

    #[test]
    fn the_clock_reads_utc() {
        assert_eq!(clock(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(clock(1_700_000_000), "2023-11-14 22:13:20 UTC");
        assert_eq!(clock(951_782_399), "2000-02-28 23:59:59 UTC");
    }

    #[test]
    fn the_marker_moves_one_macroblock_a_picture_and_starts_again() {
        let picture = Picture::new(size(640, 360), &[]);
        // The marker is 16 wide, so it has 40 places across 640 pixels.
        let places: Vec<usize> = (0..42).map(|count| picture.marker_left(count)).collect();
        assert_eq!(places[..3], [0, 16, 32]);
        assert_eq!(places[39..], [624, 0, 16]);
    }

    #[test]
    fn a_picture_differs_from_the_one_before_and_costs_little() {
        for (width, height, key_limit, next_limit) in [
            (640, 360, 70_000, 1_200),
            (1920, 1080, 260_000, 3_000),
            (2592, 1944, 330_000, 3_000),
        ] {
            let lines = [
                "mock-camera".to_string(),
                "mainStream (Profile_1)".to_string(),
                format!("{width}x{height} 25 fps H.264"),
            ];
            let picture = Picture::new(size(width, height), &lines);
            let mut encoder = Encoder::new(size(width, height), 25.0);
            let mut frame = picture.blank();

            picture.draw(&mut frame, 1_700_000_000, 7);
            let key: usize = encoder.encode(&frame, true).iter().map(Vec::len).sum();
            assert!(
                key < key_limit,
                "{width}x{height} key picture is {key} bytes"
            );

            let before = frame.clone();
            picture.draw(&mut frame, 1_700_000_000, 8);
            assert_ne!(frame, before, "the counter and the marker moved");
            let next = encoder.encode(&frame, false)[0].len();
            assert!(
                next < next_limit,
                "{width}x{height} next picture is {next} bytes"
            );
            // Something was written: more than a run of skipped macroblocks.
            assert!(next > 384, "{width}x{height} next picture is {next} bytes");

            let before = frame.clone();
            picture.draw(&mut frame, 1_700_000_001, 8);
            assert_ne!(frame, before, "the clock moved");
        }
    }
}
