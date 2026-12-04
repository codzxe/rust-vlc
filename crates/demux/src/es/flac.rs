//! Raw FLAC elementary-stream access (card 5.I3a's FLAC lane, FX15-A01
//! re-land): the native `fLaC` byte stream over the landed
//! [`Demuxer`](plugin_api::Demuxer) contract — the demux-side twin of
//! the codecs crate's FLAC module (card 5.A1), consumed by the CLI's
//! ES container host (the `flac` probe id — the fLaC marker + metadata
//! shape [`crate::es`]'s registry surfaces for the family).
//!
//! # What this owns
//!
//! The framing half only — never a decode: the `fLaC` stream marker,
//! the metadata chain (block headers walked, every body skipped by
//! length except the 34-byte STREAMINFO, which is captured **verbatim**
//! for the decode gate), and the frame walk. The frame-header grammar
//! (sync `0xFF`+`0xF8/9`, block-size/sample-rate codes, channel
//! assignment, the UTF-8-coded number, the escapes, the CRC-8) is the
//! walk-oracle grammar (`scripts/fx15_flac_walk.py`, the previous
//! session's oracle) and the codecs-side `seek.rs` twin — layer
//! ordering forbids sharing the crate, so this module keeps a thin
//! local copy of the tables, the STREAMINFO field layout and the CRC-8
//! (the mp3 module's ISO-tables precedent: the decode-domain surfaces
//! — subframes, CRC-16, MD5 — stay with the decoder).
//!
//! # The lane shape (the honest decision the module doc owes)
//!
//! Two forms share one demuxer:
//!
//! * **the container form** (`fLaC` marker present — the probe's
//!   `flac` id, the only form the CLI registry routes): the metadata
//!   chain is walked, the STREAMINFO facts (rate, channels, block
//!   sizes, declared total) name the track and the blob is exposed
//!   for the container host's `extra_data` harvest (the FLAC
//!   decoder's configure gate — the retired `open_flac` refusal's own
//!   landing contract).
//! * **the bare form** (no marker, `RawFlacDemuxer::new` over
//!   headerless frame bytes): the open scan locates the first frame
//!   and the track's rate comes from the first header's coded rate
//!   table value. A first frame that defers its rate to STREAMINFO
//!   (code 0) is the typed refusal — no facts exist to name it, and a
//!   guessed rate is never minted.
//!
//! # Framing truth (the FLAC-specific honesty)
//!
//! FLAC frame headers carry **no size field**: a frame's extent is the
//! span up to the *next* TRUE frame header (verified by the full
//! grammar including CRC-8 — the entropy-coded bodies false-sync at
//! ~2⁻⁸ per structural candidate, killed by the CRC). One frame = one
//! packet (the whole frame, header included — the decoder's own packet
//! shape). The last frame runs to end-of-stream. Timing is exact
//! sample arithmetic: pts is the header's own number converted per the
//! spec §6 rule (variable blocking → the number IS the first sample;
//! fixed blocking → number × the stream's block size when STREAMINFO
//! declares min == max — the ffmpeg/libFLAC tail-frame rule, pinned by
//! the codecs side against ffprobe packet pts — else number × the
//! frame's own block size), `duration` = the frame's block size.
//!
//! # The declared max-frame bound is ADVISORY (the FX15 dead-zone lesson)
//!
//! STREAMINFO's `max_frame_size` is metadata, not a framing law: the
//! committed ffmpeg-authored fixtures themselves undershoot it
//! (measured with the walk oracle: `flac_s16_stereo_44100.flac`
//! declares 1085 while every mid-frame is 1271–1326 bytes;
//! `flac_s24_stereo_48000.flac` declares 1914 against 8023–9025-byte
//! frames). The previous session's walk clipped its scan *reads* at
//! the declared bound and dropped those real frames as phantom
//! "damage" — the read-overhang defect this re-land fixes: the scan
//! windows here read to the stream end (never clipped at a bound), the
//! candidate start bound alone delimits the scan, and every window
//! carries a 16-byte overlap (`HEADER_MAX`, the annexb `OVERLAP`
//! precedent) so a header straddling a read edge is re-examined
//! whole. The only hard limit is the packet pool ceiling
//! ([`MAX_FRAME_BYTES`]) — a frame whose next header starts past it is
//! the typed `ResourceLimit` refusal, never a dropped frame and never
//! an unbounded scan.
//!
//! # Damage policy
//!
//! The first frame is located by a bounded open scan (the container
//! form starts after the metadata chain; the bare form from byte 0);
//! no parseable header inside [`MAX_OPEN_SCAN_BYTES`] is the typed
//! `Unsupported`-after-scan refusal. Mid-stream, a failed header at
//! the walk triggers a bounded resync (the next TRUE header, a
//! `Recovered` event, damage logged); a metadata chain that lies
//! (block type 127, duplicate STREAMINFO, a body past end-of-stream)
//! is a typed refusal at `start`. A truncated *final frame* is NOT
//! demux-detectable (no size field exists to compare against): the
//! short tail is emitted, the same divergence the Annex-B module
//! records — frame CRC-16 damage is the decoder's own typed error.
//! Seeks are the family's typed refusal (no index is mapped here; the
//! SEEKTABLE surface stays decode-domain with the codecs-side planner).
//!
//! # House rules
//!
//! The family's own: std-only, no `unsafe`, no `unwrap`/`expect` in
//! non-test code, every scan windowed, every pool slot
//! ceiling-checked (MP §12), damage budgets typed.

