//! FX10-R4's regression: the seek pre-roll hold (M10) must never
//! starve the OTHER limb's pre-roll through the demux walk's single
//! FIFO `pending` slot.
//!
//! The stall class (FX10-R4a's diagnosis): on a two-limb media whose
//! audio limb's hold fills before the video limb delivers its first
//! post-seek frame, `decode_step`'s hold-full break parked the audio
//! queue forever; the demux walk then parked its single `pending`
//! packet on the full audio queue and never advanced again — so the
//! video limb never received its post-reanchor packets, the demuxer
//! never reached end-of-stream, `can_never_deliver`'s eof term never
//! latched, `seek_preroll` stayed `NotReady`, and the seek terminal
//! never fired (the verb's bounded wait expired). Single-limb sessions
//! cannot reproduce it — no sibling queue to starve.
//!
//! What is proven here, on the real session path
//! ([`Engine::poll`] with a seekable scripted demuxer and scripted
//! decoders): on the slow-prime fixture (audio immediate, video
//! swallowing far more post-seek packets than the parked walk can ever
//! deliver), the seek terminal (`Seeked`) ARRIVES within a bounded
//! poll budget; the audio frames decoded past the hold's cap while
//! the walk is parked on the audio queue are dropped and COUNTED
//! (`preroll_frames_discarded` — observable, never silent), never
//! presented against the frozen clock (the M10 invariant holds), and
//! the session runs on to `Ended` from the landing.

use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use codec_api::{DecodeOutcome, Decoder, DecoderConfig, FrameSink};
use commands::envelope::{Generation, RequestId};
use media_clock::MonotonicSource;
use media_types::error::ErrorKind;
use media_types::frame::{AudioLayout, SampleFormat};
use media_types::packet::SharedBytes;
use media_types::{
    AudioFormat, Duration, EngineError, Frame, GenerationId, MediaKind, Nanoseconds, Packet,
    PipelineStage, SourceUri, Stamp, TimeBase, TimeSpan, Timestamp, Track, TrackFlags, TrackId,
    TrackTiming,
};
use packet_queue::QueueLimits;
use playback_engine::{
    DecoderProvider, Engine, EngineEvent, EngineEventKind, EngineOutput, FrameConsumer, QueuePlan,
    SeekTarget, SessionConfig, SessionHandle, SessionState, TickBudget,
};
use plugin_api::{DemuxEvent, Demuxer, SeekSupport};
use testkit::Must;

/// Milliseconds, in nanoseconds (the engine's interchange unit).
const MS: i64 = 1_000_000;

// ---------------------------------------------------------------------------
// Fakes (the seek_flow.rs conventions, trimmed to this fixture)
// ---------------------------------------------------------------------------

/// Shared virtual monotonic time (doc 03 §8: no sleeps). It never
/// advances unless a test says so, so clock-position assertions are
/// deterministic.
struct SharedNow(AtomicU64);

