//! Reads the video track of an MP4 or MOV file, to send it as a stream.
//!
//! Only what sending needs is read: where each sample lies in the file, how
//! long it lasts, whether a viewer can start at it, and the parameter sets of
//! the decoder. The samples stay in the file until they are sent.
//!
//! Not read: fragmented files, whose samples are described in `moof` boxes;
//! encrypted tracks; edit lists; and a track that is neither H.264 nor H.265.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::Codec;

/// More than a day at 30 pictures a second.
const MOST_SAMPLES: usize = 4 << 20;
/// The largest `moov` box that is read into memory.
const LARGEST_INDEX: u64 = 128 << 20;
/// The largest sample that is sent.
const LARGEST_SAMPLE: u32 = 16 << 20;
/// A sample entry of a video track has this much before the boxes inside it.
const VISUAL_ENTRY: usize = 78;

/// One sample of the track: a coded picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sample {
    offset: u64,
    size: u32,
    /// How long the picture is shown, in units of the timescale.
    pub(crate) duration: u32,
    /// How long after its decoding time the picture is shown. Not zero where
    /// pictures are stored in another order than they are shown in.
    pub(crate) shown_after: i32,
    /// A viewer can start at this picture.
    pub(crate) key: bool,
}

/// The video track of a file.
#[derive(Debug)]
pub(crate) struct Movie {
    path: PathBuf,
    pub(crate) codec: Codec,
    /// Units of time a second.
    pub(crate) timescale: u32,
    /// The parameter sets a decoder needs before the first picture, as NAL
    /// units.
    pub(crate) parameter_sets: Vec<Vec<u8>>,
    /// The pictures in decoding order. The first is a key picture.
    pub(crate) samples: Vec<Sample>,
    /// The bytes of the length that precedes each NAL unit of a sample.
    length_size: usize,
}

impl Movie {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let length = file.metadata()?.len();
        let index = index(&mut file, length)?;
        let track = boxes(&index)
            .filter(|(kind, _)| *kind == b"trak")
            .find_map(|(_, track)| video(track))
            .ok_or_else(|| invalid("the file has no video track"))?;
        let media = track.media;
        let stbl = inside(media, &[b"minf", b"stbl"])?;
        let (codec, length_size, parameter_sets) = decoder(stbl)?;
        let mut samples = samples(stbl, length)?;
        let first_key = samples
            .iter()
            .position(|sample| sample.key)
            .ok_or_else(|| invalid("the video track has no key picture"))?;
        samples.drain(..first_key);
        if samples.iter().all(|sample| sample.duration == 0) {
            return Err(invalid("the pictures of the video track have no duration"));
        }
        Ok(Self {
            path: path.to_owned(),
            codec,
            timescale: track.timescale,
            parameter_sets,
            samples,
            length_size,
        })
    }

    /// The file, opened again. Each viewer reads at its own position.
    pub(crate) fn reader(&self) -> io::Result<File> {
        File::open(&self.path)
    }

    /// The NAL units of a sample, read from `file`.
    pub(crate) fn units(&self, file: &mut File, sample: &Sample) -> io::Result<Vec<Vec<u8>>> {
        let mut data = vec![0; sample.size as usize];
        file.seek(SeekFrom::Start(sample.offset))?;
        file.read_exact(&mut data)?;
        let mut fields = Fields(&data);
        let mut units = Vec::new();
        while !fields.0.is_empty() {
            let unit = fields
                .number(self.length_size)
                .and_then(|length| fields.bytes(usize::try_from(length).ok()?))
                .ok_or_else(|| invalid("a sample does not divide into NAL units"))?;
            if !unit.is_empty() {
                units.push(unit.to_vec());
            }
        }
        Ok(units)
    }
}

fn invalid(what: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.into())
}

fn damaged(kind: &[u8; 4]) -> io::Error {
    invalid(format!(
        "the `{}` box of the video track is cut short",
        String::from_utf8_lossy(kind)
    ))
}

