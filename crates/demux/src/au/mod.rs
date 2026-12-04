//! The AU demuxer (card 5.A2, REALITY-RESCORE row 011 `container-au`
//! — FX15-A02): Sun/NeXT `.snd` — the 24-byte big-endian fixed
//! header, the info-field skip, the served linear/float PCM encoding
//! subset, and the typed refusals for mu-law/ADPCM/everything else.
//!
//! # What this is
//!
//! [`AuDemuxer`] implements the landed
//! [`plugin_api::Demuxer`](plugin_api::Demuxer) contract over any
//! seekable [`SourceStream`](plugin_api::SourceStream). The byte
//! layouts it reads are the Sun/NeXT ones (see [`format`]); the
//! crafted vectors the suite pins are built by this family's own
//! public [`test_support`] — no committed ffmpeg fixture lane exists
//! yet (row 011's note: "5.A2 sibling; trivial" — the crafted
//! vectors are the evidence, recorded in the matrix note).
//!
//! # Design (recorded for review — the AIFF twin's shape)
//!
//! - **The data extent is the packet-extraction truth.** Sound starts
//!   at the header's `data_offset` (bytes 24..data_offset are the
//!   NUL-terminated ASCII info field — skipped positionally, never
//!   read); `next_event` frames the extent into whole sample-frame
//!   packets of at most [`MAX_PACKET_BYTES`] (constant bit-rate, so
//!   the framing is pure arithmetic — the WAV/AIFF packetizer's
//!   arithmetic, big-endian payload).
//! - **Declared sizes are hints; the stream is authority** (D-3/D-9):
//!   the 0xFFFFFFFF/0 `data_size` sentinels resolve to the stream
//!   length; a declared extent past the end of the file clamps, is
//!   damage-noted (`data-extends-past-stream`), delivers its
//!   whole-frame prefix and then fails typed (`error::truncated`).
//! - **The encoding table is the honest subset**: linear 16/24/32-bit
//!   and IEEE float 32/64-bit (`pcm_s16be` … `pcm_f64be`) — exactly
//!   the widths the PCM decode arms serve for the AIFF big-endian
//!   family. mu-law (Sun encoding 1) has no decoder (rg `mulaw|ulaw`
//!   over `crates/codecs/src` = zero hits); 8-bit linear (encoding 2)
//!   is *signed* with no `pcm_s8` registry descriptor (classic-AIFF
//!   8-bit parity); ADPCM/G.72x/fragmented and the unknown rest:
//!   typed `unsupported-encoding` — pretending to demux them helps
//!   nobody (the AIFF `ulaw`/`ima4` rule). The byte-swapped
//!   little-endian AU flavor ("dns.") is a recorded known gap.
//! - **Seeking is arithmetic** (CBR): the landing is the exact sample
//!   frame.
//! - **Bounded memory** (MP §12): payloads ride the pooled
//!   [`PayloadSlots`](crate::avi::riff::PayloadSlots) arena
//!   (`2 × 64 KiB`, one copy per payload), the header read is the
//!   fixed 24 bytes, and every walk position only advances.

use std::collections::VecDeque;

use media_types::error::ErrorContext;
use media_types::ids::{CodecDescriptor, GenerationId, MediaKind, StreamId, TrackFlags, TrackId};
use media_types::time::{Duration, Nanoseconds, Stamp, TimeBase, TimeSpan, Timestamp, TrackTiming};
use media_types::{EngineError, Packet, Track};
use plugin_api::{DemuxEvent, Demuxer, SeekSupport};

use crate::avi::header::DamageLog;
use crate::avi::riff::{PayloadSlots, SourceReader};

pub mod error;
pub mod format;
pub mod test_support;

#[cfg(test)]
mod tests;

/// Maximum packet payload trusted into memory per `next_event`
/// (the WAV/AIFF demuxers' twin constant — same rationale).
pub const MAX_PACKET_BYTES: u64 = 64 * 1024;

/// File extensions this demuxer claims (the R3 registry row).
pub const EXTENSIONS: &[&str] = &["au", "snd"];