impl MonotonicSource for SharedNow {
    fn now_ns(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// The collecting sink: every frame the engine delivered, with its
/// track, in delivery order.
#[derive(Default)]
struct Collector {
    frames: Mutex<Vec<(TrackId, Frame)>>,
}

impl FrameConsumer for Collector {
    fn accept(&self, frame: Frame, track: TrackId) -> Result<(), EngineError> {
        self.frames
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push((track, frame));
        Ok(())
    }
}

/// The scripted media: the full packet list in demux order plus the
/// cursor. Packets are all keyframes (the MJPEG-in-AVI shape).
struct Media {
    packets: Vec<Packet>,
    cursor: usize,
}

fn lock_media(media: &Arc<Mutex<Media>>) -> std::sync::MutexGuard<'_, Media> {
    media
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The seekable scripted demux stage (seek_flow.rs's `SeekDemuxer`):
/// emits the media in order, then end-of-stream; `reanchor` is
/// compute-then-commit (D4) over the packet list.
struct SeekDemuxer {
    tracks: Vec<Track>,
    media: Arc<Mutex<Media>>,
}

impl Demuxer for SeekDemuxer {
    fn start(&mut self) -> Result<Vec<Track>, EngineError> {
        Ok(self.tracks.clone())
    }

    fn next_event(&mut self) -> Result<DemuxEvent, EngineError> {
        let mut media = lock_media(&self.media);
        if let Some(packet) = media.packets.get(media.cursor) {
            let packet = packet.clone();
            media.cursor += 1;
            return Ok(DemuxEvent::Packet(packet));
        }
        Ok(DemuxEvent::EndOfStream)
    }

    fn seek(&mut self, _target: TimeSpan) -> Result<TimeSpan, EngineError> {
        // The pure query is not the engine's seek path (doc 03 §6
        // step 4 goes through `reanchor`); the honest refusal.
        Err(EngineError::new(
            PipelineStage::Demux,
            ErrorKind::Unsupported { format: None },
            media_types::error::ErrorContext::new("demux.seek.not-the-reanchor-path"),
        ))
    }

    fn seekability(&self) -> SeekSupport {
        SeekSupport::Fast { indexed: true }
    }

    fn reanchor(&mut self, target: TimeSpan) -> Result<TimeSpan, EngineError> {
        let mut media = lock_media(&self.media);
        let Some(target_ns) = stamp_ns(&target.start) else {
            return Err(EngineError::new(
                PipelineStage::Demux,
                ErrorKind::Corrupt {
                    detail: media_types::error::CorruptDetail::InvalidStructure { offset: None },
                },
                media_types::error::ErrorContext::new("demux.reanchor.target-missing"),
            ));
        };
        // The keyframe-safe position ≤ target (all packets are
        // keyframes in this fake): the last packet at or before it.
        let landing = media
            .packets
            .iter()
            .rposition(|packet| stamp_ns(&packet.pts) <= Some(target_ns))
            .unwrap_or(0);
        media.cursor = landing;
        let start = media
            .packets
            .get(landing)
            .map_or(Stamp::Missing, |packet| packet.pts);
        Ok(TimeSpan {
            start,
            end: Stamp::Missing,
        })
    }
}

/// A present stamp's nanoseconds.
fn stamp_ns(stamp: &Stamp) -> Option<i64> {
    let timestamp = stamp.timestamp().ok()?;
    match timestamp.as_nanos() {
        Ok(Nanoseconds(ns)) => Some(i64::try_from(ns).unwrap_or(i64::MAX)),
        Err(_) => None,
    }
}

/// The scripted decode stage: one frame out per packet (the frame
/// carries the packet's own pts and generation — the honest shape).
struct FakeDecoder {
    generation: GenerationId,
}

impl Decoder for FakeDecoder {
    fn configure(&mut self, config: &DecoderConfig) -> Result<(), EngineError> {
        self.generation = config.generation;
        Ok(())
    }

    fn decode(
        &mut self,
        packet: Packet,
        out: &mut dyn FrameSink,
    ) -> Result<DecodeOutcome, EngineError> {
        if packet.is_stale(self.generation) {
            return Ok(DecodeOutcome::NeedMoreInput);
        }
        out.accept(audio_frame(packet.pts, packet.generation))?;
        Ok(DecodeOutcome::Emitted { frames: 1 })
    }

    fn flush(&mut self, _out: &mut dyn FrameSink) -> Result<DecodeOutcome, EngineError> {
        Ok(DecodeOutcome::Drained)
    }
}

/// The slow-prime decode stage (seek_flow.rs's `DelayedDecoder`):
/// swallows its first `after` packets before emitting — the video
/// limb that cannot deliver until well past the parked walk's reach.
struct DelayedDecoder {
    generation: GenerationId,
    seen: u32,
    after: u32,
}

impl Decoder for DelayedDecoder {
    fn configure(&mut self, config: &DecoderConfig) -> Result<(), EngineError> {
        self.generation = config.generation;
        self.seen = 0;
        Ok(())
    }

    fn decode(
        &mut self,
        packet: Packet,
        out: &mut dyn FrameSink,
    ) -> Result<DecodeOutcome, EngineError> {
        if packet.is_stale(self.generation) {
            return Ok(DecodeOutcome::NeedMoreInput);
        }
        self.seen = self.seen.saturating_add(1);
        if self.seen <= self.after {
            return Ok(DecodeOutcome::NeedMoreInput);
        }
        out.accept(audio_frame(packet.pts, packet.generation))?;
        Ok(DecodeOutcome::Emitted { frames: 1 })
    }

    fn flush(&mut self, _out: &mut dyn FrameSink) -> Result<DecodeOutcome, EngineError> {
        Ok(DecodeOutcome::Drained)
    }
}

/// The decoder seam: hands every track the scripted decoder the test
/// chose (per track — the mixed-limb fixture needs one limb delayed
/// and the other immediate to keep a seek's pre-roll open across
/// ticks).
#[derive(Clone, Copy)]
enum ProviderKind {
    Immediate,
    /// The slow-prime [`DelayedDecoder`].
    Delayed {
        after: u32,
    },
}

struct FakeProvider {
    kinds: Vec<ProviderKind>,
}

impl DecoderProvider for FakeProvider {
    fn decoder_for(
        &self,
        track: &Track,
        config: &DecoderConfig,
    ) -> Result<Box<dyn Decoder>, EngineError> {
        let kind = self
            .kinds
            .get((track.id.handle() as usize).saturating_sub(1))
            .copied()
            .unwrap_or(ProviderKind::Immediate);
        Ok(match kind {
            ProviderKind::Immediate => Box::new(FakeDecoder {
                generation: config.generation,
            }),
            ProviderKind::Delayed { after } => Box::new(DelayedDecoder {
                generation: config.generation,
                seen: 0,
                after,
            }),
        })
    }
}

// ---------------------------------------------------------------------------
// Builders
// ---------------------------------------------------------------------------

fn base() -> TimeBase {
    TimeBase::new(1, 1_000_000).must()
}

fn at_millis(ms: i64) -> Stamp {
    Stamp::Present(Timestamp::new(ms * 1_000, base()))
}

/// A track whose declared extent ends at `end_ms` milliseconds.
fn track(id: u32, kind: MediaKind, end_ms: i64) -> Track {
    Track {
        id: TrackId::new(id),
        stream: media_types::StreamId::new(id),
        kind,
        language: None,
        codec: media_types::ids::CodecDescriptor::new("fake-pcm").must(),
        title: None,
        flags: TrackFlags::NONE,
        timing: TrackTiming {
            span: TimeSpan {
                start: at_millis(0),
                end: at_millis(end_ms),
            },
            base: base(),
            gaps: Vec::new(),
        },
    }
}

fn packet(track: TrackId, pts_ms: i64) -> Packet {
    Packet {
        track,
        pts: at_millis(pts_ms),
        dts: Stamp::Missing,
        duration: Some(Duration::Known(Nanoseconds(1_000_000))),
        data: SharedBytes::from_static(&[7u8; 64]),
        keyframe: true,
        discontinuity: false,
        generation: GenerationId::FIRST,
    }
}

fn audio_frame(pts: Stamp, generation: GenerationId) -> Frame {
    Frame::Audio(media_types::frame::AudioFrame {
        format: AudioFormat {
            sample: SampleFormat::S16,
            channels: 2,
            layout: AudioLayout::Interleaved,
            rate: 48_000,
        },
        samples: SharedBytes::from_static(&[0u8; 4]),
        pts,
        duration: None,
        generation,
    })
}

/// Small deterministic queue caps (the seek_flow.rs numbers): 16
/// packets per queue, high watermark at 12 resident.
fn tiny_queues() -> QueuePlan {
    let limits = QueueLimits {
        max_packets: NonZeroUsize::new(16).must(),
        max_bytes: NonZeroUsize::new(1 << 20).must(),
        max_duration: Nanoseconds(1_000_000_000),
    };
    QueuePlan::new(limits, limits)
}

/// The seek_flow.rs tick budget — the geometry that grows the stall:
/// the pre-roll hold's cap is `packets_per_limb` (4), so the audio
/// limb's hold FILLS on the second post-seek slice, while 12 demux
/// events per tick can drive the audio queue to its 16-packet cap and
/// park the walk's single `pending` slot on it.
fn tiny_budget() -> TickBudget {
    TickBudget {
        demux_events: 12,
        packets_per_limb: 4,
        flush_calls_per_limb: 8,
    }
}

/// Everything this test needs to drive a session.
struct Fixture {
    engine: Engine,
    handle: SessionHandle,
    collector: Arc<Collector>,
    clock: Arc<media_clock::MediaClock>,
}

/// The FX10-R4 starvation fixture (M10 × the walk's single `pending`
/// slot): video (id 1) delivers only after its `after`-th post-seek
/// packet, audio (id 2) immediately — with the tiny budget the audio
/// hold (cap = packets_per_limb = 4) fills long before the video
/// limb's first frame, and the audio queue then parks the walk. Both
/// limbs are wired: the pre-roll must observe BOTH before the
/// terminal may fire.
fn open_starved_video(count_each: u64, after: u32) -> Fixture {
    // Video at even ms, audio at odd ms, in presentation order.
    let mut packets = Vec::new();
    for step in 0..count_each {
        packets.push(packet(TrackId::new(1), step as i64 * 2));
        packets.push(packet(TrackId::new(2), step as i64 * 2 + 1));
    }
    let tracks = vec![
        track(1, MediaKind::Video, count_each as i64 * 2),
        track(2, MediaKind::Audio, count_each as i64 * 2),
    ];
    let media = Arc::new(Mutex::new(Media { packets, cursor: 0 }));
    let collector = Arc::new(Collector::default());
    let clock = Arc::new(
        media_clock::MediaClock::system_monotonic(
            Arc::new(SharedNow(AtomicU64::new(0))),
            Timestamp::new(0, base()),
            media_types::Rate::ONE,
        )
        .must(),
    );
    let provider = FakeProvider {
        kinds: vec![ProviderKind::Delayed { after }, ProviderKind::Immediate],
    };
    let mut config = SessionConfig::new(
        SourceUri::parse("file:///tmp/lumen-fx10-r4-fake.media").must(),
        Box::new(SeekDemuxer {
            tracks,
            media: Arc::clone(&media),
        }),
        Arc::new(provider),
        Arc::clone(&collector) as Arc<dyn FrameConsumer>,
        clock.clone(),
    );
    config.queues = tiny_queues();
    config.budget = tiny_budget();
    // Card 3.B4: a frozen virtual throttle keeps every emission
    // window deterministic.
    config.throttle = playback_engine::EventPolicy {
        tick: playback_engine::TimeTickPolicy::default_policy(),
        throttle: Arc::new(SharedNow(AtomicU64::new(0))),
    };
    let mut engine = Engine::new();
    let handle = engine.open(config).must();
    Fixture {
        engine,
        handle,
        collector,
        clock,
    }
}

// ---------------------------------------------------------------------------
// Drivers and oracles
// ---------------------------------------------------------------------------

/// Drive polls until `predicate` holds on the engine state, or fail
/// loudly after `limit` polls (a hang is a failed test — doc 03
/// §4.6(f)). **Always polls at least once** (a command submitted
/// right before the call needs its poll to apply).
fn poll_until(
    fixture: &mut Fixture,
    predicate: impl Fn(SessionState) -> bool,
    limit: usize,
    context: &str,
) {
    fixture.engine.poll();
    for _ in 1..limit {
        if predicate(fixture.engine.state()) {
            return;
        }
        fixture.engine.poll();
    }
    assert!(
        predicate(fixture.engine.state()),
        "{context}: state is {} after {limit} polls",
        fixture.engine.state()
    );
}

fn take_events(fixture: &mut Fixture) -> Vec<EngineOutput> {
    fixture.engine.take_outputs()
}

fn frames_of(collector: &Collector) -> usize {
    collector
        .frames
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .len()
}

/// Every `Seeked` event in the output stream with its generation.
fn seeked_terms(outputs: &[EngineOutput]) -> Vec<(Generation, i64, i64)> {
    outputs
        .iter()
        .filter_map(|output| match output {
            EngineOutput::Event(EngineEvent {
                generation,
                kind: EngineEventKind::Seeked { requested, actual },
                ..
            }) => Some((*generation, *requested, *actual)),
            _ => None,
        })
        .collect()
}

/// Every `SeekFailed` event in the output stream.
fn seek_failed_count(outputs: &[EngineOutput]) -> usize {
    outputs
        .iter()
        .filter(|output| {
            matches!(
                output,
                EngineOutput::Event(EngineEvent {
                    kind: EngineEventKind::SeekFailed { .. },
                    ..
                })
            )
        })
        .count()
}

/// THE regression (FX10-R4): a seek on a two-limb media whose audio
/// hold fills before the video limb's first post-seek frame MUST
/// still emit its `Seeked` terminal — the full audio hold pops and
/// counts the overflow (bounded loss, observable) instead of parking
/// the audio queue, the walk keeps feeding the video limb, and the
/// terminal arrives inside the bounded poll budget.
#[test]
fn fx10_r4_two_limb_seek_completes_when_the_audio_hold_fills_first() {
    // The starvation geometry: audio decodes immediately (its hold
    // of 4 fills on the second post-seek slice); video swallows its
    // first 40 post-seek packets — far more than the parked walk can
    // ever deliver pre-fix (the walk freezes after ~24). The audio
    // queue fills to its 16-packet cap and parks the demux walk's
    // single `pending` slot on it; the video packets ride behind the
    // parked audio packet in the interleaved order.
    let mut fixture = open_starved_video(200, 40);
    poll_until(&mut fixture, |s| s == SessionState::Playing, 20, "priming");
    let frames_before = frames_of(&fixture.collector);
    assert!(frames_before > 0, "the audio limb delivered pre-seek");

    fixture
        .handle
        .seek(
            RequestId(60),
            SeekTarget::Absolute {
                position_ns: 100 * MS,
            },
        )
        .must();

    // The bounded wait (the verb's own expiry, made loud): poll
    // through the pre-roll until the terminal arrives — and between
    // accept and terminal the collector must not grow by a single
    // frame (the M10 invariant: the discarded overflow frames are
    // pre-roll of a pending seek, never live presentations), with
    // zero fabricated failures.
    let mut terminal = None;
    for _ in 0..60 {
        fixture.engine.poll();
        let outputs = take_events(&mut fixture);
        assert_eq!(
            seek_failed_count(&outputs),
            0,
            "no fabricated failures: {outputs:?}"
        );
        if let Some(term) = seeked_terms(&outputs).first().copied() {
            terminal = Some(term);
            break;
        }
        assert_eq!(
            frames_of(&fixture.collector),
            frames_before,
            "zero presentations between seek-accept and seek-terminal"
        );
    }
    let term = match terminal {
        Some(term) => term,
        None => unreachable!(
            "the two-limb pre-roll never completed: the full audio hold \
             starved the video limb behind the walk's parked packet"
        ),
    };
    // One terminal for the seek's own generation: requested 100 ms,
    // actual = the first AUDIO frame's own timestamp (101 ms — the
    // odd-ms interleave), the step-6 landing truth.
    assert_eq!(term, (Generation(1), 100 * MS, 101 * MS));
    // The clock re-anchored on that first audio frame's truth.
    let anchor = fixture.clock.anchor();
    assert_eq!(anchor.media.ticks, 101 * MS);

    // The bounded loss is OBSERVABLE, never silent: the audio frames
    // decoded past the hold's cap while the walk was parked on the
    // audio queue are counted in the engine's pre-roll discard
    // totals (surfaced at the terminal).
    let stats = fixture.engine.stats();
    assert!(
        stats.preroll_frames_discarded > 0,
        "the cap overflow must be counted: {stats:?}"
    );

    // And the session runs on to the end from the landing — the
    // release presents the held frames and playback continues.
    poll_until(&mut fixture, |s| s == SessionState::Ended, 400, "drain");
    assert!(
        frames_of(&fixture.collector) > frames_before,
        "playback continues past the release"
    );
    // Exactly one terminal, ever: the drain adds no second one.
    assert!(
        seeked_terms(&take_events(&mut fixture)).is_empty(),
        "no second terminal for the completed generation"
    );
}
