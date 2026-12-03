//! FX10-R4c's regression: a track switch must not starve the
//! newly-selected limb behind the retired limb's own backpressure —
//! the demux walk passes the retired track's interleaved packets
//! (dropped and COUNTED), and the watched limb's decode slice (and
//! its end-of-stream drain) is never parked by the consumer's audio
//! backpressure.
//!
//! The stall class (the A05 shape, reproduced headless): on a
//! two-audio-track media whose first audio limb (A) has filled its
//! queue and parked the demux walk's single `pending` slot, a switch
//! A → B retires A and installs B's fresh limb; the consumer's audio
//! lane, however, still holds A's staged frames behind a park
//! threshold only the host's time advance can drain — so the ring
//! backpressure gate on B's decode slice (and, at end-of-stream, on
//! its `Drained` flush) starves B's first delivery forever: the
//! switch window never latches `saw(B)` (and `can_never_deliver`'s
//! `drained` term never latches), and the `tracks.changed` terminal
//! never fires. The deselected track's own packets being silently
//! dropped at the routing boundary was the sibling observability
//! gap: the walk passed them, but the bounded loss was uncounted.
//!
//! What is proven here, on the real session path ([`Engine::poll`]
//! with a scripted demuxer, scripted decoders, and a collector whose
//! `ready_for(Audio)` probe is parked for the switch window): the
//! audio A → B switch completes its `tracks.changed` terminal inside
//! a bounded poll budget even though the walk must pass A's
//! interleaved packets first — B's first frame delivers through the
//! parked consumer — and the bounded loss is OBSERVABLE
//! (`stale_frames_dropped` — the routing-boundary drop counter,
//! folded at the switch boundary, never silent). The symmetric
//! deselect (B → none) completes immediately, the walk passes the
//! deselected tracks' packets to end-of-stream (the demux cursor
//! reaches the media's end), and the session drains to `Ended`.

use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use codec_api::{DecodeOutcome, Decoder, DecoderConfig, FrameSink};
use commands::envelope::RequestId;
use media_clock::MonotonicSource;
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
    SessionConfig, SessionHandle, SessionState, TickBudget, TrackSelector,
};
use plugin_api::{DemuxEvent, Demuxer, SeekSupport};
use testkit::Must;

/// One interleave group: video, four A packets, one B packet — A runs
/// dense enough to fill its queue and park the walk well before the
/// media ends (the starvation geometry).
const GROUP: [u32; 6] = [1, 2, 2, 2, 2, 3];

// ---------------------------------------------------------------------------
// Fakes (the fx10_r4_preroll_hold_starvation.rs conventions, trimmed to
// this fixture)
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

/// The collecting sink with the switch starvation's one twist: the
/// audio lane's `ready_for` probe can be parked (the null device
/// ring's decode-park threshold, held by the RETIRED limb's staged
/// frames — the A05 shape). `accept` always succeeds: a parked ring
/// is a pacing fact, not a capacity one.
struct GatedCollector {
    frames: Mutex<Vec<(TrackId, Frame)>>,
    /// Whether the consumer's audio lane is ready for more frames.
    audio_ready: AtomicBool,
}

impl FrameConsumer for GatedCollector {
    fn accept(&self, frame: Frame, track: TrackId) -> Result<(), EngineError> {
        self.frames
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push((track, frame));
        Ok(())
    }

    fn ready_for(&self, kind: MediaKind) -> bool {
        match kind {
            MediaKind::Audio => self.audio_ready.load(Ordering::Relaxed),
            _ => true,
        }
    }
}

/// The scripted media: the full packet list in demux order plus the
/// cursor (the test's own observable of where the walk stands).
struct Media {
    packets: Vec<Packet>,
    cursor: usize,
}

fn lock_media(media: &Arc<Mutex<Media>>) -> std::sync::MutexGuard<'_, Media> {
    media
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The scripted demux stage: emits the media in order, then
/// end-of-stream. Not seekable (the switch flow never asks).
struct ScriptDemuxer {
    tracks: Vec<Track>,
    media: Arc<Mutex<Media>>,
}