/// The probe: do the leading bytes look like a Sun/NeXT AU?
///
/// Recognizes the 4-byte ".snd" magic (0x2E736E64) — the
/// house pattern for non-chunked containers (Ogg's `OggS`, EBML's
/// 4-byte magic). Returns `false` for anything shorter — a probe
/// never claims a format it cannot see. The byte-swapped
/// little-endian flavor ("dns.") deliberately does not match (the
/// module docs' recorded gap).
#[must_use]
pub fn probe(header: &[u8]) -> bool {
    header.len() >= 4 && header[0..4] == format::MAGIC
}

/// The parsed sound region, absolute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SoundRegion {
    /// First sound byte (the header's `data_offset`).
    data_start: u64,
    /// The **declared** end (`data_offset + data_size`, unclamped;
    /// the unknown sentinels resolve to the stream length).
    declared_end: u64,
    /// The effective end (declared ∩ stream).
    effective_end: u64,
}

/// A replayable error shape (the WAV/AIFF twin — see its docs).
#[derive(Debug, Clone, PartialEq, Eq)]
struct StickyShape {
    stage: media_types::PipelineStage,
    kind: media_types::ErrorKind,
    context: ErrorContext,
}

impl StickyShape {
    fn of(err: &EngineError) -> StickyShape {
        StickyShape {
            stage: err.stage,
            kind: err.kind.clone(),
            context: err.context.clone(),
        }
    }

    fn mint(&self) -> EngineError {
        EngineError::new(self.stage, self.kind.clone(), self.context.clone())
    }
}

/// The AU demuxer.
///
/// Construct with [`AuDemuxer::new`] over a seekable source stream,
/// then drive it through the [`Demuxer`] trait: `start` parses the
/// 24-byte fixed header (the info-field skip, the encoding table with
/// typed refusals) and enumerates the one audio track; `next_event`
/// yields whole-sample-frame PCM packets; `seek` maps time →
/// sample-frame arithmetically.
///
/// # Example
///
/// ```
/// use demux::au::AuDemuxer;
/// use plugin_api::{Demuxer, DemuxEvent};
///
/// # fn main() -> Result<(), media_types::EngineError> {
/// # let bytes = au_demo_bytes();
/// let mut stream = demux::avi::test_support::mem_stream(bytes)?;
/// let mut au = AuDemuxer::new(stream)?;
/// let tracks = au.start()?;
/// assert_eq!(tracks.len(), 1);
/// assert_eq!(tracks[0].codec.as_str(), "pcm_s16be");
/// match au.next_event()? {
///     DemuxEvent::Packet(p) => assert!(p.keyframe),
///     _ => unreachable!("a non-empty data region packets first"),
/// }
/// # Ok(())
/// # }
/// # fn au_demo_bytes() -> std::sync::Arc<[u8]> {
/// #   demux::au::test_support::minimal_au(1, 44_100, 3, &[0x12, 0x34])
/// # }
/// ```
pub struct AuDemuxer {
    reader: SourceReader,
    started: bool,
    eos: bool,
    sticky: Option<StickyShape>,
    /// The parsed header facts.
    header: Option<format::AuHeader>,
    sound: Option<SoundRegion>,
    damage: DamageLog,
    /// Next sound byte to read (absolute position).
    walk: u64,
    /// Sample frames already emitted (the PTS ladder).
    frames_emitted: u64,
    pending: VecDeque<DemuxEvent>,
    tracks: Option<Vec<Track>>,
    pool: PayloadSlots,
}

impl AuDemuxer {
    /// Construct over a seekable, length-known source stream.
    ///
    /// No container I/O happens here — this only rejects sources that
    /// cannot carry an AU: unknown length, unseekable, empty.
    ///
    /// # Errors
    /// Typed `Unsupported` (stage `Open`) for those three cases.
    pub fn new(stream: Box<dyn plugin_api::SourceStream>) -> Result<AuDemuxer, EngineError> {
        let reader = SourceReader::new(stream)?;
        Ok(AuDemuxer {
            reader,
            started: false,
            eos: false,
            sticky: None,
            header: None,
            sound: None,
            damage: DamageLog::default(),
            walk: 0,
            frames_emitted: 0,
            pending: VecDeque::new(),
            tracks: None,
            pool: PayloadSlots::new(2, MAX_PACKET_BYTES as usize),
        })
    }