/// The body of the `moov` box, which describes the tracks. It can lie before
/// or after the samples.
fn index(file: &mut File, length: u64) -> io::Result<Vec<u8>> {
    const HEADER: u64 = 8;
    let mut position = 0;
    while length - position >= HEADER {
        file.seek(SeekFrom::Start(position))?;
        let mut header = [0; HEADER as usize];
        file.read_exact(&mut header)?;
        let [s0, s1, s2, s3, kind @ ..] = header;
        let (mut size, mut start) = (u64::from(u32::from_be_bytes([s0, s1, s2, s3])), HEADER);
        match size {
            // The box goes on to the end of the file.
            0 => size = length - position,
            // The size is in the next eight bytes.
            1 if length - position >= 2 * HEADER => {
                file.read_exact(&mut header)?;
                size = u64::from_be_bytes(header);
                start += HEADER;
            }
            _ => {}
        }
        if size < start || size > length - position {
            return Err(invalid(format!(
                "the box at byte {position} does not fit the file: not an MP4 or MOV file, or a \
                 damaged one"
            )));
        }
        if &kind == b"moov" {
            let body = size - start;
            if body > LARGEST_INDEX {
                return Err(invalid(format!(
                    "the index of the file is {body} bytes; at most {LARGEST_INDEX} are read"
                )));
            }
            let mut index = vec![0; body as usize];
            file.read_exact(&mut index)?;
            return Ok(index);
        }
        position += size;
    }
    Err(invalid(
        "no `moov` box: not an MP4 or MOV file, or one whose recording did not end properly",
    ))
}

/// Big-endian fields, read in order.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    /// A number of up to eight bytes.
    fn number(&mut self, width: usize) -> Option<u64> {
        let bytes = self.bytes(width)?;
        Some(
            bytes
                .iter()
                .fold(0, |number, &byte| number << 8 | u64::from(byte)),
        )
    }

    fn u8(&mut self) -> Option<u8> {
        self.number(1).map(|number| number as u8)
    }

    fn u16(&mut self) -> Option<u16> {
        self.number(2).map(|number| number as u16)
    }

    fn u32(&mut self) -> Option<u32> {
        self.number(4).map(|number| number as u32)
    }
}

/// The boxes directly inside `data`: the type and the body of each. Ends at
/// a box that does not fit.
fn boxes(data: &[u8]) -> impl Iterator<Item = (&[u8; 4], &[u8])> {
    let mut fields = Fields(data);
    std::iter::from_fn(move || {
        let size = fields.u32()?;
        let kind = fields.bytes(4)?.try_into().ok()?;
        let body = match size {
            0 => fields.0.len(),
            1 => usize::try_from(fields.number(8)?).ok()?.checked_sub(16)?,
            _ => (size as usize).checked_sub(8)?,
        };
        Some((kind, fields.bytes(body)?))
    })
}

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data)
        .find(|(found, _)| *found == kind)
        .map(|(_, body)| body)
}

/// The box reached from `data` through the boxes named in `path`.
fn inside<'a>(data: &'a [u8], path: &[&[u8; 4]]) -> io::Result<&'a [u8]> {
    path.iter().try_fold(data, |data, kind| {
        child(data, kind).ok_or_else(|| {
            invalid(format!(
                "the video track has no `{}` box",
                String::from_utf8_lossy(*kind)
            ))
        })
    })
}

/// The entries of a table box. After the version and the flags it holds
/// `before` more bytes, then a count, then `width` bytes an entry.
fn entries<'a>(
    stbl: &'a [u8],
    kind: &[u8; 4],
    before: usize,
    width: usize,
) -> io::Result<impl ExactSizeIterator<Item = Fields<'a>>> {
    const VERSION_AND_FLAGS: usize = 4;
    let mut fields = Fields(inside(stbl, &[kind])?);
    fields
        .bytes(VERSION_AND_FLAGS + before)
        .and_then(|_| fields.u32())
        .and_then(|count| fields.bytes((count as usize).checked_mul(width)?))
        .map(|table| table.chunks_exact(width).map(Fields))
        .ok_or_else(|| damaged(kind))
}

struct Track<'a> {
    /// The body of the `mdia` box.
    media: &'a [u8],
    timescale: u32,
}