use std::collections::VecDeque;

use media_types::error::ErrorContext;
use media_types::ids::{CodecDescriptor, GenerationId, MediaKind, StreamId, TrackFlags, TrackId};
use media_types::packet::SharedBytes;
use media_types::time::{Duration, Nanoseconds, Stamp, TimeBase, TimeSpan, Timestamp, TrackTiming};
use media_types::{EngineError, Packet, Track};
use plugin_api::{DemuxEvent, Demuxer};

use crate::avi::header::DamageLog;
use crate::avi::riff::{PayloadSlots, SourceReader};

/// File extensions this demuxer claims (the R3 registry row).
pub const EXTENSIONS: &[&str] = &["flac"];

/// Maximum bytes the open scan walks hunting the first frame header
/// (the bare form; the container form starts at the metadata walk's
/// own anchor).
pub const MAX_OPEN_SCAN_BYTES: u64 = 64 * 1024;

/// Maximum bytes a mid-stream resync scan reads hunting the next
/// header after damage (the mp3 sibling's recovery budget).
pub const MAX_RECOVERY_SCAN_BYTES: u64 = 4 * 1024 * 1024;

/// Maximum bytes of one metadata block trusted and skipped
/// (ceiling-checked; the mp3 ID3 cap's twin).
pub const MAX_METADATA_BYTES: u64 = 16 * 1024 * 1024;

/// Maximum bytes of one frame packet (the pool ceiling AND the
/// next-header scan budget — the only hard framing limit; the
/// declared STREAMINFO bound is advisory, see the module docs).
pub const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// The `fLaC` stream marker (spec §2).
const MARKER: [u8; 4] = [0x66, 0x4C, 0x61, 0x43];

/// STREAMINFO block type (spec §5) and its fixed body length.
const STREAMINFO_BLOCK_TYPE: u8 = 0;
const STREAMINFO_LEN: usize = 34;

/// The metadata block type the spec itself marks invalid.
const INVALID_BLOCK_TYPE: u8 = 127;

/// Longest a frame header can be (4 fixed + 7 number + 2 + 2 escapes
/// + the CRC-8 byte) — the scan windows' overlap carry.
const HEADER_MAX: usize = 16;

/// The scan window read size (bounded reads; the carry below keeps
/// edge-straddling headers whole).
const WINDOW: u64 = 64 * 1024;

fn mint(kind: media_types::ErrorKind, code: &'static str) -> EngineError {
    EngineError::new(
        media_types::PipelineStage::Demux,
        kind,
        ErrorContext::new(code),
    )
}

/// The demux-side STREAMINFO facts (the thin local twin of the codecs
/// crate's `StreamInfo` — layer ordering forbids sharing; the MD5 and
/// the bit depth stay decode-domain, only the framing-relevant fields
/// are read here).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamFacts {
    /// Minimum block size in inter-channel samples.
    pub min_block_size: u16,
    /// Maximum block size in inter-channel samples.
    pub max_block_size: u16,
    /// Sample rate in Hz (validated non-zero).
    pub sample_rate: u32,
    /// Channel count, 1..=8.
    pub channels: u32,
    /// Bits per sample, 4..=32 (carried for the host's geometry).
    pub bits_per_sample: u32,
    /// Total inter-channel samples; `None` when the encoder did not
    /// know (the 0106 metadata-only shape).
    pub total_samples: Option<u64>,
}