    /// The parsed header facts (start must have run).
    #[must_use]
    pub fn header(&self) -> Option<format::AuHeader> {
        self.header
    }

    /// The info field's byte length (`data_offset` − 24 — the bytes
    /// skipped positionally; they are never read).
    #[must_use]
    pub fn info_field_bytes(&self) -> Option<u32> {
        self.header.map(|header| header.data_offset - 24)
    }

    /// Total bytes skipped by bounded recovery so far (the
    /// `Recovered` events' sum).
    #[must_use]
    pub fn damage_total(&self) -> u64 {
        self.damage.total
    }

    /// The payload bytes resident in the packet pool (the D-1
    /// observable — bounded by `2 × MAX_PACKET_BYTES`).
    #[must_use]
    pub fn pool_bytes(&self) -> usize {
        self.pool.pool_bytes()
    }

    /// The effective sample-frame count of the sound extent.
    #[must_use]
    pub fn frames(&self) -> Option<u64> {
        let region = self.sound?;
        let header = self.header?;
        let frame = u64::from(header.frame_size());
        Some((region.effective_end.saturating_sub(region.data_start)) / frame)
    }

    /// Record a fatal error: sticky + returned.
    fn fail(&mut self, err: EngineError) -> EngineError {
        self.sticky = Some(StickyShape::of(&err));
        err
    }

    /// Queue the damage log's events for `next_event` to surface.
    fn surface_damage(&mut self) {
        for (skipped, reason) in std::mem::take(&mut self.damage.events) {
            self.pending
                .push_back(DemuxEvent::Recovered { skipped, reason });
        }
    }

    /// Hand a walk event to the caller, damage-record-first (the AVI
    /// `emit` contract).
    fn emit(&mut self, event: DemuxEvent) -> Option<DemuxEvent> {
        if self.pending.is_empty() {
            return Some(event);
        }
        self.pending.push_back(event);
        self.pending.pop_front()
    }

    /// The full header parse (the body of the trait's `start`).
    fn parse_container(&mut self) -> Result<Vec<Track>, EngineError> {
        // The fixed header. A recognized-magic cut inside the head is
        // truncation; anything else never promised AU.
        let head = self.reader.read_prefix_at(format::HEADER_BYTES, 0)?;
        let recognized_magic = head.starts_with(&format::MAGIC);
        if head.len() < format::HEADER_BYTES {
            if recognized_magic {
                return Err(error::truncated(
                    format::HEADER_BYTES as u64,
                    head.len() as u64,
                ));
            }
            return Err(error::not_au(&head));
        }
        let header = format::parse_header(&head, 0)?;

        // The info field (bytes 24..data_offset) is advisory display
        // text — skipped positionally, never read (zero bytes touched:
        // only the sound region is ever read past this point).

        // The sound extent: declared ∩ stream, with the unknown
        // sentinels resolving to the stream length.
        let data_start = u64::from(header.data_offset);
        let unknown = header.data_size == 0 || header.data_size == format::SIZE_SENTINEL;
        let declared_end = if unknown {
            self.reader.length()
        } else {
            data_start.saturating_add(u64::from(header.data_size))
        };
        let effective_end = declared_end.min(self.reader.length());
        let frame = u64::from(header.frame_size());
        let frames = effective_end.saturating_sub(data_start) / frame;

        if declared_end > effective_end {
            // The declared size extends past the stream: the bytes are
            // authority — the whole-frame prefix delivers, the
            // shortfall is damage, and the walk fails typed at its
            // end (`ssnd-extends-past-stream`'s AU twin).
            self.damage
                .note(declared_end - effective_end, "data-extends-past-stream");
        }

        if frames == 0 {
            if declared_end > self.reader.length() {
                return Err(error::truncated(declared_end, self.reader.length()));
            }
            return Err(error::no_data());
        }

        let codec =
            CodecDescriptor::new(header.codec.descriptor()).map_err(|_| error::bad_header(16))?;
        let base = TimeBase::new(1, header.sample_rate).map_err(|_| error::bad_header(16))?;
        let track = Track {
            id: TrackId::new(0),
            stream: StreamId::new(0),
            kind: MediaKind::Audio,
            language: None,
            codec,
            title: None,
            flags: TrackFlags::NONE,
            timing: TrackTiming {
                span: TimeSpan {
                    start: Stamp::Present(Timestamp::new(0, base)),
                    end: Stamp::Present(Timestamp::new(frames.min(i64::MAX as u64) as i64, base)),
                },
                base,
                gaps: Vec::new(),
            },
        };
        self.header = Some(header);
        self.sound = Some(SoundRegion {
            data_start,
            declared_end,
            effective_end,
        });
        self.walk = data_start;
        Ok(vec![track])
    }

