//! The AU container host (card 5.A2, REALITY-RESCORE row 011
//! `container-au` — FX15-A02; the registry's wired Sun/NeXT family,
//! the AIFF twin's 5.A2 sibling): construct the demuxer, run the host
//! pre-pass `start()`, harvest the header facts into
//! [`TrackFact`]s, clamp `--start-time` against the declared
//! sample-frame span, validate it through the demuxer's pure `seek`
//! query (Fast, non-indexed — the data-extent arithmetic), wrap in
//! the shared [`SelectDemuxer`](crate::demux_host::SelectDemuxer).
//!
//! The harvest's decoder-config truth (the doc §4.3.3 seeding rule;
//! the demuxer's own accessors are the only source — no local copy
//! of the encoding tables):
//!
//! * **Every encoding the demuxer exposes is a PCM descriptor**:
//!   linear 16/24/32-bit (`pcm_s16be`/`s24be`/`s32be`) and IEEE float
//!   32/64-bit (`pcm_f32be`/`f64be`) — the big-endian widths the PCM
//!   decode arms serve. The facts pair `channels + rate` is the whole
//!   decoder-config truth for every one of them — the provider's
//!   `with_format` seam, exactly the WAV/AIFF PCM precedent; no
//!   `extra_data` is harvested.
//! * **Everything else refuses before the harvest exists**: the
//!   header parse itself rejects mu-law (Sun encoding 1), 8-bit
//!   linear (2 — signed, no `pcm_s8` registry descriptor) and every
//!   other encoding outside that vocabulary with the typed
//!   `demux.au.unsupported-encoding`, and truncated/malformed
//!   structure with its own typed codes — the container host
//!   surfaces the demuxer's refusal; nothing is guessed and no lane
//!   is silently dropped.

use commands::CommandError;
use demux::au::AuDemuxer;
use media_types::Track;
use media_types::time::{Stamp, TimeSpan, Timestamp};
use plugin_api::{Demuxer, SourceStream};

use crate::demux_host::{
    MediaFacts, OpenOptions, OpenedMedia, SelectDemuxer, TrackFact, wire_error,
};

/// Open a Sun/NeXT AU source (the doc §4.2 per-container shape): the
/// probe already named `au`; this constructs the demuxer, runs the
/// host pre-pass `start()`, harvests the header facts, clamps
/// `--start-time` against the declared duration and wraps the demuxer
/// in the skip/selection wrapper.
///
/// # Errors
/// Typed [`CommandError`]s (stage `demux`): header parse failures,
/// unsupported encodings, seek-range violations.
pub(crate) fn open(
    stream: Box<dyn SourceStream>,
    opts: &OpenOptions,
) -> Result<OpenedMedia, CommandError> {
    // 1. Demuxer + the host pre-pass (track list + header facts).
    let mut demuxer = AuDemuxer::new(stream).map_err(|err| wire_error(&err))?;
    let tracks = demuxer.start().map_err(|err| wire_error(&err))?;
    let facts = harvest_facts(&demuxer, &tracks);
    let duration_us = facts.duration_us().unwrap_or(i64::MAX / 4);
    // 2. Clamp the start position (doc 05 §2.4: clamping is truth).
    let start_us = opts.start_time_us.unwrap_or(0).clamp(0, duration_us);
    let mut skip_until_ns = None;
    if start_us > 0 {
        // The pure seek query validates the target against the sound
        // extent before the session exists (the target is
        // nanosecond-based — the engine clock's base).
        let target = TimeSpan {
            start: Stamp::Present(Timestamp::new(
                start_us.saturating_mul(1000),
                media_clock::NANO_BASE,
            )),
            end: Stamp::Missing,
        };
        demuxer.seek(target).map_err(|err| wire_error(&err))?;
        skip_until_ns = Some(start_us.saturating_mul(1000));
    }
    let wrapper = SelectDemuxer::new(
        demuxer,
        skip_until_ns,
        facts
            .facts
            .iter()
            .map(|fact| (fact.id, fact.base))
            .collect(),
        opts.no_video,
        opts.no_audio,
    );
    Ok(OpenedMedia {
        demuxer: Box::new(wrapper),
        facts,
        start_position_ns: start_us.saturating_mul(1000),
        uri: opts.uri.clone(),
    })
}