/// Parse the 34-byte STREAMINFO body (spec §5.1 field layout — the
/// codecs-side `parse_streaminfo` twin, validity posture included: a
/// zero rate or an impossible block-size pair refuses typed).
///
/// # Errors
/// Typed `Corrupt` (`demux.es.bad-header`) on any spec-invalid field.
pub fn parse_streaminfo(body: &[u8]) -> Result<StreamFacts, EngineError> {
    if body.len() < STREAMINFO_LEN {
        return Err(super::error::bad_header(0));
    }
    let min_block_size = u16::from_be_bytes([body[0], body[1]]);
    let max_block_size = u16::from_be_bytes([body[2], body[3]]);
    // Packed 64-bit field at 10..18: 20-bit rate, 3-bit channels-1,
    // 5-bit bps-1, 36-bit total samples.
    let packed = u64::from_be_bytes(body[10..18].try_into().unwrap_or([0u8; 8]));
    let sample_rate = (packed >> 44) as u32;
    let channels = ((packed >> 41) & 0x7) as u32 + 1;
    let bits_per_sample = ((packed >> 36) & 0x1F) as u32 + 1;
    let total_raw = packed & 0x0000_000F_FFFF_FFFF;
    if sample_rate == 0 {
        return Err(super::error::bad_header(0));
    }
    if min_block_size == 0 || max_block_size < min_block_size {
        return Err(super::error::bad_header(0));
    }
    Ok(StreamFacts {
        min_block_size,
        max_block_size,
        sample_rate,
        channels,
        bits_per_sample,
        total_samples: (total_raw != 0).then_some(total_raw),
    })
}

/// One parsed (validated) FLAC frame header — the walk's atom (spec
/// §6 grammar: the walk-oracle and codecs-side `seek.rs` shapes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHead {
    /// Blocking strategy bit: `true` = variable (the coded number is
    /// the frame's first sample), `false` = fixed (the number is the
    /// frame ordinal).
    pub variable: bool,
    /// The UTF-8-coded number (sample number or frame ordinal).
    pub number: u64,
    /// The frame's block size in inter-channel samples.
    pub block_size: u32,
    /// The header's coded sample rate (`None` when the code defers to
    /// STREAMINFO).
    pub sample_rate: Option<u32>,
    /// Total header length in bytes including the CRC-8.
    pub header_len: usize,
}