    /// The PCM packetizer core (the `next_event` body): one
    /// whole-sample-frame packet per call, ≤ [`MAX_PACKET_BYTES`].
    fn step(&mut self) -> Result<Option<DemuxEvent>, EngineError> {
        let Some(region) = self.sound else {
            return Err(self.fail(error::no_data()));
        };
        let Some(header) = self.header else {
            return Err(self.fail(error::not_started()));
        };
        let frame = u64::from(header.frame_size());
        // Structurally unreachable: the header parse enforces rate ≥ 1.
        let base = TimeBase::new(1, header.sample_rate).map_err(|_| error::bad_header(16))?;

        if self.walk >= region.effective_end {
            if region.effective_end < region.declared_end {
                return Err(self.fail(error::truncated(region.declared_end, region.effective_end)));
            }
            self.eos = true;
            return Ok(None);
        }

        let available = region.effective_end - self.walk;
        let whole_bytes = (available / frame) * frame;
        if whole_bytes == 0 {
            self.damage.note(available, "data-not-frame-aligned");
            self.surface_damage();
            self.walk = region.effective_end;
            return Ok(None);
        }
        let want_frames = (whole_bytes / frame).min(MAX_PACKET_BYTES / frame);
        let want_bytes = (want_frames * frame) as usize;
        let read_from = self.walk;
        let payload = self.pool.fill(want_bytes, |out| {
            self.reader.read_prefix_into(out, read_from)
        });
        let payload = match payload {
            Ok(payload) => payload,
            Err(err) => return Err(self.fail(err)),
        };
        let delivered = payload.len() as u64;
        if delivered < want_bytes as u64 {
            let whole = (delivered / frame) * frame;
            self.damage
                .note(want_bytes as u64 - whole, "payload-read-short");
            self.surface_damage();
            if whole > 0 {
                self.walk += whole;
                self.frames_emitted += whole / frame;
            } else {
                self.walk = region.effective_end;
            }
            return Ok(None);
        }
        self.walk += want_bytes as u64;
        let pts_ticks = self.frames_emitted.min(i64::MAX as u64) as i64;
        let pts = Stamp::Present(Timestamp::new(pts_ticks, base));
        let duration = match Timestamp::new(want_frames as i64, base).as_nanos() {
            Ok(Nanoseconds(nanos)) => Some(Duration::Known(Nanoseconds(nanos))),
            Err(_) => {
                self.damage.note(0, "packet-duration-unrepresentable");
                self.surface_damage();
                None
            }
        };
        self.frames_emitted += want_frames;
        let packet = Packet {
            track: TrackId::new(0),
            pts,
            dts: pts,
            duration,
            data: payload,
            keyframe: true,
            discontinuity: false,
            generation: GenerationId::FIRST,
        };
        Ok(self.emit(DemuxEvent::Packet(packet)))
    }

