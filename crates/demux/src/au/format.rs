//! The AU header parse (card 5.A2, REALITY-RESCORE row 011
//! `container-au` — FX15-A02): the Sun/NeXT 24-byte big-endian fixed
//! header and the encoding vocabulary it declares.
//!
//! Sun/NeXT layout (`.snd`): magic `u32` (".snd" = 0x2E736E64),
//! `data_offset` `u32` (sound starts there; bytes 24..data_offset are
//! the NUL-terminated ASCII info field — skipped positionally, never
//! read), `data_size` `u32` (0xFFFFFFFF — and NeXT's 0 — mean
//! "unknown", the WAV `SIZE_SENTINEL` twin), `encoding` `u32`,
//! `sample_rate` `u32`, `channels` `u32`. AU PCM payloads are
//! **big-endian** by definition — the AIFF twin's byte order.
//!
//! # The encoding table (the served subset)
//!
//! | code | meaning | this demuxer |
//! |------|---------|---------------|
//! | 1 | 8-bit G.711 mu-law | refused — no decoder arm exists (rg `mulaw|ulaw` over `crates/codecs/src` = zero hits) |
//! | 2 | 8-bit linear PCM (signed) | refused — no `pcm_s8` registry descriptor (classic-AIFF-8-bit parity) |
//! | 3 | 16-bit linear PCM | `pcm_s16be` |
//! | 4 | 24-bit linear PCM | `pcm_s24be` |
//! | 5 | 32-bit linear PCM | `pcm_s32be` |
//! | 6 | 32-bit IEEE float | `pcm_f32be` |
//! | 7 | 64-bit IEEE float | `pcm_f64be` |
//! | 8/10/18/23/27… | fragmented, DVI ADPCM, G.721, G.723, G.726 … | refused — typed [`error::unsupported_encoding`] |
//!
//! The byte-swapped little-endian AU flavor (magic "dns.", the NeXT
//! on-disk artifact) is a recorded known gap: this demuxer serves the
//! big-endian family only, and the probe's signature is
//! window-start-anchored on ".snd" — the little-endian file probes as
//! an honest unknown (the phase5 ID3-prefix precedent).

use media_types::EngineError;

use super::error;

/// The Sun/NeXT magic ".snd" (0x2E736E64).
pub const MAGIC: [u8; 4] = [0x2E, 0x73, 0x6E, 0x64];

/// The fixed header's byte extent: magic + five big-endian `u32`
/// fields.
pub const HEADER_BYTES: usize = 24;

/// The `data_size` sentinel meaning "to the end of the stream" (the
/// WAV `SIZE_SENTINEL` twin; NeXT writers also used 0 for the same
/// meaning — both resolve to the stream length).
pub const SIZE_SENTINEL: u32 = 0xFFFF_FFFF;

/// Sun encoding 1 — 8-bit G.711 mu-law (refused: no decoder arm).
pub const ENC_MULAW: u32 = 1;
/// Sun encoding 2 — 8-bit linear PCM, signed (refused: no registry
/// descriptor).
pub const ENC_LINEAR8: u32 = 2;
/// Sun encoding 3 — 16-bit linear PCM (`pcm_s16be`).
pub const ENC_LINEAR16: u32 = 3;
/// Sun encoding 4 — 24-bit linear PCM (`pcm_s24be`).
pub const ENC_LINEAR24: u32 = 4;
/// Sun encoding 5 — 32-bit linear PCM (`pcm_s32be`).
pub const ENC_LINEAR32: u32 = 5;
/// Sun encoding 6 — 32-bit IEEE float (`pcm_f32be`).
pub const ENC_FLOAT32: u32 = 6;
/// Sun encoding 7 — 64-bit IEEE float (`pcm_f64be`).
pub const ENC_FLOAT64: u32 = 7;

/// The payload codec an AU header declares — the AU twin of the WAV
/// [`WavCodec`](crate::wav::format::WavCodec) / AIFF `AiffCodec`
/// vocabulary. AU PCM is big-endian by definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuCodec {
    /// Signed big-endian integer PCM: 16/24/32-bit samples.
    LinearBe {
        /// Bytes per sample (2/3/4).
        bytes_per_sample: u16,
    },
    /// Big-endian IEEE float: 32/64-bit samples.
    FloatBe {
        /// Bytes per sample (4/8).
        bytes_per_sample: u16,
    },
}

