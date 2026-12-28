//! RTP packets that carry H.264 (RFC 6184, packetization mode 1) or H.265
//! (RFC 7798).

use std::time::Duration;

use super::{Codec, h264::NAL_TYPE};

/// The dynamic payload type the session description gives to the video.
pub(crate) const PAYLOAD_TYPE: u8 = 96;
/// Video timestamps count at 90 kHz.
pub(crate) const CLOCK_RATE: u32 = 90_000;
/// The largest packet. Sent over UDP it still fits one Ethernet frame.
const MAX_PACKET: usize = 1_400;
const HEADER: usize = 12;
const VERSION: u8 = 2 << 6;
/// Set on the last packet of a picture.
const MARKER: u8 = 1 << 7;
/// The NAL unit type of a fragment of H.264 (FU-A) and of H.265 (FU).
const FRAGMENT: u8 = 28;
const FRAGMENT_H265: u8 = 49;
/// The two flags of the header of a fragment. The type of the unit fills the
/// rest of that byte.
const FRAGMENT_START: u8 = 1 << 7;
const FRAGMENT_END: u8 = 1 << 6;
/// In the two-byte header of an H.265 unit the type is six bits of the first
/// byte, between a bit that is always zero and the first bit of the layer.
const H265_TYPE_SHIFT: u8 = 1;
const H265_TYPE: u8 = 0b11_1111;

/// The packet types of RTCP: a sender report, and a source description.
const SENDER_REPORT: u8 = 200;
const SOURCE_DESCRIPTION: u8 = 202;
/// The item of a source description that names the sender (CNAME).
const CANONICAL_NAME: u8 = 1;
/// From 1900, where the time of a report starts, to 1970, in seconds.
const TO_1970: u64 = 2_208_988_800;

/// Splits NAL units into the RTP packets of one stream.
pub(crate) struct Packetizer {
    codec: Codec,
    source: u32,
    sequence: u16,
    /// Packets made so far, and the bytes they carry after their headers.
    packets: u32,
    octets: u32,
}

impl Packetizer {
    /// `source` is the SSRC; `sequence` numbers the first packet.
    pub(crate) fn new(codec: Codec, source: u32, sequence: u16) -> Self {
        Self {
            codec,
            source,
            sequence,
            packets: 0,
            octets: 0,
        }
    }

    /// The sequence number the next packet gets.
    pub(crate) fn sequence(&self) -> u16 {
        self.sequence
    }

    /// What a receiver needs beside the packets (RTCP, RFC 3550 section 6): a
    /// sender report, and the source description that has to follow it.
    /// `timestamp` is the RTP time of `since_1970`, so a receiver can place
    /// the pictures in time; the report also says how much was sent so far.
    pub(crate) fn report(&self, since_1970: Duration, timestamp: u32, name: &str) -> Vec<u8> {
        let seconds = since_1970.as_secs().wrapping_add(TO_1970) as u32;
        let fraction = (u64::from(since_1970.subsec_nanos()) << 32) / 1_000_000_000;
        let mut report = vec![VERSION, SENDER_REPORT, 0, 6];
        for word in [
            self.source,
            seconds,
            fraction as u32,
            timestamp,
            self.packets,
            self.octets,
        ] {
            report.extend_from_slice(&word.to_be_bytes());
        }

        // The name is cut where its length no longer fits one byte.
        let name = &name.as_bytes()[..name.len().min(usize::from(u8::MAX))];
        let mut described = self.source.to_be_bytes().to_vec();
        described.extend_from_slice(&[CANONICAL_NAME, name.len() as u8]);
        described.extend_from_slice(name);
        // The list of items ends with a zero, and fills its last word.
        described.push(0);
        described.resize(described.len().next_multiple_of(4), 0);
        const ONE_SOURCE: u8 = 1;
        report.extend_from_slice(&[VERSION | ONE_SOURCE, SOURCE_DESCRIPTION]);
        report.extend_from_slice(&((described.len() / 4) as u16).to_be_bytes());
        report.extend_from_slice(&described);
        report
    }

    /// The packets of one picture, in order. A NAL unit that does not fit one
    /// packet is sent in fragments.
    pub(crate) fn packets(&mut self, units: &[Vec<u8>], timestamp: u32) -> Vec<Vec<u8>> {
        let mut packets = Vec::new();
        for unit in units {
            if unit.len() <= MAX_PACKET - HEADER {
                packets.push(self.packet(timestamp, &[unit]));
                continue;
            }
            let (indicator, kind, body) = self.taken_apart(unit);
            let room = MAX_PACKET - HEADER - indicator.len() - 1;
            let fragments = body.chunks(room);
            let last = fragments.len() - 1;
            for (index, fragment) in fragments.enumerate() {
                let mut flags = kind;
                if index == 0 {
                    flags |= FRAGMENT_START;
                }
                if index == last {
                    flags |= FRAGMENT_END;
                }
                packets.push(self.packet(timestamp, &[&indicator, &[flags], fragment]));
            }
        }
        if let Some(last) = packets.last_mut() {
            last[1] |= MARKER;
        }
        packets
    }