/// Parse a frame header at the front of `win`; `None` when the header
/// is not strictly valid (sync, reserved bits and codes, the UTF-8
/// number coding, overlong forms, the escape ranges) **or the CRC-8
/// fails** — a candidate that passes structure but fails CRC is not a
/// frame header (the false-sync killer).
#[must_use]
pub fn parse_head(win: &[u8]) -> Option<FrameHead> {
    if win.len() < 5 {
        return None;
    }
    if win[0] != 0xFF {
        return None;
    }
    // 14-bit sync, then the reserved bit must be 0; the blocking
    // strategy bit is free (0xFF 0xF8 fixed / 0xFF 0xF9 variable).
    if win[1] & 0xFE != 0xF8 {
        return None;
    }
    let variable = win[1] & 0x01 == 1;
    let bs_code = win[2] >> 4;
    let sr_code = win[2] & 0x0F;
    let ch_bps = win[3];
    let channel_code = ch_bps >> 4;
    let bps_code = (ch_bps >> 1) & 0x07;
    if bs_code == 0 {
        return None; // reserved
    }
    if sr_code == 0x0F {
        return None; // invalid (the sync-fooling guard)
    }
    if channel_code > 0x0A {
        return None; // reserved assignments
    }
    if bps_code == 0b011 || bps_code == 0b111 {
        return None; // reserved sizes
    }
    if ch_bps & 0x01 != 0 {
        return None; // reserved bit must be 0
    }
    // Spec §6 field order: the UTF-8 number FIRST, then the escapes,
    // then the CRC-8 (the codecs-side header-truth note — an
    // escape-first draft misparses every escape-coded header).
    let lead = win[4];
    let ones = lead.leading_ones() as usize;
    if ones == 1 || ones >= 7 {
        return None; // continuation lead / 7-byte form
    }
    let extra = ones.saturating_sub(1);
    if extra >= 1 && lead & (0x7F >> extra) == 0 {
        return None; // overlong form (e.g. 0xC0 0x00)
    }
    let mut number = u64::from(lead & (0x7F >> extra)) << (6 * extra);
    for k in 1..=extra {
        let byte = *win.get(4 + k)?;
        if byte & 0xC0 != 0x80 {
            return None;
        }
        number |= u64::from(byte & 0x3F) << (6 * (extra - k));
    }
    if !variable && number > 0x7FFF_FFFF {
        return None; // fixed-blocking ordinal is at most 31 bits (claxon rule)
    }
    let mut at = 4 + 1 + extra;
    let block_size = match bs_code {
        0b0001 => 192,
        0b0110 => {
            let end = u32::from(*win.get(at)?) + 1;
            at += 1;
            end
        }
        0b0111 => {
            let raw = (u32::from(*win.get(at)?) << 8) | u32::from(*win.get(at + 1)?);
            at += 2;
            if raw == 0xFFFF {
                return None; // would exceed the STREAMINFO block-size range
            }
            raw + 1
        }
        code if code < 0b0110 => 576 << (code - 2),
        _ => 256 << (bs_code - 8),
    };
    let sample_rate = match sr_code {
        0 => None,
        1 => Some(88_200),
        2 => Some(176_400),
        3 => Some(192_000),
        4 => Some(8_000),
        5 => Some(16_000),
        6 => Some(22_050),
        7 => Some(24_000),
        8 => Some(32_000),
        9 => Some(44_100),
        10 => Some(48_000),
        11 => Some(96_000),
        0b1100 => {
            // 8-bit kHz escape.
            let rate = u32::from(*win.get(at)?) * 1_000;
            at += 1;
            Some(rate)
        }
        0b1101 => {
            // 16-bit Hz escape.
            let rate = (u32::from(*win.get(at)?) << 8) | u32::from(*win.get(at + 1)?);
            at += 2;
            Some(rate)
        }
        0b1110 => {
            // 16-bit tens-of-Hz escape.
            let rate = ((u32::from(*win.get(at)?) << 8) | u32::from(*win.get(at + 1)?)) * 10;
            at += 2;
            Some(rate)
        }
        _ => return None, // 0b1111 rejected above; the match's totality residue
    };
    let stored = *win.get(at)?;
    if crc8_flac(&win[..at]) != stored {
        return None;
    }
    Some(FrameHead {
        variable,
        number,
        block_size,
        sample_rate,
        header_len: at + 1,
    })
}