/// Harvest the track facts from a started AU demuxer: exactly one
/// audio track whose header is the whole decoder-config truth — and
/// since every encoding in the demuxer's vocabulary is a `pcm_`
/// descriptor, that truth is the channels/rate pair (see the module
/// docs; the unsupported encodings never reach here — `start`
/// refuses them typed).
fn harvest_facts(demuxer: &AuDemuxer, tracks: &[Track]) -> MediaFacts {
    let header = demuxer.header();
    let mut facts = Vec::with_capacity(tracks.len());
    for track in tracks {
        // The pair the provider's `with_format` seam consumes; the
        // codec descriptor is the demuxer's own track vocabulary
        // (`pcm_s16be`, `pcm_f32be`, …).
        let pcm = header.map(|header| (header.channels, header.sample_rate));
        let span_end_ticks = track.timing.span.end.timestamp().ok().map(|ts| ts.ticks);
        facts.push(TrackFact {
            id: track.id,
            kind: track.kind,
            codec: track.codec.as_str().to_string(),
            base: track.timing.base,
            span_end_ticks,
            pcm,
            extra_data: None,
            frame_ns: None,
            dimensions: None,
        });
    }
    MediaFacts {
        tracks: tracks.to_vec(),
        facts,
        container: "au".to_string(),
        chapters: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demux_host::open_source;
    use crate::pipeline_host::HostDecoderProvider;
    use codec_api::{DecoderConfig, FrameSink, ThreadBudget};
    use commands::catalog::types::SourceSpec;
    use media_types::{EngineError, Frame, GenerationId, MediaKind};
    use playback_engine::DecoderProvider;
    use plugin_api::DemuxEvent;
    use testkit::Must;

    /// Write crafted bytes to a temp file (the aiff.rs unit-test
    /// pattern — the AU family has no committed fixture lane).
    fn scratch(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(name); // lumen-allow-literal: cfg(test) scratch filename — test-only, never a shipped surface
        std::fs::write(&path, bytes).must();
        path
    }

    /// A crafted served AU: 1 channel, 8 kHz, s16be, `frames` whole
    /// sample frames.
    fn crafted_pcm_au(frames: u32) -> Vec<u8> {
        (*demux::au::test_support::minimal_au(
            1,
            8_000,
            demux::au::format::ENC_LINEAR16,
            &vec![0x5Au8; frames as usize * 2],
        ))
        .to_vec()
    }

    /// Open a source through the REAL CLI open path (canonicalize →
    /// access → probe → this container host).
    fn open(path: std::path::PathBuf, start_us: Option<i64>) -> crate::demux_host::OpenedMedia {
        match open_source(&SourceSpec::File { path }, start_us, false, false) {
            Ok(opened) => opened,
            Err(err) => unreachable!("{err}"),
        }
    }

    /// Decode every packet of an opened media through the REAL
    /// decoder provider (the pcm-pair seeding path) and return the
    /// emitted sample-frame count.
    fn decode_frames(opened: &mut crate::demux_host::OpenedMedia) -> Result<u64, EngineError> {
        let facts = std::sync::Arc::new(opened.facts.clone());
        let provider = HostDecoderProvider::new(std::sync::Arc::clone(&facts));
        let track = facts.tracks[0].clone();
        let config = DecoderConfig::new(
            track.codec.clone(),
            GenerationId::FIRST,
            ThreadBudget::default(),
            None,
            None,
        );
        let mut decoder = provider
            .decoder_for(&track, &config)
            .unwrap_or_else(|err| unreachable!("decoder_for: {err}"));
        let mut sink = CountingSink(0);
        loop {
            match opened.demuxer.next_event() {
                Ok(DemuxEvent::Packet(packet)) => {
                    let _ = decoder.decode(packet, &mut sink)?;
                }
                Ok(DemuxEvent::Recovered { .. }) | Ok(DemuxEvent::Discontinuity) => {}
                Ok(DemuxEvent::EndOfStream) => break,
                Err(err) => unreachable!("demux: {err}"),
            }
        }
        let _ = decoder.flush(&mut sink)?;
        Ok(sink.0)
    }

    /// The audio sink: counts decoded **sample frames** (the aiff.rs
    /// twin).
    struct CountingSink(u64);
    impl FrameSink for CountingSink {
        fn accept(&mut self, frame: Frame) -> Result<(), EngineError> {
            if let Frame::Audio(audio) = frame
                && let Some(frames) = audio.format.frames_in(audio.samples.len())
            {
                self.0 += frames;
            }
            Ok(())
        }
    }

    /// The crafted served AU opens end-to-end with the recorded
    /// facts: one audio track, the `pcm_s16be` descriptor, the
    /// channels/rate pair, no extra_data (PCM's truth is the pair),
    /// and the declared sample-frame extent.
    #[test]
    fn crafted_au_opens_with_expected_facts() {
        let path = scratch("lumen-cli-au-crafted.au", &crafted_pcm_au(800));
        let opened = open(path.clone(), None);
        std::fs::remove_file(&path).ok();
        assert_eq!(opened.facts.container, "au");
        assert_eq!(opened.facts.tracks.len(), 1);
        let fact = &opened.facts.facts[0];
        assert_eq!(fact.kind, MediaKind::Audio);
        assert_eq!(fact.codec, "pcm_s16be");
        assert_eq!(fact.pcm, Some((1, 8_000)));
        assert!(fact.extra_data.is_none(), "PCM carries no blob");
        let span_end = opened.facts.tracks[0].timing.span.end.timestamp();
        assert!(
            span_end.as_ref().is_ok_and(|ts| ts.ticks == 800),
            "declared extent: {span_end:?}"
        );
        assert_eq!(opened.start_position_ns, 0);
    }

    /// Every served encoding opens AND decodes through the real open
    /// path + decoder provider — the emitted sample frames equal the
    /// crafted extent (the demux+decode arithmetic, no ffmpeg lane
    /// exists for this family — the crafted vectors are the
    /// differential).
    #[test]
    fn served_encoding_flavors_open_and_decode() {
        for (code, codec) in [
            (demux::au::format::ENC_LINEAR16, "pcm_s16be"),
            (demux::au::format::ENC_LINEAR24, "pcm_s24be"),
            (demux::au::format::ENC_LINEAR32, "pcm_s32be"),
            (demux::au::format::ENC_FLOAT32, "pcm_f32be"),
            (demux::au::format::ENC_FLOAT64, "pcm_f64be"),
        ] {
            let width = match code {
                demux::au::format::ENC_LINEAR16 => 2usize,
                demux::au::format::ENC_LINEAR24 => 3,
                demux::au::format::ENC_LINEAR32 => 4,
                demux::au::format::ENC_FLOAT32 => 4,
                demux::au::format::ENC_FLOAT64 => 8,
                _ => 2,
            };
            let bytes =
                (*demux::au::test_support::minimal_au(1, 48_000, code, &vec![0x5Au8; width * 50]))
                    .to_vec();
            let path = scratch("lumen-cli-au-vocab.au", &bytes);
            let mut opened = open(path.clone(), None);
            std::fs::remove_file(&path).ok();
            assert_eq!(opened.facts.container, "au", "{codec}");
            assert_eq!(opened.facts.tracks.len(), 1, "{codec}");
            let fact = &opened.facts.facts[0];
            assert_eq!(fact.codec, codec, "{codec}");
            assert_eq!(fact.pcm, Some((1, 48_000)), "{codec}");
            let frames =
                decode_frames(&mut opened).unwrap_or_else(|err| unreachable!("{codec}: {err}"));
            assert_eq!(frames, 50, "{codec}: decoded frames");
        }
    }

    /// A mu-law AU (Sun encoding 1 — the family's most common
    /// encoding in the wild, no decoder arm in this engine) refuses
    /// honestly at the demux stage: the probe still names `au` (the
    /// magic intact), the container host's `start()` pre-pass is the
    /// typed `demux.au.unsupported-encoding` refusal. The same typed
    /// refusal answers the 8-bit-linear and unknown encodings.
    #[test]
    fn unsupported_encodings_refuse_typed() {
        for (code, name) in [
            (demux::au::format::ENC_MULAW, "mulaw"),
            (demux::au::format::ENC_LINEAR8, "linear8"),
            (23u32, "g723"),
        ] {
            let bytes = (*demux::au::test_support::minimal_au(1, 8_000, code, &[0u8; 4])).to_vec();
            let path = scratch(&format!("lumen-cli-au-refusal-{name}.au"), &bytes);
            let err =
                match open_source(&SourceSpec::File { path: path.clone() }, None, false, false) {
                    Ok(_) => unreachable!("{name} must refuse"),
                    Err(err) => err,
                };
            std::fs::remove_file(&path).ok();
            assert_eq!(err.stage, commands::Stage::Demux, "{name}: {err}");
            assert_eq!(
                err.details.get("code").map(String::as_str),
                Some("demux.au.unsupported-encoding"),
                "{name}: {err}"
            );
        }
    }

    /// A magic-intact AU cut inside the fixed header refuses honestly
    /// at the demux stage with the demuxer's own typed truncation
    /// code.
    #[test]
    fn truncated_au_refuses_at_the_demux_stage() {
        let bytes = crafted_pcm_au(800)[..20].to_vec();
        let path = scratch("lumen-cli-au-truncated.au", &bytes);
        let err = match open_source(&SourceSpec::File { path: path.clone() }, None, false, false) {
            Ok(_) => unreachable!("a truncated head must refuse"),
            Err(err) => err,
        };
        std::fs::remove_file(&path).ok();
        assert_eq!(err.stage, commands::Stage::Demux, "{err}");
        assert_eq!(
            err.details.get("code").map(String::as_str),
            Some("demux.au.truncated"),
            "{err}"
        );
    }

    /// `--start-time` clamps to the declared duration and the seek
    /// query validates the target (the demuxer's Fast seek): a
    /// target past the end admits no packet; an in-media target
    /// lands every surviving packet at/after it.
    #[test]
    fn start_time_clamps_and_skips() {
        // 800 frames @ 8 kHz = 100 ms.
        let path = scratch("lumen-cli-au-seek.au", &crafted_pcm_au(800));
        let mut past = open(path.clone(), Some(i64::MAX / 8));
        assert!(past.start_position_ns > 0, "clamped to the span, not zero");
        let _ = past.demuxer.start().unwrap_or_else(|e| unreachable!("{e}"));
        let mut packets = 0u32;
        loop {
            match past.demuxer.next_event() {
                Ok(DemuxEvent::Packet(packet)) => {
                    packets += 1;
                    if let Stamp::Present(pts) = packet.pts {
                        let ns = pts
                            .convert(&media_clock::NANO_BASE)
                            .unwrap_or_else(|e| unreachable!("{e:?}"));
                        assert!(
                            ns.ticks >= past.start_position_ns,
                            "packet before the clamped start survived: {}",
                            ns.ticks
                        );
                    }
                }
                Ok(DemuxEvent::EndOfStream) => break,
                Ok(_) => {}
                Err(err) => unreachable!("{err}"),
            }
        }
        assert_eq!(packets, 0, "the whole media predates the clamped end");

        // An in-media target: every surviving packet lands at/after it.
        let mut mid = open(path, Some(50_000));
        assert_eq!(mid.start_position_ns, 50_000_000);
        let _ = mid.demuxer.start().unwrap_or_else(|e| unreachable!("{e}"));
        loop {
            match mid.demuxer.next_event() {
                Ok(DemuxEvent::Packet(packet)) => {
                    if let Stamp::Present(pts) = packet.pts {
                        let ns = pts
                            .convert(&media_clock::NANO_BASE)
                            .unwrap_or_else(|e| unreachable!("{e:?}"));
                        assert!(ns.ticks >= 50_000_000, "early packet: {}", ns.ticks);
                    }
                }
                Ok(DemuxEvent::EndOfStream) => break,
                Ok(_) => {}
                Err(err) => unreachable!("{err}"),
            }
        }
    }
}