/// A track, if it holds video.
fn video(track: &[u8]) -> Option<Track<'_>> {
    const VERSION_AND_FLAGS: usize = 4;
    let media = child(track, b"mdia")?;
    let mut handler = Fields(child(media, b"hdlr")?);
    handler.bytes(VERSION_AND_FLAGS + 4)?;
    if handler.bytes(4)? != b"vide" {
        return None;
    }
    let mut header = Fields(child(media, b"mdhd")?);
    // Version 1 has the two times before the timescale in eight bytes each,
    // version 0 in four.
    let times = if header.u8()? == 1 { 16 } else { 8 };
    header.bytes(3 + times)?;
    let timescale = header.u32().filter(|&timescale| timescale > 0)?;
    Some(Track { media, timescale })
}

/// The codec of the track, the bytes of a NAL unit length, and the parameter
/// sets.
fn decoder(stbl: &[u8]) -> io::Result<(Codec, usize, Vec<Vec<u8>>)> {
    const VERSION_FLAGS_AND_COUNT: usize = 8;
    let description = inside(stbl, &[b"stsd"])?;
    let (kind, entry) = description
        .get(VERSION_FLAGS_AND_COUNT..)
        .and_then(|entries| boxes(entries).next())
        .ok_or_else(|| damaged(b"stsd"))?;
    let (codec, configuration): (_, &[u8; 4]) = match kind {
        b"avc1" | b"avc3" => (Codec::H264, b"avcC"),
        b"hvc1" | b"hev1" => (Codec::H265, b"hvcC"),
        other => {
            return Err(invalid(format!(
                "the video track is `{}`; only H.264 and H.265 are sent",
                String::from_utf8_lossy(other)
            )));
        }
    };
    let read = match codec {
        Codec::H264 => avc_configuration,
        Codec::H265 => hevc_configuration,
    };
    let (length_size, parameter_sets) = entry
        .get(VISUAL_ENTRY..)
        .and_then(|boxes| child(boxes, configuration))
        .and_then(read)
        .ok_or_else(|| damaged(configuration))?;
    Ok((codec, length_size, parameter_sets))
}

fn avc_configuration(configuration: &[u8]) -> Option<(usize, Vec<Vec<u8>>)> {
    // Version, profile, compatibility and level come first.
    let mut fields = Fields(configuration.get(4..)?);
    let length_size = usize::from(fields.u8()? & 3) + 1;
    let mut sets = Vec::new();
    // The sequence parameter sets, counted in five bits, then the picture
    // parameter sets.
    for count in [0x1f, 0xff] {
        for _ in 0..fields.u8()? & count {
            let length = fields.u16()?;
            sets.push(fields.bytes(length.into())?.to_vec());
        }
    }
    Some((length_size, sets))
}

fn hevc_configuration(configuration: &[u8]) -> Option<(usize, Vec<Vec<u8>>)> {
    // What the stream is, in 21 bytes that the parameter sets say again.
    let mut fields = Fields(configuration.get(21..)?);
    let length_size = usize::from(fields.u8()? & 3) + 1;
    let mut sets = Vec::new();
    for _ in 0..fields.u8()? {
        // The type of the units of this array. Each unit says it again.
        fields.u8()?;
        for _ in 0..fields.u16()? {
            let length = fields.u16()?;
            sets.push(fields.bytes(length.into())?.to_vec());
        }
    }
    Some((length_size, sets))
}

/// The samples of a track whose file is `length` bytes.
fn samples(stbl: &[u8], length: u64) -> io::Result<Vec<Sample>> {
    let sizes = sizes(stbl)?;
    let offsets = offsets(stbl, &sizes)?;
    let durations = runs(stbl, b"stts", sizes.len())?;
    if durations.len() < sizes.len() {
        return Err(invalid(format!(
            "{} of the {} pictures have a duration",
            durations.len(),
            sizes.len()
        )));
    }
    // Without this table pictures are stored in the order they are shown in.
    let shown_after = match child(stbl, b"ctts") {
        Some(_) => runs(stbl, b"ctts", sizes.len())?,
        None => Vec::new(),
    };
    // Without this table every picture is a key picture.
    let keys = match child(stbl, b"stss") {
        Some(_) => Some(
            entries(stbl, b"stss", 0, 4)?
                .filter_map(|mut entry| entry.u32())
                .collect::<Vec<_>>(),
        ),
        None => None,
    };

    let mut samples = Vec::with_capacity(sizes.len());
    for (index, (&size, &offset)) in sizes.iter().zip(&offsets).enumerate() {
        let number = index + 1;
        if size > LARGEST_SAMPLE {
            return Err(invalid(format!(
                "picture {number} is {size} bytes; at most {LARGEST_SAMPLE} are sent"
            )));
        }
        if offset
            .checked_add(size.into())
            .is_none_or(|end| end > length)
        {
            return Err(invalid(format!(
                "picture {number} lies beyond the end of the file: the file is incomplete"
            )));
        }
        samples.push(Sample {
            offset,
            size,
            duration: durations[index],
            shown_after: shown_after.get(index).map_or(0, |&after| after as i32),
            key: keys
                .as_ref()
                .is_none_or(|keys| keys.binary_search(&(number as u32)).is_ok()),
        });
    }
    Ok(samples)
}