    /// A unit that is sent in fragments: what each fragment starts with in
    /// place of the header of the unit, the type of the unit, and the bytes
    /// after its header. The fragments keep everything of the header but the
    /// type, which says "fragment" instead.
    fn taken_apart<'a>(&self, unit: &'a [u8]) -> (Vec<u8>, u8, &'a [u8]) {
        match self.codec {
            Codec::H264 => (
                vec![unit[0] & !NAL_TYPE | FRAGMENT],
                unit[0] & NAL_TYPE,
                &unit[1..],
            ),
            Codec::H265 => {
                let kind = H265_TYPE << H265_TYPE_SHIFT;
                (
                    vec![unit[0] & !kind | FRAGMENT_H265 << H265_TYPE_SHIFT, unit[1]],
                    unit[0] >> H265_TYPE_SHIFT & H265_TYPE,
                    &unit[2..],
                )
            }
        }
    }

    fn packet(&mut self, timestamp: u32, payload: &[&[u8]]) -> Vec<u8> {
        let length = payload.iter().map(|part| part.len()).sum::<usize>();
        let mut packet = Vec::with_capacity(HEADER + length);
        packet.extend_from_slice(&[VERSION, PAYLOAD_TYPE]);
        packet.extend_from_slice(&self.sequence.to_be_bytes());
        packet.extend_from_slice(&timestamp.to_be_bytes());
        packet.extend_from_slice(&self.source.to_be_bytes());
        for part in payload {
            packet.extend_from_slice(part);
        }
        self.sequence = self.sequence.wrapping_add(1);
        self.packets = self.packets.wrapping_add(1);
        self.octets = self.octets.wrapping_add(length as u32);
        packet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Put the NAL units of RTP packets back together, as RFC 6184 describes.
    fn units(packets: &[Vec<u8>]) -> Vec<Vec<u8>> {
        let mut units: Vec<Vec<u8>> = Vec::new();
        for packet in packets {
            let payload = &packet[12..];
            if payload[0] & 0x1f != 28 {
                units.push(payload.to_vec());
            } else if payload[1] & 0x80 != 0 {
                let mut unit = vec![payload[0] & 0xe0 | payload[1] & 0x1f];
                unit.extend_from_slice(&payload[2..]);
                units.push(unit);
            } else {
                units.last_mut().unwrap().extend_from_slice(&payload[2..]);
            }
        }
        units
    }

    #[test]
    fn a_report_says_when_it_was_made_and_how_much_was_sent() {
        let mut packetizer = Packetizer::new(Codec::H264, 0x1122_3344, 7);
        // Two packets, of 3 and of 1400 - 12 bytes after their headers.
        packetizer.packets(&[vec![0x67, 1, 2], vec![0x65; 1388]], 0);
        // Half a second into the third second of 1970.
        let report = packetizer.report(Duration::from_millis(2500), 0xa1b2_c3d4, "camera-9");
        let mut expected = vec![0x80, 200, 0, 6, 0x11, 0x22, 0x33, 0x44];
        // Seconds since 1900, then the fraction of a second in 2^-32.
        expected.extend_from_slice(&(2_208_988_800u32 + 2).to_be_bytes());
        expected.extend_from_slice(&[0x80, 0, 0, 0]);
        expected.extend_from_slice(&[0xa1, 0xb2, 0xc3, 0xd4]);
        expected.extend_from_slice(&[0, 0, 0, 2, 0, 0, 0x05, 0x6f]);
        // The description of one source: its name, a zero, and zeros up to
        // the end of the word. Lengths count words after the first.
        expected.extend_from_slice(&[0x81, 202, 0, 4, 0x11, 0x22, 0x33, 0x44, 1, 8]);
        expected.extend_from_slice(b"camera-9");
        expected.extend_from_slice(&[0, 0]);
        assert_eq!(report, expected);

        // The zero that ends the list is there when the name fills a word.
        let report = packetizer.report(Duration::ZERO, 0, "camera");
        assert_eq!(
            report[28..],
            [
                0x81, 202, 0, 4, 0x11, 0x22, 0x33, 0x44, 1, 6, b'c', b'a', b'm', b'e', b'r', b'a',
                0, 0, 0, 0
            ]
        );
        assert_eq!(report[8..16], [0x83, 0xaa, 0x7e, 0x80, 0, 0, 0, 0]);
    }

    #[test]
    fn a_small_unit_is_one_packet_with_the_fields_of_the_stream() {
        let mut packetizer = Packetizer::new(Codec::H264, 0x1122_3344, 0xfffe);
        let packets = packetizer.packets(&[vec![0x67, 1, 2], vec![0x68, 3]], 0xa1b2_c3d4);
        assert_eq!(
            packets,
            [
                vec![
                    0x80, 96, 0xff, 0xfe, 0xa1, 0xb2, 0xc3, 0xd4, 0x11, 0x22, 0x33, 0x44, 0x67, 1,
                    2
                ],
                // The last packet of the picture carries the marker, and the
                // sequence number wraps.
                vec![
                    0x80,
                    0x80 | 96,
                    0xff,
                    0xff,
                    0xa1,
                    0xb2,
                    0xc3,
                    0xd4,
                    0x11,
                    0x22,
                    0x33,
                    0x44,
                    0x68,
                    3
                ],
            ]
        );
        assert_eq!(packetizer.sequence(), 0);
        assert_eq!(packetizer.packets(&[vec![0x41, 9]], 7)[0][2..4], [0, 0]);
    }

    #[test]
    fn a_large_unit_is_sent_in_fragments_that_join_back_to_it() {
        // One byte over a packet, exactly two fragments, and a long one.
        for length in [1389_usize, 1 + 1386 * 2, 250_000] {
            let mut unit = vec![0x65];
            unit.extend((1..length).map(|i| (i * 31 % 251) as u8));
            let small = vec![0x41, 5, 6];
            let mut packetizer = Packetizer::new(Codec::H264, 1, 100);
            let packets = packetizer.packets(&[unit.clone(), small.clone()], 9);

            assert_eq!(units(&packets), [unit.clone(), small]);
            let fragments = &packets[..packets.len() - 1];
            assert_eq!(fragments.len(), (length - 1).div_ceil(1386), "{length}");
            for (index, packet) in fragments.iter().enumerate() {
                assert!(packet.len() <= 1400);
                // The fragment keeps the priority of the unit and says FU-A.
                assert_eq!(packet[12], 0x60 | 28);
                let start = if index == 0 { 0x80 } else { 0 };
                let end = if index == fragments.len() - 1 {
                    0x40
                } else {
                    0
                };
                assert_eq!(packet[13], start | end | 5, "fragment {index}");
                assert_eq!(packet[1], 96, "no marker inside a picture");
                assert_eq!(packet[2..4], (100 + index as u16).to_be_bytes());
            }
            assert_eq!(packets.last().unwrap()[1], 0x80 | 96);
        }
    }

    #[test]
    fn an_h265_unit_is_fragmented_under_its_two_byte_header() {
        // An IDR picture (type 19) in layer 33 with temporal id 0. The layer
        // lies across both bytes of the header.
        let mut unit = vec![0x27, 0x09];
        unit.extend((0..3000).map(|i| (i * 7 % 253) as u8));
        // A video parameter set, small enough to go whole.
        let small = vec![0x40, 0x01, 0x0c];
        let mut packetizer = Packetizer::new(Codec::H265, 1, 0);
        let packets = packetizer.packets(&[small.clone(), unit.clone()], 9);

        assert_eq!(packets[0][12..], small);
        let fragments = &packets[1..];
        assert_eq!(fragments.len(), 3000_usize.div_ceil(1400 - 12 - 3));
        let mut body = Vec::new();
        for (index, packet) in fragments.iter().enumerate() {
            assert!(packet.len() <= 1400);
            // Type 49 in place of the type of the unit; the layer and the
            // temporal id stay.
            assert_eq!(packet[12..14], [49 << 1 | 1, 0x09]);
            let start = if index == 0 { 0x80 } else { 0 };
            let end = if index == fragments.len() - 1 {
                0x40
            } else {
                0
            };
            assert_eq!(packet[14], start | end | 19, "fragment {index}");
            assert_eq!(packet[1] & 0x80 != 0, index == fragments.len() - 1);
            body.extend_from_slice(&packet[15..]);
        }
        assert_eq!(body, unit[2..]);
    }

    #[test]
    fn a_unit_that_just_fits_is_not_fragmented() {
        let unit = vec![0x65; 1388];
        let packets = Packetizer::new(Codec::H264, 1, 0).packets(std::slice::from_ref(&unit), 0);
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0][12..], unit[..]);
    }
}
