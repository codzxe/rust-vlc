//! The ASF signature (FX14-A01, REALITY-RESCORE row 007
//! `container-asf`): anchored Header-Object GUID plus a bounded
//! child-object sniff — the cheap pre-stage to the demux crate's full
//! ASF walk (doc 03 §4.2(a) "identify the container", not parse it).
//!
//! Byte-level ground truth is the demux crate's own committed
//! ffmpeg-authored fixture family and its `test_support` builders
//! (`crates/demux/src/asf/`): the Header Object is a GUID+size object
//! tree whose head is GUID(16) + size QWORD(8) + child-count DWORD(4)
//! + 2 reserved bytes (30 bytes), then children of GUID(16) + size
//! QWORD(8) + payload — sizes count the whole object including its
//! 24-byte header (the `test_support::child` rule, byte-verified
//! against ffmpeg 7.1.5 output). The Data Object follows the Header
//! Object at top level. Sizes are **never trusted into allocations or
//! unbounded walks** — the child walk clamps every extent to the
//! window and stops on sizes that stall (the class-B `flip4`
//! semantics avi.rs pins for RIFF).
//!
//! Scored ladder (see [`super`] for the rungs), mirroring avi.rs's
//! AVI rung-for-rung: magic 70 (the Header GUID), +the Data Object
//! following the declared header extent 80 (the container's
//! GUID+size object tree confirmed — the `LIST hdrl` analogue),
//! +a File Properties child 90 (the primary header — the `avih`
//! analogue), +Stream Properties track sniff 95. `prefix_consumed`
//! reports the deepest byte the scan actually inspected.
//!
//! Track hints stay stage-agreed with the CLI's decoder dispatch
//! (the avi.rs rule: hint only what a decoder arm exists for, named
//! exactly as the demuxer's own §4.5 map names it): audio
//! WAVEFORMATEX plain-PCM tags (`pcm_s16le` … `pcm_f64le`) and video
//! `MJPG` (`mjpeg`). WMA tags (0x0160…0x0163), ADPCM, unknown tags
//! and every non-MJPG video fourcc (WMV1/2/3, MP43, VC-1 …) stay
//! **unhinted** — the demuxer mints their descriptors and the open
//! path's `cli.codec_unavailable` refusal is the honest answer;
//! hinting a codec here would promise a decoder that does not exist.
//!
//! The broadcast `$H`-prefixed family deliberately does **not**
//! anchor: signatures are window-start-anchored by contract, exactly
//! like the demuxer's own probe gate (`demux::asf::probe`'s doc) —
//! the honest probe-miss both layers share.

use media_types::ids::MediaKind;

use super::{
    MAX_WALK_STEPS, ProbePlugin, SCORE_CONTAINER_STRUCTURE, SCORE_MAGIC_ANCHOR,
    SCORE_PRIMARY_HEADER, SCORE_TRACK_HINTS,
};
use crate::report::{FormatId, ProbeHit, SourceMeta, TrackHint};

/// The ASF Header Object GUID (`75B22630-668E-11CF-A6D9-00AA0062CE6C`
/// on disk as `30 26 b2 75 8e 66 cf 11 a6 d9 00 aa 00 62 ce 6c`) —
/// the anchor, mirroring `demux::asf::guid::HEADER`.
const HEADER_GUID: [u8; 16] = [
    0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C,
];
/// The ASF Data Object GUID — the top-level tree's structural
/// confirmation (mirrors `demux::asf::guid::DATA`).
const DATA_GUID: [u8; 16] = [
    0x36, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C,
];
/// The File Properties Object GUID — the primary-header child
/// (mirrors `demux::asf::guid::FILE_PROPERTIES`).
const FILE_PROPERTIES_GUID: [u8; 16] = [
    0xA1, 0xDC, 0xAB, 0x8C, 0x47, 0xA9, 0xCF, 0x11, 0x8E, 0xE4, 0x00, 0xC0, 0x0C, 0x20, 0x53, 0x65,
];
/// The Stream Properties Object GUID — the track-table child (mirrors
/// `demux::asf::guid::STREAM_PROPERTIES`).
const STREAM_PROPERTIES_GUID: [u8; 16] = [
    0x91, 0x07, 0xDC, 0xB7, 0xB7, 0xA9, 0xCF, 0x11, 0x8E, 0xE6, 0x00, 0xC0, 0x0C, 0x20, 0x53, 0x65,
];
/// The audio stream-type GUID (an SP payload's first 16 bytes; mirrors
/// `demux::asf::guid::STREAM_TYPE_AUDIO`).
const STREAM_TYPE_AUDIO_GUID: [u8; 16] = [
    0x40, 0x9E, 0x69, 0xF8, 0x4D, 0x5B, 0xCF, 0x11, 0xA8, 0xFD, 0x00, 0x80, 0x5F, 0x5C, 0x44, 0x2B,
];
/// The video stream-type GUID (mirrors
/// `demux::asf::guid::STREAM_TYPE_VIDEO`).
const STREAM_TYPE_VIDEO_GUID: [u8; 16] = [
    0xC0, 0xEF, 0x19, 0xBC, 0x4D, 0x5B, 0xCF, 0x11, 0xA8, 0xFD, 0x00, 0x80, 0x5F, 0x5C, 0x44, 0x2B,
];