/// FLAC header CRC-8 (spec §6: polynomial x⁸+x²+x+1 = 0x07, init 0,
/// no reflection, no final xor) over `data`.
fn crc8_flac(data: &[u8]) -> u8 {
    let mut crc: u8 = 0;
    for &byte in data {
        crc ^= byte;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x07
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// The registry codec descriptor (the mkv/mp4 vocabulary — the FLAC
/// decoder's own `accepts` name).
///
/// # Errors
/// The typed panic-free residue for an ASCII literal that cannot
/// refuse (the 8.A1 sweep posture shared with the siblings).
pub fn descriptor() -> Result<CodecDescriptor, EngineError> {
    CodecDescriptor::new("flac").map_err(|_| super::error::bad_header(0))
}

/// The raw native-FLAC demuxer (see the module docs for the two lane
/// forms, the framing truth and the advisory-bound lesson).
///
/// Construct with [`RawFlacDemuxer::new`] over a seekable,
/// length-known source; `start` walks the metadata chain (container
/// form) or scans for the first header (bare form) and mints the
/// single audio track; `next_event` walks one frame per call. Seeks
/// are the family's typed refusal.
pub struct RawFlacDemuxer {
    reader: SourceReader,
    started: bool,
    eos: bool,
    sticky: Option<(
        media_types::PipelineStage,
        media_types::ErrorKind,
        ErrorContext,
    )>,
    pending: VecDeque<DemuxEvent>,
    track: Option<Track>,
    /// The frame walk's cursor (a TRUE frame start, or end-of-stream).
    walk: u64,
    frames_out: u64,
    /// The track's sample rate (STREAMINFO's, or the bare form's
    /// first coded rate).
    rate: u32,
    facts: Option<StreamFacts>,
    streaminfo_body: Option<Vec<u8>>,
    metadata_skipped: u64,
    pool: PayloadSlots,
    damage: DamageLog,
}

impl RawFlacDemuxer {
    /// Construct over a seekable, length-known source stream.
    ///
    /// # Errors
    /// Typed `Unsupported` (stage `Open`) for unknown-length,
    /// unseekable or empty sources (the family's shared
    /// [`SourceReader`] contract).
    pub fn new(stream: Box<dyn plugin_api::SourceStream>) -> Result<RawFlacDemuxer, EngineError> {
        Ok(RawFlacDemuxer {
            reader: SourceReader::new(stream)?,
            started: false,
            eos: false,
            sticky: None,
            pending: VecDeque::new(),
            track: None,
            walk: 0,
            frames_out: 0,
            rate: 0,
            facts: None,
            streaminfo_body: None,
            metadata_skipped: 0,
            pool: PayloadSlots::new(2, MAX_FRAME_BYTES),
            damage: DamageLog::default(),
        })
    }

    /// The STREAMINFO facts (`None` on the bare form — no metadata
    /// chain exists to carry them).
    #[must_use]
    pub fn facts(&self) -> Option<StreamFacts> {
        self.facts
    }

    /// The verbatim 34-byte STREAMINFO body (`None` on the bare form)
    /// — the container host's `extra_data` harvest, the FLAC decoder's
    /// configure gate.
    #[must_use]
    pub fn streaminfo_body(&self) -> Option<&[u8]> {
        self.streaminfo_body.as_deref()
    }

    /// Frames demuxed so far (the count differential's truth).
    #[must_use]
    pub fn frames_demuxed(&self) -> u64 {
        self.frames_out
    }

    /// Bytes skipped as the marker + metadata chain (the container
    /// form's head; 0 on the bare form).
    #[must_use]
    pub fn metadata_skipped(&self) -> u64 {
        self.metadata_skipped
    }

    /// Total bytes logged as damage (resyncs and inter-frame garbage).
    #[must_use]
    pub fn damage_total(&self) -> u64 {
        self.damage.total
    }

    fn fail(&mut self, err: EngineError) -> EngineError {
        self.sticky = Some((err.stage, err.kind.clone(), err.context.clone()));
        err
    }

    fn sticky_err(&self) -> EngineError {
        let (stage, kind, context) = match self.sticky.as_ref() {
            Some(parts) => parts,
            // Callers gate on `sticky.is_some()`; the None arm is
            // state-machine residue — the typed not-started error, not
            // a panic (dirty-world posture, 8.A1 sweep).
            None => return super::error::not_started(),
        };
        EngineError::new(*stage, kind.clone(), context.clone())
    }

    /// Walk the metadata chain of a `fLaC`-marked stream: block
    /// headers read, bodies skipped by length except the STREAMINFO
    /// (captured verbatim), the walk anchored at the byte after the
    /// last-flagged block. Metadata bytes (marker included) are
    /// counted into [`Self::metadata_skipped`].
    fn walk_metadata(&mut self) -> Result<u64, EngineError> {
        let len = self.reader.length();
        self.metadata_skipped = MARKER.len() as u64;
        let mut pos = MARKER.len() as u64;
        loop {
            if len - pos < 4 {
                // Includes the never-last-flagged chain: the next
                // block header is not there to read.
                return Err(self.fail(super::error::truncated(pos + 4, len)));
            }
            let head = self.reader.read_prefix_at(4, pos)?;
            if head.len() < 4 {
                return Err(self.fail(super::error::truncated(pos + 4, len)));
            }
            let last = head[0] & 0x80 != 0;
            let block_type = head[0] & 0x7F;
            let block_len = u64::from(u32::from_be_bytes([0, head[1], head[2], head[3]]));
            if block_len > MAX_METADATA_BYTES {
                return Err(self.fail(super::error::bad_header(pos)));
            }
            let end = pos + 4 + block_len;
            if end > len {
                return Err(self.fail(super::error::truncated(end, len)));
            }
            match block_type {
                STREAMINFO_BLOCK_TYPE => {
                    if self.streaminfo_body.is_some() {
                        return Err(self.fail(super::error::bad_header(pos)));
                    }
                    if block_len != STREAMINFO_LEN as u64 {
                        return Err(self.fail(super::error::bad_header(pos)));
                    }
                    let body = self.reader.read_prefix_at(STREAMINFO_LEN, pos + 4)?;
                    if body.len() < STREAMINFO_LEN {
                        return Err(self.fail(super::error::truncated(pos + 4 + 34, len)));
                    }
                    let facts = parse_streaminfo(&body).map_err(|err| self.fail(err))?;
                    self.rate = facts.sample_rate;
                    self.facts = Some(facts);
                    self.streaminfo_body = Some(body);
                }
                INVALID_BLOCK_TYPE => {
                    return Err(self.fail(super::error::bad_header(pos)));
                }
                // 1 padding, 2 application, 3 seektable, 4 vorbis
                // comment, 5 cue sheet, 6 picture, 7..=126 reserved —
                // all skipped by length (a reader must skip what it
                // does not know; 127 alone is invalid per spec).
                _ => {}
            }
            self.metadata_skipped += 4 + block_len;
            pos = end;
            if last {
                return Ok(pos);
            }
        }
    }

    /// The bounded forward scan for the next TRUE frame start: a
    /// candidate in `[from, hard)` whose full grammar (structure,
    /// UTF-8 number, escapes, CRC-8) parses.
    ///
    /// The read windows extend to the **stream end**, never to
    /// `hard`: a header that *begins* before `hard` but needs bytes
    /// past it must still parse — the read-overhang fix for the
    /// previous session's dead zone (its walk clipped reads at the
    /// declared max-frame bound and dropped the straddling frames as
    /// phantom damage). The last [`HEADER_MAX`] bytes of every window
    /// are re-read by the next one (the annexb `OVERLAP` carry), so a
    /// header straddling a *read edge* is examined whole too.
    fn scan_for_header(&mut self, from: u64, hard: u64) -> Result<Option<u64>, EngineError> {
        let len = self.reader.length();
        let hard = hard.min(len);
        let mut at = from;
        while at < hard {
            let want = ((len - at).min(WINDOW)) as usize;
            if want < 2 {
                break;
            }
            let win = self.reader.read_prefix_at(want, at)?;
            if win.len() < 2 {
                // A short-serving source (or the stream's last byte):
                // no full sync pair exists there.
                break;
            }
            for i in 0..win.len() - 1 {
                let pos = at + i as u64;
                if pos >= hard {
                    // Every candidate before `hard` in this window was
                    // rejected; later ones are out of the scan's scope.
                    return Ok(None);
                }
                if win[i] == 0xFF && win[i + 1] & 0xFE == 0xF8 && parse_head(&win[i..]).is_some() {
                    return Ok(Some(pos));
                }
            }
            // Carry the tail: the last HEADER_MAX bytes are re-read
            // next window so an edge-straddling header parses there.
            let stride = win.len().saturating_sub(HEADER_MAX).max(1);
            at += stride as u64;
        }
        Ok(None)
    }

    /// Mint the single audio track: the codec descriptor, the exact
    /// sample clock (1/rate — the rate is parse-validated non-zero),
    /// the declared extent as the span end when STREAMINFO knows it
    /// (FLAC declares its total honestly, unlike raw MPEG audio).
    fn mint_track(&mut self) -> Result<Track, EngineError> {
        let base = TimeBase {
            num: 1,
            den: self.rate,
        };
        let span_end = self
            .facts
            .and_then(|facts| facts.total_samples)
            .map(|total| {
                Stamp::Present(Timestamp::new(
                    i64::try_from(total).unwrap_or(i64::MAX),
                    base,
                ))
            })
            .unwrap_or(Stamp::Missing);
        let track = Track {
            id: TrackId::new(0),
            stream: StreamId::new(0),
            kind: MediaKind::Audio,
            language: None,
            codec: descriptor()?,
            title: None,
            flags: TrackFlags::NONE,
            timing: TrackTiming {
                span: TimeSpan {
                    start: Stamp::Present(Timestamp::new(0, base)),
                    end: span_end,
                },
                base,
                gaps: Vec::new(),
            },
        };
        self.track = Some(track.clone());
        Ok(track)
    }

    /// The frame's first-sample conversion (spec §6, the codecs-side
    /// `first_sample` twin): variable blocking → the coded number IS
    /// the sample; fixed blocking → number × the stream's block size
    /// when STREAMINFO declares min == max (the ffmpeg/libFLAC
    /// tail-frame rule), else number × the frame's own block size.
    fn first_sample(&self, head: &FrameHead) -> u64 {
        if head.variable {
            head.number
        } else {
            match self.facts {
                Some(facts) if facts.min_block_size == facts.max_block_size => {
                    head.number.saturating_mul(u64::from(facts.max_block_size))
                }
                _ => head.number.saturating_mul(u64::from(head.block_size)),
            }
        }
    }

    /// Emit the frame `[from, to)` as one packet (header included).
    fn emit(&mut self, from: u64, to: u64, head: FrameHead) -> Result<(), EngineError> {
        let track = self
            .track
            .clone()
            .ok_or_else(|| self.fail(super::error::not_started()))?;
        let size = usize::try_from(to - from).unwrap_or(usize::MAX);
        if size > MAX_FRAME_BYTES {
            return Err(self.fail(mint(
                media_types::ErrorKind::ResourceLimit {
                    limit: media_types::error::LimitKind::Memory,
                    budget: MAX_FRAME_BYTES as u64,
                    attempted: to - from,
                },
                "demux.es.flac.frame-too-large",
            )));
        }
        let data: SharedBytes = self
            .pool
            .fill(size, |buf| self.reader.read_prefix_into(buf, from))?;
        let base = track.timing.base;
        let pts = Stamp::Present(Timestamp::new(
            i64::try_from(self.first_sample(&head)).unwrap_or(i64::MAX),
            base,
        ));
        let ns = u128::from(head.block_size) * 1_000_000_000 / u128::from(self.rate);
        let duration = u64::try_from(ns)
            .ok()
            .map(|n| Duration::Known(Nanoseconds(n)));
        let param_change = head.sample_rate.is_some_and(|rate| rate != self.rate);
        if param_change {
            self.damage.note(0, "flac: mid-stream parameter change");
            self.pending.push_back(DemuxEvent::Discontinuity);
        }
        self.frames_out += 1;
        self.pending.push_back(DemuxEvent::Packet(Packet {
            track: track.id,
            pts,
            dts: Stamp::Missing,
            duration,
            data,
            keyframe: true, // FLAC frames decode independently (lossless blocks)
            discontinuity: param_change,
            generation: GenerationId::FIRST,
        }));
        self.walk = to;
        Ok(())
    }

    /// One walk step: parse the header at the cursor (resync on
    /// damage), locate the next TRUE header inside the packet
    /// ceiling, emit the frame — or close the final frame at
    /// end-of-stream.
    fn step(&mut self) -> Result<bool, EngineError> {
        let len = self.reader.length();
        if self.walk >= len {
            return Ok(false);
        }
        let want = ((len - self.walk).min(HEADER_MAX as u64)) as usize;
        let win = self.reader.read_prefix_at(want, self.walk)?;
        let head = match parse_head(&win) {
            Some(head) => head,
            None => {
                // Mis-sync: the bounded resync (the mp3 posture).
                let from = self.walk + 1;
                let budget_end = from.saturating_add(MAX_RECOVERY_SCAN_BYTES);
                match self.scan_for_header(from, budget_end)? {
                    Some(target) => {
                        let skipped = target - self.walk;
                        self.damage.note(skipped, "flac: lost sync, resynchronized");
                        self.pending.push_back(DemuxEvent::Recovered {
                            skipped,
                            reason: "flac: lost sync, resynchronized",
                        });
                        self.walk = target;
                        return Ok(true);
                    }
                    None => {
                        if len - from > MAX_RECOVERY_SCAN_BYTES {
                            return Err(self.fail(mint(
                                media_types::ErrorKind::ResourceLimit {
                                    limit: media_types::error::LimitKind::Memory,
                                    budget: MAX_RECOVERY_SCAN_BYTES,
                                    attempted: len - from,
                                },
                                "demux.es.flac.recovery-budget",
                            )));
                        }
                        // Stream ended during recovery: final skip,
                        // clean end.
                        let skipped = len - self.walk;
                        if skipped > 0 {
                            self.damage
                                .note(skipped, "flac: lost sync at end of stream");
                            self.pending.push_back(DemuxEvent::Recovered {
                                skipped,
                                reason: "flac: lost sync at end of stream",
                            });
                        }
                        self.walk = len;
                        return Ok(false);
                    }
                }
            }
        };
        // The frame's extent: the next TRUE header start inside the
        // packet ceiling — the declared max-frame bound is advisory
        // (the module docs' measured fixtures) and never gates this
        // scan.
        let from = self.walk + head.header_len as u64;
        let hard = self.walk.saturating_add(MAX_FRAME_BYTES as u64 + 1);
        match self.scan_for_header(from, hard)? {
            Some(next) => self.emit(self.walk, next, head)?,
            None => {
                if len - self.walk > MAX_FRAME_BYTES as u64 {
                    return Err(self.fail(mint(
                        media_types::ErrorKind::ResourceLimit {
                            limit: media_types::error::LimitKind::Memory,
                            budget: MAX_FRAME_BYTES as u64,
                            attempted: len - self.walk,
                        },
                        "demux.es.flac.frame-too-large",
                    )));
                }
                // The final frame runs to end-of-stream (the framing
                // truth note: a mid-frame EOF cut is not demux
                // detectable — no size field exists; the CRC-16 damage
                // is the decoder's own typed error).
                self.emit(self.walk, len, head)?;
            }
        }
        Ok(true)
    }
}

impl Demuxer for RawFlacDemuxer {
    fn start(&mut self) -> Result<Vec<Track>, EngineError> {
        if self.started {
            return Ok(vec![
                self.track
                    .clone()
                    .ok_or_else(|| self.fail(super::error::not_started()))?,
            ]);
        }
        if self.sticky.is_some() {
            return Err(self.sticky_err());
        }
        let len = self.reader.length();
        let head = self.reader.read_prefix_at(4, 0)?;
        if head.len() == 4 && head.as_slice() == MARKER.as_slice() {
            // The container form (the probe's `flac` id): the
            // metadata chain names the facts; no STREAMINFO at all is
            // the typed bad-header refusal (the codecs-side posture).
            let frames_at = self.walk_metadata()?;
            if self.streaminfo_body.is_none() {
                return Err(self.fail(super::error::bad_header(4)));
            }
            self.walk = frames_at;
        } else {
            // The bare form: the bounded open scan for the first
            // frame; the track's rate is the header's coded value (a
            // STREAMINFO-deferred rate is the typed refusal — nothing
            // exists to name it).
            let scan_end = MAX_OPEN_SCAN_BYTES.min(len);
            match self.scan_for_header(0, scan_end)? {
                Some(at) => {
                    let want = ((len - at).min(HEADER_MAX as u64)) as usize;
                    let win = self.reader.read_prefix_at(want, at)?;
                    match parse_head(&win).and_then(|head| head.sample_rate) {
                        // A STREAMINFO-deferred rate (code 0) or an
                        // escape-coded zero: nothing names the rate
                        // honestly — the typed refusal (a guess is
                        // never minted).
                        Some(rate) if rate > 0 => self.rate = rate,
                        _ => {
                            return Err(self.fail(mint(
                                media_types::ErrorKind::Unsupported {
                                    format: Some(media_types::error::FormatInfo {
                                        name: Some("flac".to_string()),
                                        sniffed: Vec::new(),
                                    }),
                                },
                                "demux.es.flac.no-rate",
                            )));
                        }
                    }
                    self.walk = at;
                }
                None => {
                    let sniff = self.reader.read_prefix_at(16, 0)?;
                    return Err(self.fail(super::error::no_sync("flac", &sniff)));
                }
            }
        }
        self.started = true;
        Ok(vec![self.mint_track()?])
    }

    fn next_event(&mut self) -> Result<DemuxEvent, EngineError> {
        if self.sticky.is_some() {
            return Err(self.sticky_err());
        }
        if !self.started {
            return Err(super::error::not_started());
        }
        while self.pending.is_empty() {
            if self.eos || !self.step()? {
                self.eos = true;
                return Ok(DemuxEvent::EndOfStream);
            }
        }
        match self.pending.pop_front() {
            Some(event) => Ok(event),
            // The loop above breaks only with a front element pinned;
            // the None arm is unreachable state residue — EOS, not a
            // panic (dirty-world posture, 8.A1 sweep).
            None => Ok(DemuxEvent::EndOfStream),
        }
    }

    fn seek(
        &mut self,
        target: media_types::time::TimeSpan,
    ) -> Result<media_types::time::TimeSpan, EngineError> {
        let _ = target;
        Err(mint(
            media_types::ErrorKind::Unsupported { format: None },
            "demux.es.flac.seek.unsupported",
        ))
    }
}