impl AuCodec {
    /// The registry descriptor (doc 04 §3.1 vocabulary).
    #[must_use]
    pub fn descriptor(&self) -> &'static str {
        match self {
            AuCodec::LinearBe { bytes_per_sample } => match bytes_per_sample {
                2 => "pcm_s16be",
                3 => "pcm_s24be",
                _ => "pcm_s32be",
            },
            AuCodec::FloatBe { bytes_per_sample } => match bytes_per_sample {
                4 => "pcm_f32be",
                _ => "pcm_f64be",
            },
        }
    }

    /// Bytes per single sample.
    #[must_use]
    pub fn bytes_per_sample(&self) -> u16 {
        match self {
            AuCodec::LinearBe { bytes_per_sample } | AuCodec::FloatBe { bytes_per_sample } => {
                *bytes_per_sample
            }
        }
    }
}

/// Resolve a Sun encoding code to the codec vocabulary (the table in
/// the module docs). [`None`] = refused typed at the caller: mu-law,
/// 8-bit linear and every other code have no decodable carriage in
/// this engine.
#[must_use]
pub fn resolve(encoding: u32) -> Option<AuCodec> {
    match encoding {
        ENC_LINEAR16 => Some(AuCodec::LinearBe {
            bytes_per_sample: 2,
        }),
        ENC_LINEAR24 => Some(AuCodec::LinearBe {
            bytes_per_sample: 3,
        }),
        ENC_LINEAR32 => Some(AuCodec::LinearBe {
            bytes_per_sample: 4,
        }),
        ENC_FLOAT32 => Some(AuCodec::FloatBe {
            bytes_per_sample: 4,
        }),
        ENC_FLOAT64 => Some(AuCodec::FloatBe {
            bytes_per_sample: 8,
        }),
        _ => None,
    }
}

/// The parsed 24-byte fixed header (the AU twin of AIFF's `CommChunk`
/// facts).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuHeader {
    /// First sound byte (the info field's exclusive end; ≥ 24).
    pub data_offset: u32,
    /// The declared sound extent in bytes (0/0xFFFFFFFF = unknown —
    /// the bytes are authority, a disagreement is damage, never a
    /// guess).
    pub data_size: u32,
    /// The raw Sun encoding code (observability; the resolved codec
    /// is [`Self::codec`]).
    pub encoding: u32,
    /// Sample rate (Hz).
    pub sample_rate: u32,
    /// Channel count (1..=64 accepted, the WAV/AIFF parity ceiling).
    pub channels: u32,
    /// The resolved payload codec.
    pub codec: AuCodec,
}

impl AuHeader {
    /// Bytes per sample frame (channels × sample width).
    #[must_use]
    pub fn frame_size(&self) -> u32 {
        u32::from(self.channels).saturating_mul(u32::from(self.codec.bytes_per_sample()))
    }
}

