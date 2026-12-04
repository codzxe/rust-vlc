//! The AU signature (FX15-A02, REALITY-RESCORE row 011
//! `container-au`): the anchored Sun/NeXT ".snd" magic plus a bounded
//! fixed-header sniff — the cheap pre-stage to the demux crate's AU
//! walk (doc 03 §4.2(a) "identify the container", not parse it).
//!
//! Byte-level ground truth is the demux crate's own [`demux::au`]
//! grammar (no crate edge — mirror-pinned like every phase5 twin):
//! magic `u32` be (".snd" = 0x2E736E64), then five big-endian `u32`
//! fields — `data_offset` (sound starts there; ≥ 24 or the info
//! field invades the fixed header), `data_size`, `encoding`,
//! `sample_rate`, `channels`. Nothing is trusted into allocations or
//! unbounded walks: the sniff reads only the fixed 24 bytes and
//! clamps every rung to the bytes the window actually carries.
//!
//! Scored ladder (see [`super`] for the rungs), mirroring asf.rs's
//! anchored-sniff pattern: magic 70 (the ".snd" anchor — a container
//! magic deserves the magic-anchor rung), +the full 24-byte fixed
//! header with a sane `data_offset` (≥ 24) 80 (the container's sound
//! location is declared coherently), +sane audio params (channels
//! 1..=64, rate ≥ 1 — the WAV/AIFF parity checks the demuxer holds)
//! 90 (the primary header confirmed), +an encoding in the demuxer's
//! served vocabulary 95 with the audio track hint named exactly as
//! the demuxer names it (`pcm_s16be` … `pcm_f64be` — the big-endian
//! widths the PCM decode arms serve). `prefix_consumed` reports the
//! deepest byte the scan actually inspected.
//!
//! Mu-law (Sun encoding 1), 8-bit linear (2 — signed, no `pcm_s8`
//! registry descriptor), ADPCM/G.72x and unknown encodings stay
//! **unhinted** — the container is still named `au` at 90 (the
//! honest family claim; the demuxer's own
//! `demux.au.unsupported-encoding` refusal is the answer, never a
//! promised decoder that does not exist — the avi.rs rule).
//!
//! The byte-swapped little-endian AU flavor (magic "dns.") does
//! **not** anchor, exactly like `demux::au::probe`'s own gate — the
//! recorded known gap both layers share (the phase5 ID3-prefix
//! precedent).

use media_types::ids::MediaKind;

use super::{
    ProbePlugin, SCORE_CONTAINER_STRUCTURE, SCORE_MAGIC_ANCHOR, SCORE_PRIMARY_HEADER,
    SCORE_TRACK_HINTS,
};
use crate::report::{FormatId, ProbeHit, SourceMeta, TrackHint};

/// The Sun/NeXT magic ".snd" (0x2E736E64) — the anchor, mirroring
/// `demux::au::format::MAGIC`.
const MAGIC: [u8; 4] = [0x2E, 0x73, 0x6E, 0x64];

/// The fixed header's byte extent: magic + five big-endian `u32`
/// fields.
const HEADER_BYTES: usize = 24;

/// The Sun encoding codes the sniff distinguishes (the served subset
/// — the full table, including the refused mu-law/8-bit/ADPCM codes,
/// is `demux::au::format`'s).
const ENC_LINEAR16: u32 = 3;
const ENC_LINEAR24: u32 = 4;
const ENC_LINEAR32: u32 = 5;
const ENC_FLOAT32: u32 = 6;
const ENC_FLOAT64: u32 = 7;

/// The AU (`.au`/`.snd`) signature.
#[derive(Debug, Clone, Copy, Default)]
pub struct AuSignature;