/// The Header Object head's byte extent past the GUID: size QWORD +
/// child-count DWORD + 2 reserved bytes.
const HEADER_HEAD_BYTES: usize = 30;

/// An ASF child object's GUID+size frame.
const OBJECT_HEAD_BYTES: usize = 24;

/// The Stream Properties payload's fixed prefix ahead of the
/// type-specific data (stream-type GUID 16 + error-correction GUID 16
/// + time-offset QWORD 8 + TSD-length DWORD 4 + EC-length DWORD 4 +
/// stream-number/language/flags WORDs 6).
const SP_FIXED_BYTES: usize = 54;

/// The ASF (`.asf`/`.wmv`/`.wma`) signature.
#[derive(Debug, Clone, Copy, Default)]
pub struct AsfSignature;

impl ProbePlugin for AsfSignature {
    fn extensions(&self) -> &'static [&'static str] {
        // Mirrors `demux::asf::EXTENSIONS` (the muxer's own claim
        // list: asf, wmv, wma).
        &["asf", "wmv", "wma"]
    }

    fn probe(&self, prefix: &[u8], _meta: &SourceMeta) -> Option<ProbeHit> {
        // Anchor: the Header Object GUID at the window start, exactly
        // the demuxer's own probe gate. Short windows that cannot
        // even carry the GUID do not anchor, and neither does the
        // broadcast `$H`-prefixed family (module docs).
        if prefix.len() < 16 || &prefix[0..16] != &HEADER_GUID {
            return None;
        }
        let mut score = SCORE_MAGIC_ANCHOR;
        let mut hints = Vec::new();
        let mut consumed = 16usize;

        if prefix.len() >= HEADER_HEAD_BYTES {
            // The bounded Header child walk: the declared size counts
            // the WHOLE object from the GUID (the `test_support`
            // builder's `30 + children` rule), so the children end at
            // the declared extent itself — extents clamp to the
            // window, sizes below the 24-byte object floor still
            // advance (no stall), and the step guard ends any lying
            // size table (avi.rs's flip4 discipline on GUID+size
            // objects).
            let declared = u64_le(prefix, 16) as usize;
            let end = declared.min(prefix.len());
            let mut saw_fpo = false;
            let mut pos = HEADER_HEAD_BYTES;
            let mut steps = 0usize;
            while pos + OBJECT_HEAD_BYTES <= end && steps < MAX_WALK_STEPS {
                steps += 1;
                let guid = &prefix[pos..pos + 16];
                let size = u64_le(prefix, pos + 16) as usize;
                let payload_start = pos + OBJECT_HEAD_BYTES;
                // The size counts the whole object (GUID + size +
                // payload — the demuxer's own `&bytes[off+24..off+size]`
                // rule), so the payload extent is size − 24.
                let payload_end = payload_start
                    .saturating_add(size.saturating_sub(OBJECT_HEAD_BYTES))
                    .min(end);
                if guid == &FILE_PROPERTIES_GUID {
                    saw_fpo = true;
                }
                if guid == &STREAM_PROPERTIES_GUID
                    && payload_end.saturating_sub(payload_start) >= SP_FIXED_BYTES
                {
                    hints.extend(sniff_stream_properties(prefix, payload_start, payload_end));
                }
                pos = pos.saturating_add(size.max(OBJECT_HEAD_BYTES)).min(end);
            }
            consumed = consumed.max(pos);

            // The top-level tree: the object ends at its declared
            // extent (the size counts from the GUID — the same rule
            // the demuxer's top-object walk rides), so when the window
            // reaches past it the next object's GUID is the Data Object
            // — the structure rung (`LIST hdrl`'s analogue). A cut
            // window simply has not seen it yet.
            let header_end = declared;
            if header_end.saturating_add(16) <= prefix.len()
                && &prefix[header_end..header_end + 16] == &DATA_GUID
            {
                score = score.max(SCORE_CONTAINER_STRUCTURE);
                consumed = consumed.max(header_end + 16);
            }
            if saw_fpo {
                score = score.max(SCORE_PRIMARY_HEADER);
            }
            if !hints.is_empty() {
                score = score.max(SCORE_TRACK_HINTS);
            }
        }

        Some(ProbeHit {
            format: FormatId::asf(),
            score,
            track_hints: hints,
            prefix_consumed: consumed,
        })
    }
}