impl Demuxer for ScriptDemuxer {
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
        Err(EngineError::new(
            PipelineStage::Demux,
            media_types::ErrorKind::Unsupported { format: None },
            media_types::error::ErrorContext::new("demux.seek.not-seekable"),
        ))
    }

    fn seekability(&self) -> SeekSupport {
        SeekSupport::None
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

/// The decoder seam: the scripted decoder for every track (the
/// starvation here is the walk and the consumer gate, never the
/// decoders' own latency).
struct FakeProvider;

impl DecoderProvider for FakeProvider {
    fn decoder_for(
        &self,
        _track: &Track,
        config: &DecoderConfig,
    ) -> Result<Box<dyn Decoder>, EngineError> {
        Ok(Box::new(FakeDecoder {
            generation: config.generation,
        }))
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
/// packets per queue, high watermark at 12 resident — A's dense
/// interleave fills its queue and parks the walk's single `pending`
/// slot on it a few ticks into the media.
fn tiny_queues() -> QueuePlan {
    let limits = QueueLimits {
        max_packets: NonZeroUsize::new(16).must(),
        max_bytes: NonZeroUsize::new(1 << 20).must(),
        max_duration: Nanoseconds(1_000_000_000),
    };
    QueuePlan::new(limits, limits)
}

/// The seek_flow.rs tick budget: 12 demux events per tick against 4
/// pops per limb — A (four of every six events) grows its queue
/// faster than its decode drains it, so the park forms mid-media.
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
    collector: Arc<GatedCollector>,
    media: Arc<Mutex<Media>>,
    packets: usize,
}

/// The FX10-R4c switch-starvation fixture: video (id 1) + two audio
/// limbs — A (id 2, the first audio in stream order, wired at open)
/// and B (id 3, deselected at open: its packets are dropped at the
/// routing boundary while the walk advances) — with A dense enough
/// to park the walk on its full queue well before the media ends.
fn open_switch_starved(groups: usize) -> Fixture {
    let mut packets = Vec::new();
    let mut pts_ms = 0;
    for _ in 0..groups {
        for &id in GROUP.iter() {
            packets.push(packet(TrackId::new(id), pts_ms));
            pts_ms += 1;
        }
    }
    let tracks = vec![
        track(1, MediaKind::Video, pts_ms as i64),
        track(2, MediaKind::Audio, pts_ms as i64),
        track(3, MediaKind::Audio, pts_ms as i64),
    ];
    let packets_count = packets.len();
    let media = Arc::new(Mutex::new(Media { packets, cursor: 0 }));
    let collector = Arc::new(GatedCollector {
        frames: Mutex::new(Vec::new()),
        audio_ready: AtomicBool::new(true),
    });
    let clock = Arc::new(
        media_clock::MediaClock::system_monotonic(
            Arc::new(SharedNow(AtomicU64::new(0))),
            Timestamp::new(0, base()),
            media_types::Rate::ONE,
        )
        .must(),
    );
    let mut config = SessionConfig::new(
        SourceUri::parse("file:///tmp/lumen-fx10-r4c-fake.media").must(),
        Box::new(ScriptDemuxer {
            tracks,
            media: Arc::clone(&media),
        }),
        Arc::new(FakeProvider),
        Arc::clone(&collector) as Arc<dyn FrameConsumer>,
        clock,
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
        media,
        packets: packets_count,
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

fn frames_of(collector: &GatedCollector) -> usize {
    collector
        .frames
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .len()
}

/// Frames the collector took for one track id (the per-limb delivery
/// oracle: the watched limb's own first deliveries).
fn frames_of_track(collector: &GatedCollector, track: TrackId) -> usize {
    collector
        .frames
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
        .filter(|(id, _)| *id == track)
        .count()
}

/// Every `tracks.changed` event of the audio kind in the output
/// stream, as the now-selected track ids.
fn audio_selection_terminals(outputs: &[EngineOutput]) -> Vec<Option<TrackId>> {
    outputs
        .iter()
        .filter_map(|output| match output {
            EngineOutput::Event(EngineEvent {
                kind:
                    EngineEventKind::TrackSelectionChanged {
                        track_kind: MediaKind::Audio,
                        selected,
                    },
                ..
            }) => Some(*selected),
            _ => None,
        })
        .collect()
}

/// THE regression (FX10-R4c): an audio switch A → B on a media whose
/// demux walk must pass A's interleaved packets to reach B's MUST
/// still emit its `tracks.changed` terminal inside a bounded poll
/// budget — the watched limb's decode slice is never parked by the
/// consumer's audio backpressure (the retired limb's staged frames),
/// and the routing boundary's bounded loss is counted and surfaced,
/// never silent. The symmetric deselect completes immediately and the
/// walk passes the deselected tracks' packets all the way to
/// end-of-stream.
#[test]
fn fx10_r4c_track_switch_completes_past_the_retired_limb_packets() {
    let mut fixture = open_switch_starved(50);
    poll_until(&mut fixture, |s| s == SessionState::Playing, 20, "priming");
    let park_position = lock_media(&fixture.media).cursor;
    assert!(
        park_position > 0 && park_position < fixture.packets,
        "the switch lands mid-walk: the demuxer stood at {park_position} of {} packets",
        fixture.packets
    );

    // The parked consumer ring (the retired limb's own delivery —
    // the A05 shape: only the host's time advance drains it, and the
    // switch's bounded wait never advances).
    fixture
        .collector
        .audio_ready
        .store(false, Ordering::Relaxed);

    // The audio switch: A → B, through the real class-A flow.
    fixture
        .handle
        .set_audio_track(RequestId(70), TrackSelector::Id { id: TrackId::new(3) })
        .must();

    // The bounded wait (the verb's own expiry, made loud): the
    // terminal must arrive even though the walk has to pass A's
    // interleaved packets first and the consumer's audio lane is
    // parked — B's first frame delivers through it, the watch latches,
    // and the switch window completes.
    let mut terminal = None;
    for _ in 0..60 {
        fixture.engine.poll();
        let outputs = take_events(&mut fixture);
        if let Some(term) = audio_selection_terminals(&outputs).first().copied() {
            terminal = Some(term);
            break;
        }
    }
    let selected = match terminal {
        Some(selected) => selected,
        None => unreachable!(
            "the audio switch never completed: the parked consumer ring starved \
             the watched limb's first delivery behind the retired limb's packets"
        ),
    };
    assert_eq!(
        selected,
        Some(TrackId::new(3)),
        "the terminal carries the B track"
    );

    // The bounded loss is OBSERVABLE, never silent: B's open-time
    // routing drops plus the retired limb's held pending packet are
    // counted and surfaced through the switch boundary's counter
    // (`stale_frames_dropped`) — pre-fix this was a silent drop and
    // the count read zero.
    let stats_after_switch = fixture.engine.stats();
    assert!(
        stats_after_switch.stale_frames_dropped > 0,
        "the routing-boundary drops must be counted: {stats_after_switch:?}"
    );

    // The demux walk moved past the retired track's interleaved
    // packets — B's first packet could only have arrived through
    // them (B's frames are now delivering).
    let now_position = lock_media(&fixture.media).cursor;
    assert!(
        now_position > park_position,
        "the walk advanced past the retired limb's packets ({park_position} → {now_position})"
    );
    assert!(
        frames_of_track(&fixture.collector, TrackId::new(3)) > 0,
        "the watched limb delivered its first frames through the parked consumer"
    );

    // The symmetric case (a switch TO none): the deselect completes
    // immediately — no watch to wait on — with its own terminal
    // carrying `None`.
    fixture
        .handle
        .set_audio_track(RequestId(71), TrackSelector::None)
        .must();
    let mut deselect = None;
    for _ in 0..60 {
        fixture.engine.poll();
        let outputs = take_events(&mut fixture);
        if let Some(term) = audio_selection_terminals(&outputs).first().copied() {
            deselect = Some(term);
            break;
        }
    }
    assert_eq!(
        deselect,
        Some(None),
        "the deselect's terminal carries no selected audio track"
    );

    // The device drains (the host's advance — the test's stand-in),
    // and the walk passes the two deselected tracks' remaining
    // packets all the way to end-of-stream: the demux cursor reaches
    // the media's end and the session drains to `Ended`.
    fixture.collector.audio_ready.store(true, Ordering::Relaxed);
    let frames_before_drain = frames_of(&fixture.collector);
    poll_until(&mut fixture, |s| s == SessionState::Ended, 400, "drain");
    assert_eq!(
        lock_media(&fixture.media).cursor,
        fixture.packets,
        "the walk reached end-of-stream past the deselected tracks' packets"
    );
    // The post-switch drops of the two deselected tracks folded at the
    // deselect's own boundary — the count grew, never vanished.
    assert!(
        fixture.engine.stats().stale_frames_dropped > stats_after_switch.stale_frames_dropped,
        "the deselected tracks' mid-walk drops are counted through the boundaries"
    );
    assert!(
        frames_of(&fixture.collector) > frames_before_drain,
        "the video limb kept playing through both switches"
    );
}