    /// The shared seek computation (the AIFF twin): validation + the
    /// sample-frame landing, never committing.
    fn locate(&self, target: TimeSpan) -> Result<(u64, u64), EngineError> {
        if !self.started {
            return Err(error::not_started());
        }
        if let Some(sticky) = &self.sticky {
            return Err(sticky.mint());
        }
        let Some(header) = self.header else {
            return Err(error::not_started());
        };
        let Some(region) = self.sound else {
            return Err(error::seek_out_of_range());
        };
        let base = TimeBase::new(1, header.sample_rate).map_err(|_| error::bad_header(16))?;
        let target_ts = target
            .start
            .timestamp()
            .map_err(|_| error::seek_out_of_range())?;
        if target_ts.ticks < 0 {
            return Err(error::seek_out_of_range());
        }
        let converted = target_ts
            .convert(&base)
            .map_err(|_| error::seek_out_of_range())?;
        let frame = u64::from(header.frame_size());
        let total_frames = region.effective_end.saturating_sub(region.data_start) / frame;
        // A target past the stream's end is the typed refusal (the
        // AVI seek contract — the house precedent); landing exactly
        // at the end is legal (the next event is EOS).
        if total_frames > 0 && converted.ticks > total_frames as i64 {
            return Err(error::seek_out_of_range());
        }
        let land = (converted.ticks as u64).min(total_frames);
        Ok((land, region.data_start + land * frame))
    }

    /// The reported landing span.
    fn landing_span(&self, frame: u64) -> Result<TimeSpan, EngineError> {
        let Some(header) = self.header else {
            return Err(error::not_started());
        };
        let base = TimeBase::new(1, header.sample_rate).map_err(|_| error::bad_header(16))?;
        let end = self.frames().map_or(Stamp::Missing, |frames| {
            Stamp::Present(Timestamp::new(frames.min(i64::MAX as u64) as i64, base))
        });
        Ok(TimeSpan {
            start: Stamp::Present(Timestamp::new(frame.min(i64::MAX as u64) as i64, base)),
            end,
        })
    }
}

impl Demuxer for AuDemuxer {
    fn start(&mut self) -> Result<Vec<Track>, EngineError> {
        if let Some(tracks) = &self.tracks {
            return Ok(tracks.clone());
        }
        if let Some(shape) = &self.sticky {
            return Err(shape.mint());
        }
        match self.parse_container() {
            Ok(tracks) => {
                self.started = true;
                self.tracks = Some(tracks.clone());
                self.surface_damage();
                Ok(tracks)
            }
            Err(err) => {
                self.sticky = Some(StickyShape::of(&err));
                Err(err)
            }
        }
    }

    fn next_event(&mut self) -> Result<DemuxEvent, EngineError> {
        if let Some(shape) = &self.sticky {
            return Err(shape.mint());
        }
        if !self.started {
            return Err(self.fail(error::not_started()));
        }
        if let Some(event) = self.pending.pop_front() {
            return Ok(event);
        }
        if self.eos {
            return Ok(DemuxEvent::EndOfStream);
        }
        match self.step() {
            Ok(Some(event)) => Ok(event),
            Ok(None) => {
                if let Some(event) = self.pending.pop_front() {
                    return Ok(event);
                }
                Ok(DemuxEvent::EndOfStream)
            }
            Err(err) => Err(err),
        }
    }

    fn seek(&mut self, target: TimeSpan) -> Result<TimeSpan, EngineError> {
        let (frame, _byte) = self.locate(target)?;
        self.landing_span(frame)
    }

    fn seekability(&self) -> SeekSupport {
        if !self.started || self.sticky.is_some() || self.sound.is_none() || self.header.is_none() {
            return SeekSupport::None;
        }
        SeekSupport::Fast { indexed: false }
    }

    fn reanchor(&mut self, target: TimeSpan) -> Result<TimeSpan, EngineError> {
        let (frame, byte) = self.locate(target)?;
        self.walk = byte;
        self.frames_emitted = frame;
        self.pending.clear();
        self.eos = false;
        self.landing_span(frame)
    }
}