/// Sniff one Stream Properties payload (start..end, ≥54 bytes by the
/// caller's contract) for a decodable track hint: the payload's
/// leading stream-type GUID picks the family, the type-specific data
/// at +54 carries the WAVEFORMATEX (audio) or the short
/// VIDEOINFOHEADER + BITMAPINFOHEADER (video).
///
/// Only the decodable families produce hints (module docs); a
/// truncated or unknown TSD yields none — the demuxer owns track
/// truth and hard-error semantics.
fn sniff_stream_properties(prefix: &[u8], start: usize, end: usize) -> Vec<TrackHint> {
    let payload = &prefix[start..end];
    if payload.len() < SP_FIXED_BYTES {
        return Vec::new();
    }
    // The TSD length the SP declares (bounded by the payload it
    // actually has — a lie cannot extend the sniff).
    let tsd_len = u32_le(payload, 40) as usize;
    let tsd_start = SP_FIXED_BYTES;
    let tsd_end = tsd_start.saturating_add(tsd_len).min(payload.len());
    let tsd = &payload[tsd_start..tsd_end];

    let hint = if &payload[0..16] == &STREAM_TYPE_AUDIO_GUID {
        sniff_waveformatex(tsd)
    } else if &payload[0..16] == &STREAM_TYPE_VIDEO_GUID {
        sniff_video_info(tsd)
    } else {
        None
    };
    match hint {
        Some(hint) => Vec::from([hint]),
        None => Vec::new(),
    }
}

/// The audio TSD is a WAVEFORMATEX (the demuxer's own
/// `parse_waveformatex` layout): tag WORD at 0, bits WORD at 14 —
/// plain PCM tags hint their descriptor, everything else stays
/// unhinted.
fn sniff_waveformatex(tsd: &[u8]) -> Option<TrackHint> {
    if tsd.len() < 18 {
        return None; // too short to carry the base WAVEFORMATEX
    }
    let tag = u16_le(tsd, 0);
    let bits = u16_le(tsd, 14);
    let name = pcm_descriptor(tag, bits)?;
    TrackHint::new(MediaKind::Audio, name).ok()
}

/// The video TSD is the short VIDEOINFOHEADER form (the demuxer's own
/// `parse_video_info` layout): width/height DWORDs, the observed
/// `0x02` byte, a WORD data size, then the BITMAPINFOHEADER whose
/// `biCompression` fourcc sits at TSD+11+16. Only `MJPG` hints
/// (`mjpeg`) — the one video fourcc the CLI dispatch decodes.
fn sniff_video_info(tsd: &[u8]) -> Option<TrackHint> {
    if tsd.len() < 27 {
        return None; // cannot carry the data-size WORD + BITMAPINFOHEADER head
    }
    let data_size = u16_le(tsd, 9) as usize;
    if data_size < 40 {
        return None; // no closed BITMAPINFOHEADER — the demuxer will refuse typed
    }
    if 11 + data_size > tsd.len() {
        return None; // the declared header overruns the TSD bytes we have
    }
    let compression = &tsd[27..31];
    if compression == b"MJPG" {
        return TrackHint::new(MediaKind::Video, "mjpeg").ok();
    }
    None // WMV1/2/3, MP43, VC-1 …: no decoder arm, never a promise
}

