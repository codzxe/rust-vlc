//! Typed error constructors for the AU demuxer (card 5.A2,
//! REALITY-RESCORE row 011 `container-au` — FX15-A02).
//!
//! The error *taxonomy* is media-types' seven kinds (doc 01 §3.4) —
//! never redefined here. `au`-scoped stable codes at stage
//! [`PipelineStage::Demux`], mirroring the crate-root `avi::error`
//! pattern (the constructors live under `au/` for the same scope
//! reason the WAV/AIFF ones live under their modules).
//!
//! # No secrets
//!
//! Constructors take byte counts and offsets only — never paths, URIs
//! or payload content. Sniffed magic bytes are capped by the
//! taxonomy's own `Display`.

use media_types::error::{CorruptDetail, ErrorContext, FormatInfo, LimitKind};
use media_types::{EngineError, ErrorKind, PipelineStage};

/// The stage tag every demux-minted error carries (doc 03 §4.3(d)).
const STAGE: PipelineStage = PipelineStage::Demux;

fn mint(kind: ErrorKind, code: &'static str) -> EngineError {
    EngineError::new(STAGE, kind, ErrorContext::new(code))
}

/// The bytes are not a Sun/NeXT AU container. `sniffed` carries the
/// leading bytes for the known-format hint (capped by the taxonomy's
/// Display, never a secret).
pub fn not_au(sniffed: &[u8]) -> EngineError {
    mint(
        ErrorKind::Unsupported {
            format: Some(FormatInfo {
                name: Some("au".to_string()),
                sniffed: sniffed.to_vec(),
            }),
        },
        "demux.au.not-au",
    )
}

/// The container declares more structure than the stream carries
/// (truncated fixed header, a data extent cut by the end of the
/// file). `expected` is the absolute end the structure needed; `found`
/// is what the stream actually carries.
pub fn truncated(expected: u64, found: u64) -> EngineError {
    mint(
        ErrorKind::Corrupt {
            detail: CorruptDetail::Truncated { expected, found },
        },
        "demux.au.truncated",
    )
}

/// The header is structurally invalid where bytes alone cannot say
/// more (a `data_offset` below 24 — the info field invading the fixed
/// header — or a header payload below the 24-byte floor).
pub fn bad_structure(offset: u64) -> EngineError {
    mint(
        ErrorKind::Corrupt {
            detail: CorruptDetail::InvalidStructure {
                offset: Some(offset),
            },
        },
        "demux.au.bad-structure",
    )
}

/// The header parses but declares parameters no PCM stream can honor
/// (zero channels, a channel count past the 64-channel ceiling, a
/// zero sample rate — the exact consistency the WAV/AIFF parity
/// checks hold).
pub fn bad_header(offset: u64) -> EngineError {
    mint(
        ErrorKind::Corrupt {
            detail: CorruptDetail::InvalidStructure {
                offset: Some(offset),
            },
        },
        "demux.au.bad-header",
    )
}

/// The header names an encoding outside the PCM vocabulary this
/// demuxer exposes — mu-law (Sun encoding 1), 8-bit linear (encoding
/// 2 — signed, no `pcm_s8` registry descriptor, classic-AIFF-8-bit
/// parity), and every known-but-unserved code (8 fragmented, 10 DVI
/// ADPCM, 18 G.721, 23 G.723, 27 G.726 …) plus the unknown rest: the
/// codecs do not exist in this engine, so pretending to demux them
/// helps nobody. The container is an AU; the stream is not one this
/// demuxer can emit.
pub fn unsupported_encoding(_offset: u64) -> EngineError {
    mint(
        ErrorKind::Unsupported {
            format: Some(FormatInfo {
                name: Some("au".to_string()),
                sniffed: Vec::new(),
            }),
        },
        "demux.au.unsupported-encoding",
    )
}

/// Parsed the header but there are no sound bytes to demux (a
/// `data_offset` at/past the end of the stream, or an extent that
/// carries fewer than one whole sample frame).
pub fn no_data() -> EngineError {
    mint(
        ErrorKind::Corrupt {
            detail: CorruptDetail::InvalidStructure { offset: None },
        },
        "demux.au.no-data",
    )
}

/// A trait method was called before `start` opened the container (or
/// after a constructor rejection): operational shape, not container
/// data.
pub fn not_started() -> EngineError {
    mint(
        ErrorKind::Unsupported { format: None },
        "demux.au.not-started",
    )
}

/// A seek target that cannot be mapped: before the stream start,
/// past the declared end, or an absent target stamp.
pub fn seek_out_of_range() -> EngineError {
    mint(
        ErrorKind::Unsupported { format: None },
        "demux.au.seek.out-of-range",
    )
}

/// A payload ask exceeds the demuxer's packet ceiling. Vocabulary
/// without a minting site today: the packetizer never asks above
/// [`crate::au::MAX_PACKET_BYTES`]; the `avi::payload_too_large`
/// precedent.
pub fn payload_too_large(budget: u64, attempted: u64) -> EngineError {
    mint(
        ErrorKind::ResourceLimit {
            limit: LimitKind::Memory,
            budget,
            attempted,
        },
        "demux.au.payload-too-large",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_carry_demux_stage_and_au_codes() {
        let cases: Vec<(EngineError, &str)> = vec![
            (not_au(b".snd\x00\x00\x00\x00"), "demux.au.not-au"),
            (truncated(425_516, 12), "demux.au.truncated"),
            (bad_structure(1_024), "demux.au.bad-structure"),
            (bad_header(200), "demux.au.bad-header"),
            (unsupported_encoding(12), "demux.au.unsupported-encoding"),
            (no_data(), "demux.au.no-data"),
            (not_started(), "demux.au.not-started"),
            (seek_out_of_range(), "demux.au.seek.out-of-range"),
            (payload_too_large(100, 200), "demux.au.payload-too-large"),
        ];
        for (error, code) in cases {
            assert_eq!(error.stage, STAGE, "{code}");
            assert_eq!(error.context.code, code);
            let text = error.to_string();
            assert!(text.starts_with("[demux] "), "{code}: {text}");
            assert!(text.ends_with(&format!(" ({code})")), "{code}: {text}");
        }
    }

    #[test]
    fn not_au_sniff_capped_at_sixteen_bytes_by_display() {
        let error = not_au(&[0xAB; 64]);
        let text = error.to_string();
        assert!(text.matches("ab").count() <= 16, "{text}");
    }
}