/// The size of each sample.
fn sizes(stbl: &[u8]) -> io::Result<Vec<u32>> {
    let mut header = Fields(inside(stbl, &[b"stsz"])?);
    // A size that is not zero is the size of every sample.
    let same = header
        .bytes(4)
        .and_then(|_| header.u32())
        .ok_or_else(|| damaged(b"stsz"))?;
    let count = header.u32().ok_or_else(|| damaged(b"stsz"))? as usize;
    if count == 0 {
        return Err(invalid(
            "the video track has no pictures. A fragmented file, which keeps them in `moof` \
             boxes, is not read",
        ));
    }
    if count > MOST_SAMPLES {
        return Err(invalid(format!(
            "the video track has {count} pictures; at most {MOST_SAMPLES} are read"
        )));
    }
    if same != 0 {
        return Ok(vec![same; count]);
    }
    Ok(entries(stbl, b"stsz", 4, 4)?
        .filter_map(|mut entry| entry.u32())
        .collect())
}

/// Where each sample starts. The file says where each chunk starts and how
/// many samples it holds; in a chunk one sample follows the other.
fn offsets(stbl: &[u8], sizes: &[u32]) -> io::Result<Vec<u64>> {
    let chunks: Vec<u64> = match child(stbl, b"co64") {
        Some(_) => entries(stbl, b"co64", 0, 8)?
            .filter_map(|mut entry| entry.number(8))
            .collect(),
        None => entries(stbl, b"stco", 0, 4)?
            .filter_map(|mut entry| entry.number(4))
            .collect(),
    };
    // From which chunk on, counted from one, a chunk holds how many samples.
    let runs: Vec<(usize, usize)> = entries(stbl, b"stsc", 0, 12)?
        .filter_map(|mut entry| Some((entry.u32()? as usize, entry.u32()? as usize)))
        .collect();

    let mut offsets = Vec::with_capacity(sizes.len());
    let mut run = 0;
    for (index, &start) in chunks.iter().enumerate() {
        while runs.get(run + 1).is_some_and(|next| next.0 <= index + 1) {
            run += 1;
        }
        let holds = runs.get(run).map_or(0, |run| run.1);
        let mut offset = start;
        for &size in sizes.iter().skip(offsets.len()).take(holds) {
            offsets.push(offset);
            offset = offset.saturating_add(size.into());
        }
    }
    if offsets.len() < sizes.len() {
        return Err(invalid(format!(
            "the chunks of the video track hold {} of its {} pictures",
            offsets.len(),
            sizes.len()
        )));
    }
    Ok(offsets)
}

/// A table of runs, each a count and a value, as one value a sample.
fn runs(stbl: &[u8], kind: &[u8; 4], samples: usize) -> io::Result<Vec<u32>> {
    let mut values = Vec::with_capacity(samples);
    for mut entry in entries(stbl, kind, 0, 8)? {
        let (Some(count), Some(value)) = (entry.u32(), entry.u32()) else {
            continue;
        };
        let count = (count as usize).min(samples - values.len());
        values.extend(std::iter::repeat_n(value, count));
    }
    Ok(values)
}

#[cfg(test)]
#[path = "../../../tests/support/movie.rs"]
mod written;

#[cfg(test)]
mod tests;