/// The PCM WAVEFORMATEX tag × bit-width → descriptor table — the
/// demuxer's own §4.5 naming (`codec_descriptor`'s plain-PCM ladder),
/// the same table avi.rs pins for RIFF `strf`.
fn pcm_descriptor(tag: u16, bits: u16) -> Option<&'static str> {
    match (tag, bits) {
        (0x0001, 8) => Some("pcm_u8"),
        (0x0001, 16) => Some("pcm_s16le"),
        (0x0001, 24) => Some("pcm_s24le"),
        (0x0001, 32) => Some("pcm_s32le"),
        (0x0003, 32) => Some("pcm_f32le"),
        (0x0003, 64) => Some("pcm_f64le"),
        _ => None,
    }
}

/// Little-endian u16 at `at` (caller bounds-checks; ASF is
/// little-endian throughout).
fn u16_le(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

/// Little-endian u32 at `at`.
fn u32_le(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Little-endian u64 at `at`.
fn u64_le(bytes: &[u8], at: usize) -> u64 {
    let mut raw = [0u8; 8];
    raw.copy_from_slice(&bytes[at..at + 8]);
    u64::from_le_bytes(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok<T, E: std::fmt::Display>(r: Result<T, E>) -> T {
        match r {
            Ok(v) => v,
            Err(e) => unreachable!("{e}"),
        }
    }

    // ------------------------------------------------------------------
    // A tiny ASF builder (the demux crate's `test_support` grammar,
    // local copy — the media-probe crate cannot reach into demux):
    // Header Object head + child objects + a trailing Data Object
    // GUID. Sizes count the whole object (24 + payload), patched
    // into place exactly like `test_support::child`.
    // ------------------------------------------------------------------

    fn guid(out: &mut Vec<u8>, bytes: &[u8; 16]) {
        out.extend_from_slice(bytes);
    }

    fn qword(out: &mut Vec<u8>, value: u64) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn dword(out: &mut Vec<u8>, value: u32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn word(out: &mut Vec<u8>, value: u16) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    /// One header child: GUID + size + payload (size patched).
    fn child(out: &mut Vec<u8>, bytes: &[u8; 16], payload: &[u8]) {
        guid(out, bytes);
        qword(out, 0); // patched below
        let size_pos = out.len() - 8;
        out.extend_from_slice(payload);
        let size = (24 + payload.len()) as u64;
        out[size_pos..size_pos + 8].copy_from_slice(&size.to_le_bytes());
    }

    /// A minimal 80-byte File Properties payload (the demuxer's
    /// `file_properties_payload` shape: zeros + the seekable flags).
    fn fpo_payload() -> Vec<u8> {
        let mut p = vec![0u8; 80];
        // Preroll (offset 56) and flags (64): seekable-only 0x2.
        p[64..68].copy_from_slice(&2u32.to_le_bytes());
        p
    }

    /// One audio Stream Properties payload: audio type, audio-spread
    /// EC type, zero offsets, TSD length, stream number 1, then the
    /// WAVEFORMATEX TSD verbatim.
    fn audio_sp_payload(wfx: &[u8]) -> Vec<u8> {
        let mut p = Vec::with_capacity(54 + wfx.len());
        guid(&mut p, &STREAM_TYPE_AUDIO_GUID);
        guid(
            &mut p,
            &[
                0x50, 0xCD, 0xC3, 0xBF, 0x8F, 0x61, 0xCF, 0x11, 0x8B, 0xB2, 0x00, 0xAA, 0xB4, 0xE2,
                0x20, 0xC0,
            ],
        );
        qword(&mut p, 0); // Time offset
        dword(&mut p, wfx.len() as u32); // TSD length
        dword(&mut p, 0); // EC data length
        word(&mut p, 1); // Stream number
        word(&mut p, 0); // Language index
        word(&mut p, 0); // The 2 unpinned flag bytes
        p.extend_from_slice(wfx);
        p
    }

    /// One video Stream Properties payload: video type, the zero-GUID
    /// EC type, then the short VIDEOINFOHEADER + BITMAPINFOHEADER TSD
    /// (width/height, the observed 0x02 byte, data size 40, the
    /// fourcc).
    fn video_sp_payload(fourcc: &[u8; 4], width: u32, height: u32) -> Vec<u8> {
        let mut tsd = Vec::with_capacity(51);
        dword(&mut tsd, width);
        dword(&mut tsd, height);
        tsd.push(0x02); // The observed byte
        word(&mut tsd, 40); // Data size (one closed BITMAPINFOHEADER)
        dword(&mut tsd, 40); // biSize
        dword(&mut tsd, width); // biWidth
        dword(&mut tsd, height); // biHeight
        word(&mut tsd, 1); // biPlanes
        word(&mut tsd, 24); // biBitCount
        tsd.extend_from_slice(fourcc); // biCompression
        dword(&mut tsd, 0); // biSizeImage (advisory)
        // The closed BITMAPINFOHEADER's own tail (biSize = 40 counts
        // these four): XPelsPerMeter, YPelsPerMeter, ClrUsed,
        // ClrImportant — a real MJPG carriage carries the full
        // 40-byte header the declared data size names; the sniff
        // honestly refuses a TSD shorter than its own declaration.
        dword(&mut tsd, 0); // biXPelsPerMeter
        dword(&mut tsd, 0); // biYPelsPerMeter
        dword(&mut tsd, 0); // biClrUsed
        dword(&mut tsd, 0); // biClrImportant
        let mut p = Vec::with_capacity(54 + tsd.len());
        guid(&mut p, &STREAM_TYPE_VIDEO_GUID);
        guid(&mut p, &[0u8; 16]); // The zero EC type (video fixtures)
        qword(&mut p, 0);
        dword(&mut p, tsd.len() as u32);
        dword(&mut p, 0);
        word(&mut p, 1);
        word(&mut p, 0);
        word(&mut p, 0);
        p.extend_from_slice(&tsd);
        p
    }

    /// An 18-byte WAVEFORMATEX (the demuxer's `waveformatex` shape).
    fn wfx(tag: u16, channels: u16, rate: u32, align: u16, bits: u16) -> Vec<u8> {
        let mut p = Vec::with_capacity(18);
        word(&mut p, tag);
        word(&mut p, channels);
        dword(&mut p, rate);
        dword(&mut p, u32::from(align) * rate);
        word(&mut p, align);
        word(&mut p, bits);
        word(&mut p, 0); // cbSize
        p
    }

    /// A full header: FPO + one audio SP (PCM) + one video SP (MJPG),
    /// closed by the Data Object GUID — the fixture family's shape.
    fn full_asf() -> Vec<u8> {
        let mut children = Vec::new();
        child(&mut children, &FILE_PROPERTIES_GUID, &fpo_payload());
        child(
            &mut children,
            &STREAM_PROPERTIES_GUID,
            &audio_sp_payload(&wfx(0x0001, 1, 8000, 2, 16)),
        );
        child(
            &mut children,
            &STREAM_PROPERTIES_GUID,
            &video_sp_payload(b"MJPG", 64, 48),
        );
        let mut out = Vec::new();
        guid(&mut out, &HEADER_GUID);
        qword(&mut out, 0); // patched below
        dword(&mut out, 3); // Declared children
        out.extend_from_slice(&[0x01, 0x02]); // The 2 reserved bytes
        let size_pos = 16;
        out.extend_from_slice(&children);
        let header_size = out.len() as u64;
        out[size_pos..size_pos + 8].copy_from_slice(&header_size.to_le_bytes());
        guid(&mut out, &DATA_GUID);
        out
    }

    fn probe(prefix: &[u8]) -> Option<ProbeHit> {
        AsfSignature.probe(prefix, &SourceMeta::new(None, None))
    }

    fn hint_rows(hit: &ProbeHit) -> Vec<(MediaKind, &str)> {
        hit.track_hints
            .iter()
            .map(|h| (h.kind, h.codec.as_str()))
            .collect()
    }

    #[test]
    fn magic_only_anchors_at_seventy() {
        // The bare GUID: 16 bytes, no structure visible.
        let window = HEADER_GUID;
        let hit = match probe(&window) {
            Some(h) => h,
            None => unreachable!("magic anchors"),
        };
        assert_eq!(hit.format.as_str(), "asf");
        assert_eq!(hit.score, 70);
        assert!(hit.track_hints.is_empty());
        assert_eq!(hit.prefix_consumed, 16);
    }

    #[test]
    fn short_foreign_and_broadcast_prefixed_windows_do_not_anchor() {
        // A GUID prefix cut inside 16 bytes, a foreign container, the
        // Data GUID alone (the object AFTER a header never anchors
        // one), and the broadcast `$H`-prefixed family (12 MMS bytes
        // ahead of the GUID — the demuxer's own probe-miss).
        let mut broadcast = vec![0x24, 0x48, 0x2F, 0x03, 0, 0, 0, 0, 0, 0x0C, 0x2F, 0x03];
        broadcast.extend_from_slice(&HEADER_GUID);
        let mut cut = Vec::new();
        cut.extend_from_slice(&HEADER_GUID[..15]);
        for window in [
            &cut[..],
            &b"RIFF\x00\x00\x00\x00WAVE"[..],
            &DATA_GUID[..],
            broadcast.as_slice(),
            &b""[..],
        ] {
            assert!(probe(window).is_none(), "must not anchor: {window:?}");
        }
        assert!(AsfSignature.extensions() == &["asf", "wmv", "wma"]);
    }

    #[test]
    fn data_object_confirms_structure() {
        let full = full_asf();
        // Cut right after the Data Object GUID: the whole declared
        // header extent is in the window, so the object tree is
        // confirmed — but no child sniffed hints, and the FPO is
        // visible too, so the rung is the primary-header 90.
        let hit = match probe(&full) {
            Some(h) => h,
            None => unreachable!("anchors"),
        };
        assert_eq!(hit.score, 95, "the full header carries track hints");
        // Isolate the structure rung: a header with children the
        // signature does not read (unknown GUIDs only) still shows the
        // Data Object after the extent.
        let mut children = Vec::new();
        child(&mut children, &[0xEE; 16], &[0u8; 8]);
        let mut out = Vec::new();
        guid(&mut out, &HEADER_GUID);
        qword(&mut out, 0);
        dword(&mut out, 1);
        out.extend_from_slice(&[0x01, 0x02]);
        let size_pos = 16;
        out.extend_from_slice(&children);
        let header_size = out.len() as u64;
        out[size_pos..size_pos + 8].copy_from_slice(&header_size.to_le_bytes());
        guid(&mut out, &DATA_GUID);
        let hit = match probe(&out) {
            Some(h) => h,
            None => unreachable!("anchors"),
        };
        assert_eq!(hit.score, 80, "Data Object + no FPO + no hints");
        assert!(hit.track_hints.is_empty());
    }

    #[test]
    fn file_properties_confirms_primary_header_without_the_tree() {
        // A header carrying only the FPO, cut before the Data Object
        // (the window ends inside the declared extent): the primary
        // header rung, no structure confirmation possible.
        let mut children = Vec::new();
        child(&mut children, &FILE_PROPERTIES_GUID, &fpo_payload());
        let mut out = Vec::new();
        guid(&mut out, &HEADER_GUID);
        qword(&mut out, 0);
        dword(&mut out, 1);
        out.extend_from_slice(&[0x01, 0x02]);
        let size_pos = 16;
        out.extend_from_slice(&children);
        let header_size = out.len() as u64;
        out[size_pos..size_pos + 8].copy_from_slice(&header_size.to_le_bytes());
        let hit = match probe(&out) {
            Some(h) => h,
            None => unreachable!("anchors"),
        };
        assert_eq!(hit.score, 90);
        assert!(hit.track_hints.is_empty());
    }

    #[test]
    fn full_header_sniffs_both_decodable_tracks() {
        let full = full_asf();
        let hit = match probe(&full) {
            Some(h) => h,
            None => unreachable!("anchors"),
        };
        assert_eq!(hit.format.as_str(), "asf");
        assert_eq!(hit.score, 95);
        assert_eq!(
            hint_rows(&hit),
            vec![(MediaKind::Audio, "pcm_s16le"), (MediaKind::Video, "mjpeg"),],
            "the decodable families only — named as the demuxer names them"
        );
        // The scan reached the Data Object GUID past the header.
        assert!(hit.prefix_consumed > full.len() - 16);
        assert!(hit.prefix_consumed <= full.len());
    }

    #[test]
    fn non_decodable_payloads_stay_unhinted() {
        // WMAv2 audio (tag 0x0161) and a WMV2 video fourcc: the same
        // full shape, zero hints — never a decoder promise (the CLI's
        // codec_unavailable refusal owns them).
        let mut children = Vec::new();
        child(&mut children, &FILE_PROPERTIES_GUID, &fpo_payload());
        child(
            &mut children,
            &STREAM_PROPERTIES_GUID,
            &audio_sp_payload(&wfx(0x0161, 1, 8000, 256, 16)),
        );
        child(
            &mut children,
            &STREAM_PROPERTIES_GUID,
            &video_sp_payload(b"WMV2", 64, 48),
        );
        let mut out = Vec::new();
        guid(&mut out, &HEADER_GUID);
        qword(&mut out, 0);
        dword(&mut out, 3);
        out.extend_from_slice(&[0x01, 0x02]);
        let size_pos = 16;
        out.extend_from_slice(&children);
        let header_size = out.len() as u64;
        out[size_pos..size_pos + 8].copy_from_slice(&header_size.to_le_bytes());
        guid(&mut out, &DATA_GUID);
        let hit = match probe(&out) {
            Some(h) => h,
            None => unreachable!("anchors"),
        };
        assert!(hit.track_hints.is_empty(), "no decoder, no hint");
        assert_eq!(hit.score, 90, "FPO seen, hints empty");
    }

    #[test]
    fn lying_sizes_and_every_truncation_never_panic() {
        // The flip4 discipline on GUID+size objects: a lying child
        // size merely clamps the walk to the window; every truncation
        // of the full shape must stay panic-free and still anchor.
        let full = full_asf();
        for cut in 0..=full.len() {
            let hit = probe(&full[..cut]);
            if cut >= 16 {
                assert!(hit.is_some(), "the GUID is intact at {cut}");
            } else {
                assert!(hit.is_none(), "the GUID is cut at {cut}");
            }
        }
        // Lying size fields: the header size, a child size below the
        // 24-byte object floor, and the audio SP's declared TSD
        // length (a DWORD — clamped by the payload bytes that exist).
        let mut lying = full.clone();
        lying[16..24].copy_from_slice(&u64::MAX.to_le_bytes());
        let _ = probe(&lying);
        let _ = probe(&lying[..lying.len() / 2]);
        let mut lying = full.clone();
        lying[46..54].copy_from_slice(&9u64.to_le_bytes());
        let _ = probe(&lying);
        let _ = probe(&lying[..lying.len() / 2]);
        let mut lying = full.clone();
        // The audio SP child sits at 134; its TSD-length DWORD at
        // payload+40 (158+40).
        lying[198..202].copy_from_slice(&u32::MAX.to_le_bytes());
        let _ = probe(&lying);
        let _ = probe(&lying[..lying.len() / 2]);
        // Single-byte mutations across the whole header region never
        // panic (the signature/mod.rs sweep's local twin).
        for pos in 0..full.len().min(256) {
            for value in [0x00u8, 0xFF] {
                let mut mutated = full.clone();
                mutated[pos] = value;
                let _ = probe(&mutated);
            }
        }
    }

    #[test]
    fn hint_construction_is_the_registry_vocabulary() {
        // The hint codec strings must be valid L0 descriptors (the
        // TrackHint constructor's own gate) — pinned for both rows.
        assert!(TrackHint::new(MediaKind::Audio, "pcm_s16le").is_ok());
        assert!(TrackHint::new(MediaKind::Video, "mjpeg").is_ok());
        assert_eq!(
            ok(FormatId::parse("asf")).as_str(),
            "asf",
            "the format id grammar accepts the family id"
        );
    }
}