impl ProbePlugin for AuSignature {
    fn extensions(&self) -> &'static [&'static str] {
        // Mirrors `demux::au::EXTENSIONS`.
        &["au", "snd"]
    }

    fn probe(&self, prefix: &[u8], _meta: &SourceMeta) -> Option<ProbeHit> {
        // Anchor: the ".snd" magic at the window start, exactly the
        // demuxer's own probe gate. Short windows that cannot carry
        // the magic do not anchor, and neither does the byte-swapped
        // little-endian flavor ("dns." — the module docs' gap).
        if prefix.len() < 4 || &prefix[0..4] != &MAGIC {
            return None;
        }
        let mut score = SCORE_MAGIC_ANCHOR;
        let mut hints = Vec::new();
        let mut consumed = 4usize;

        if prefix.len() >= HEADER_BYTES {
            consumed = HEADER_BYTES;
            let data_offset = u32be(prefix, 4);
            if data_offset >= HEADER_BYTES as u32 {
                // The container structure rung: the sound location is
                // declared coherently (the info field does not invade
                // the fixed header).
                score = score.max(SCORE_CONTAINER_STRUCTURE);
                let encoding = u32be(prefix, 12);
                let rate = u32be(prefix, 16);
                let channels = u32be(prefix, 20);
                if rate >= 1 && channels >= 1 && channels <= 64 {
                    // The primary header rung: the audio params are
                    // within the parity band the demuxer accepts.
                    score = score.max(SCORE_PRIMARY_HEADER);
                    // Track hints: only the encodings the demuxer
                    // serves (the served subset names the decode arm
                    // — never a promise beyond it).
                    if let Some(name) = served_descriptor(encoding)
                        && let Some(hint) = TrackHint::new(MediaKind::Audio, name).ok()
                    {
                        hints.push(hint);
                        score = score.max(SCORE_TRACK_HINTS);
                    }
                }
            }
        }

        Some(ProbeHit {
            format: FormatId::au(),
            score,
            track_hints: hints,
            prefix_consumed: consumed,
        })
    }
}

/// The Sun encoding → descriptor table — the demuxer's own
/// [`demux::au::format`] naming (`pcm_s16be` … `pcm_f64be`), the
/// big-endian widths the PCM decode arms serve. Mu-law, 8-bit linear
/// and the rest: [`None`] — unhinted, the demuxer's typed refusal
/// owns them.
fn served_descriptor(encoding: u32) -> Option<&'static str> {
    match encoding {
        ENC_LINEAR16 => Some("pcm_s16be"),
        ENC_LINEAR24 => Some("pcm_s24be"),
        ENC_LINEAR32 => Some("pcm_s32be"),
        ENC_FLOAT32 => Some("pcm_f32be"),
        ENC_FLOAT64 => Some("pcm_f64be"),
        _ => None,
    }
}