/// Read a big-endian `u32` at `data[at]` (bounds are the caller's —
/// the parsers only slice complete buffers).
#[must_use]
pub fn u32be(data: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

/// Parse the 24-byte fixed header (the caller has already checked the
/// magic; this validates the structure and resolves the codec).
///
/// # Errors
/// - [`error::bad_structure`] for a payload below the 24-byte floor
///   or a `data_offset` below 24 (the info field invading the fixed
///   header).
/// - [`error::unsupported_encoding`] for encoding codes outside the
///   served PCM vocabulary (the module table).
/// - [`error::bad_header`] for zero channels, a channel count past
///   the ceiling, or a zero sample rate.
pub fn parse_header(bytes: &[u8], offset: u64) -> Result<AuHeader, EngineError> {
    if bytes.len() < HEADER_BYTES {
        return Err(error::bad_structure(offset));
    }
    let data_offset = u32be(bytes, 4);
    let data_size = u32be(bytes, 8);
    let encoding = u32be(bytes, 12);
    let sample_rate = u32be(bytes, 16);
    let channels = u32be(bytes, 20);

    if data_offset < HEADER_BYTES as u32 {
        return Err(error::bad_structure(offset + 4));
    }
    let codec = match resolve(encoding) {
        Some(codec) => codec,
        None => return Err(error::unsupported_encoding(offset + 12)),
    };
    if sample_rate == 0 || channels == 0 || channels > 64 {
        return Err(error::bad_header(offset + 16));
    }

    Ok(AuHeader {
        data_offset,
        data_size,
        encoding,
        sample_rate,
        channels,
        codec,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 24-byte header body (fields big-endian, exactly the
    /// `test_support` layout).
    fn header(encoding: u32, offset: u32, size: u32, rate: u32, channels: u32) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&MAGIC);
        b.extend_from_slice(&offset.to_be_bytes());
        b.extend_from_slice(&size.to_be_bytes());
        b.extend_from_slice(&encoding.to_be_bytes());
        b.extend_from_slice(&rate.to_be_bytes());
        b.extend_from_slice(&channels.to_be_bytes());
        b
    }

    #[test]
    fn the_served_vocabulary_resolves_to_be_descriptors() {
        for (code, descriptor, bytes) in [
            (ENC_LINEAR16, "pcm_s16be", 2u16),
            (ENC_LINEAR24, "pcm_s24be", 3),
            (ENC_LINEAR32, "pcm_s32be", 4),
            (ENC_FLOAT32, "pcm_f32be", 4),
            (ENC_FLOAT64, "pcm_f64be", 8),
        ] {
            let codec = match resolve(code) {
                Some(codec) => codec,
                None => unreachable!("{code} must resolve"),
            };
            assert_eq!(codec.descriptor(), descriptor, "{code}");
            assert_eq!(codec.bytes_per_sample(), bytes, "{code}");
        }
    }

    #[test]
    fn the_refused_vocabulary_is_none() {
        // mu-law (1), 8-bit linear (2), fragmented (8), DVI ADPCM
        // (10), G.721 (18), G.723 (23), G.726 (27), unknowns.
        for code in [
            ENC_MULAW,
            ENC_LINEAR8,
            8,
            10,
            18,
            23,
            27,
            0,
            99,
            0xFFFF_FFFF,
        ] {
            assert!(resolve(code).is_none(), "{code} must refuse");
        }
    }

    #[test]
    fn header_parses_with_the_frame_size() {
        let head = match parse_header(&header(ENC_LINEAR16, 24, 8, 44_100, 2), 0) {
            Ok(head) => head,
            Err(e) => unreachable!("{e}"),
        };
        assert_eq!(head.data_offset, 24);
        assert_eq!(head.data_size, 8);
        assert_eq!(head.encoding, ENC_LINEAR16);
        assert_eq!(head.sample_rate, 44_100);
        assert_eq!(head.channels, 2);
        assert_eq!(head.codec.descriptor(), "pcm_s16be");
        assert_eq!(head.frame_size(), 4);
        // The info-field shape: a data_offset past the fixed header.
        let head = match parse_header(&header(ENC_FLOAT32, 40, 8, 48_000, 1), 0) {
            Ok(head) => head,
            Err(e) => unreachable!("{e}"),
        };
        assert_eq!(head.data_offset, 40);
        assert_eq!(head.frame_size(), 4);
    }

    #[test]
    fn bad_headers_are_typed() {
        // Below the floor.
        let err = match parse_header(&header(ENC_LINEAR16, 24, 8, 44_100, 1)[..23], 0) {
            Ok(_) => unreachable!("must refuse"),
            Err(e) => e,
        };
        assert_eq!(err.context.code, "demux.au.bad-structure");

        // data_offset inside the fixed header (the info field cannot
        // invade it).
        let err = match parse_header(&header(ENC_LINEAR16, 20, 8, 44_100, 1), 0) {
            Ok(_) => unreachable!("must refuse"),
            Err(e) => e,
        };
        assert_eq!(err.context.code, "demux.au.bad-structure");

        // mu-law.
        let err = match parse_header(&header(ENC_MULAW, 24, 8, 8_000, 1), 0) {
            Ok(_) => unreachable!("must refuse"),
            Err(e) => e,
        };
        assert_eq!(err.context.code, "demux.au.unsupported-encoding");

        // 8-bit linear.
        let err = match parse_header(&header(ENC_LINEAR8, 24, 8, 8_000, 1), 0) {
            Ok(_) => unreachable!("must refuse"),
            Err(e) => e,
        };
        assert_eq!(err.context.code, "demux.au.unsupported-encoding");

        // Zero rate.
        let err = match parse_header(&header(ENC_LINEAR16, 24, 8, 0, 1), 0) {
            Ok(_) => unreachable!("must refuse"),
            Err(e) => e,
        };
        assert_eq!(err.context.code, "demux.au.bad-header");

        // Zero channels / past the ceiling.
        let err = match parse_header(&header(ENC_LINEAR16, 24, 8, 44_100, 0), 0) {
            Ok(_) => unreachable!("must refuse"),
            Err(e) => e,
        };
        assert_eq!(err.context.code, "demux.au.bad-header");
        let err = match parse_header(&header(ENC_LINEAR16, 24, 8, 44_100, 65), 0) {
            Ok(_) => unreachable!("must refuse"),
            Err(e) => e,
        };
        assert_eq!(err.context.code, "demux.au.bad-header");
    }
}