/// Big-endian `u32` at `at` (caller bounds-checks; the AU header is
/// big-endian throughout).
fn u32be(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProbeConfig;
    use crate::report::Confidence;

    /// Sun encoding 1 — 8-bit G.711 mu-law (refused: the demuxer's
    /// typed vocabulary excludes it).
    const ENC_MULAW: u32 = 1;
    /// Sun encoding 2 — 8-bit linear PCM, signed (refused: no
    /// `pcm_s8` registry descriptor).
    const ENC_LINEAR8: u32 = 2;

    fn ok<T, E: std::fmt::Display>(r: Result<T, E>) -> T {
        match r {
            Ok(v) => v,
            Err(e) => unreachable!("{e}"),
        }
    }

    // A tiny AU builder (the demux crate's `test_support` grammar,
    // local copy — the media-probe crate cannot reach into demux):
    // the 24-byte fixed header + optional info field + sound bytes.
    fn au(
        data_offset: u32,
        data_size: u32,
        encoding: u32,
        rate: u32,
        channels: u32,
        tail: &[u8],
    ) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&MAGIC);
        b.extend_from_slice(&data_offset.to_be_bytes());
        b.extend_from_slice(&data_size.to_be_bytes());
        b.extend_from_slice(&encoding.to_be_bytes());
        b.extend_from_slice(&rate.to_be_bytes());
        b.extend_from_slice(&channels.to_be_bytes());
        b.extend_from_slice(tail);
        b
    }

    /// A full served 8 kHz mono s16be shape (the demuxer's minimal
    /// grammar): data_offset 24, four sound bytes.
    fn served_window() -> Vec<u8> {
        au(24, 4, ENC_LINEAR16, 8_000, 1, &[0x11, 0x22, 0x33, 0x44])
    }

    #[test]
    fn magic_only_anchors_at_seventy() {
        // Every window that carries the magic but not the full fixed
        // header: the anchor rung alone, four bytes consumed.
        for len in 4..24 {
            let window = au(24, 4, ENC_LINEAR16, 8_000, 1, &[0u8; 32]);
            let window = window[..len].to_vec();
            let hit = match AuSignature.probe(&window, &SourceMeta::new(None, None)) {
                Some(hit) => hit,
                None => unreachable!("{len} bytes carry the magic"),
            };
            assert_eq!(hit.score, SCORE_MAGIC_ANCHOR, "{len}");
            assert_eq!(hit.prefix_consumed, 4, "{len}");
        }
    }

    #[test]
    fn short_foreign_and_swapped_windows_do_not_anchor() {
        let meta = SourceMeta::new(None, None);
        for window in [
            &b".sn"[..],
            &b""[..],
            &b"dns.\x00\x00\x00\x00\x00\x00\x00\x00"[..],
            &b"RIFF\x00\x00\x00\x00WAVE"[..],
            &b"LIST\x00\x00\x00\x00AIFF"[..],
            &b"\x00\x00\x00\x18ftyp"[..],
        ] {
            assert!(
                AuSignature.probe(window, &meta).is_none(),
                "{window:?} must not anchor"
            );
        }
    }

    #[test]
    fn full_header_confirms_structure() {
        // Sane data_offset (24) → the structure rung 80, even with
        // unsniffable audio params (zero rate/channels stay 80 — the
        // primary-header rung is not awarded on garbage).
        let window = au(24, 4, ENC_LINEAR16, 0, 0, &[0u8; 4]);
        let hit = match AuSignature.probe(&window, &SourceMeta::new(None, None)) {
            Some(hit) => hit,
            None => unreachable!("the magic anchors"),
        };
        assert_eq!(hit.score, SCORE_CONTAINER_STRUCTURE);
        assert_eq!(hit.prefix_consumed, 24);

        // An info field (data_offset past 24) is equally coherent.
        let window = au(40, 4, ENC_LINEAR16, 8_000, 1, &[0u8; 20]);
        let hit = match AuSignature.probe(&window, &SourceMeta::new(None, None)) {
            Some(hit) => hit,
            None => unreachable!("the magic anchors"),
        };
        assert_eq!(hit.score, SCORE_TRACK_HINTS);

        // A data_offset below 24 (the info field invading the fixed
        // header): the anchor rung only — the demuxer's own typed
        // structural refusal owns the rest.
        let window = au(20, 4, ENC_LINEAR16, 8_000, 1, &[0u8; 4]);
        let hit = match AuSignature.probe(&window, &SourceMeta::new(None, None)) {
            Some(hit) => hit,
            None => unreachable!("the magic anchors"),
        };
        assert_eq!(hit.score, SCORE_MAGIC_ANCHOR);
    }

    #[test]
    fn sane_params_reach_the_primary_header_rung() {
        for (rate, channels) in [(8_000u32, 1u32), (44_100, 2), (48_000, 64)] {
            let window = au(24, 4, ENC_MULAW, rate, channels, &[0u8; 4]);
            let hit = match AuSignature.probe(&window, &SourceMeta::new(None, None)) {
                Some(hit) => hit,
                None => unreachable!("the magic anchors"),
            };
            assert_eq!(
                hit.score, SCORE_PRIMARY_HEADER,
                "rate {rate} channels {channels}: mu-law stays unhinted at 90"
            );
            assert!(hit.track_hints.is_empty(), "mu-law never hints");
        }
        // Out-of-band params: the structure rung only.
        for (rate, channels) in [(0u32, 1u32), (8_000, 0), (8_000, 65), (0, 65)] {
            let window = au(24, 4, ENC_LINEAR16, rate, channels, &[0u8; 4]);
            let hit = match AuSignature.probe(&window, &SourceMeta::new(None, None)) {
                Some(hit) => hit,
                None => unreachable!("the magic anchors"),
            };
            assert_eq!(
                hit.score, SCORE_CONTAINER_STRUCTURE,
                "rate {rate} channels {channels}"
            );
        }
    }

    #[test]
    fn served_encodings_hint_their_descriptors() {
        for (encoding, descriptor) in [
            (ENC_LINEAR16, "pcm_s16be"),
            (ENC_LINEAR24, "pcm_s24be"),
            (ENC_LINEAR32, "pcm_s32be"),
            (ENC_FLOAT32, "pcm_f32be"),
            (ENC_FLOAT64, "pcm_f64be"),
        ] {
            let window = au(24, 4, encoding, 48_000, 1, &[0u8; 4]);
            let hit = match AuSignature.probe(&window, &SourceMeta::new(None, None)) {
                Some(hit) => hit,
                None => unreachable!("the magic anchors"),
            };
            assert_eq!(hit.score, SCORE_TRACK_HINTS, "{descriptor}");
            assert_eq!(hit.track_hints.len(), 1, "{descriptor}");
            assert_eq!(hit.track_hints[0].kind, MediaKind::Audio, "{descriptor}");
            assert_eq!(
                hit.track_hints[0].codec.as_str(),
                descriptor,
                "named exactly as the demuxer names it"
            );
        }
    }

    #[test]
    fn refused_encodings_stay_unhinted() {
        // Mu-law (1), 8-bit linear (2), fragmented (8), DVI ADPCM
        // (10), G.723 (23), G.726 (27), unknown — the container is
        // named, the track is not.
        for encoding in [ENC_MULAW, ENC_LINEAR8, 8, 10, 23, 27, 0, 99] {
            let window = au(24, 4, encoding, 8_000, 1, &[0u8; 4]);
            let hit = match AuSignature.probe(&window, &SourceMeta::new(None, None)) {
                Some(hit) => hit,
                None => unreachable!("the magic anchors"),
            };
            assert_eq!(
                hit.score, SCORE_PRIMARY_HEADER,
                "encoding {encoding}: named, unhinted"
            );
            assert!(hit.track_hints.is_empty(), "encoding {encoding}");
        }
    }

    #[test]
    fn served_windows_probe_au_through_the_real_registry() {
        // The registry path (the same one the open lane rides):
        // the served window names `au` above the threshold with its
        // hint; the mu-law window names `au` at 90 with none.
        let registry = crate::ProbeRegistry::with_builtins();
        let config = ok(ProbeConfig::new(4096, 60));
        let meta = SourceMeta::new(None, Some("au"));

        let report = ok(registry.probe(&served_window(), &meta, &config));
        assert_eq!(report.format.as_str(), "au");
        assert_eq!(report.confidence.as_u8(), SCORE_TRACK_HINTS);
        assert_eq!(report.track_hints.len(), 1);
        assert_eq!(report.track_hints[0].codec.as_str(), "pcm_s16be");

        let mulaw = au(24, 4, ENC_MULAW, 8_000, 1, &[0u8; 4]);
        let report = ok(registry.probe(&mulaw, &meta, &config));
        assert_eq!(report.format.as_str(), "au");
        assert_eq!(report.confidence.as_u8(), SCORE_PRIMARY_HEADER);
        assert!(report.track_hints.is_empty());
    }

    #[test]
    fn confidence_range_holds() {
        // The ladder's scores are Confidence-representable (the
        // registry discards out-of-range hits — never clamped).
        let window = served_window();
        let hit = match AuSignature.probe(&window, &SourceMeta::new(None, None)) {
            Some(hit) => hit,
            None => unreachable!("the magic anchors"),
        };
        assert!(Confidence::from_score(hit.score).is_some());
    }

    #[test]
    fn lying_sizes_and_every_truncation_never_panic() {
        // Deterministic sweep (the registry test's discipline): every
        // single-byte mutation of the served shape, every truncation,
        // and the extreme-field shapes — no panic, no score above 100.
        let template = served_window();
        for pos in 0..template.len() {
            for value in 0..=255u8 {
                let mut window = template.clone();
                window[pos] = value;
                if let Some(hit) = AuSignature.probe(&window, &SourceMeta::new(None, None)) {
                    assert!(hit.score <= 100, "{}", hit.score);
                }
            }
        }
        for cut in 0..=template.len() {
            let _ = AuSignature.probe(&template[..cut], &SourceMeta::new(None, None));
        }
        // Extreme declared fields: the largest offsets/sizes and the
        // sentinels.
        for (offset, size) in [
            (0xFFFF_FFFFu32, 0xFFFF_FFFFu32),
            (24, 0xFFFF_FFFF),
            (0xFFFF_FFF0, 0),
            (0, 0),
        ] {
            let window = au(offset, size, ENC_FLOAT64, 8_000, 64, &[0u8; 4]);
            if let Some(hit) = AuSignature.probe(&window, &SourceMeta::new(None, None)) {
                assert!(hit.score <= 100, "{}", hit.score);
            }
        }
    }
}
