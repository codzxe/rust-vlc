//! The ASF container host (FX14-A01, REALITY-RESCORE row 007
//! `container-asf` — the registry's `asf` arm): construct the demux
//! crate's real, tested ASF demuxer, run the host pre-pass `start()`,
//! harvest the Stream Properties facts, clamp `--start-time` against
//! the walk's own seek truth and wrap in the shared
//! [`SelectDemuxer`](crate::demux_host::SelectDemuxer).
//!
//! The harvest's decoder-config truth per payload family (the
//! open-path doc's §4.3.3 one-time seeding rule; the demuxer's own
//! accessors are the only source — no local copy of the tag tables):
//!
//! * **PCM** (`pcm_s16le`/`s24le`/`s32le`/`u8`/`f32le`/`f64le`):
//!   the `pcm_fact` pair (channels + rate) — the provider's
//!   `with_format` seam, exactly the AVI `strf` and WAV `fmt`
//!   precedents. No blob: the pair is PCM's whole truth.
//! * **ADPCM** (`adpcm_ms`, `adpcm_ima_wav`): the verbatim
//!   type-specific data (the WAVEFORMATEX body) as `extra_data` —
//!   the blob `AdpcmDecoder::configure` parses, the same lane the
//!   WAV host seeds.
//! * **WMA** (`wmav1`/`wmav2`/`wmapro`/`wmalossless`): the same
//!   verbatim TSD blob rides along for the future codec — the
//!   engine's `cli.codec_unavailable` refusal is the honest today.
//! * **Video** (`mjpeg` decodes today; `wmv1`/`wmv2`/`wmv3`/
//!   `msmpeg4v3`/`vc1` refuse typed downstream): `dimensions` from
//!   the BITMAPINFOHEADER; no `extra_data` — MJPEG is self-describing
//!   per frame and no landed video decoder consumes an ASF extradata
//!   blob.
//!
//! Timing honestly: ASF declares no frame rate and the demuxer's
//! track spans stay unknown until the packet stamps exist (the
//! ASF-a flagged decision — FPO durations are advisory), so `frame_ns`
//! and `span_end_ticks` stay `None`: the presentation scheduler's
//! default period applies and `media.get-info` answers the honest
//! unknown duration, never a fabricated one.

use commands::CommandError;
use demux::asf::AsfDemuxer;
use media_types::Track;
use media_types::ids::MediaKind;
use media_types::time::{Stamp, TimeSpan, Timestamp};
use plugin_api::{Demuxer, SourceStream};

use crate::demux_host::{
    MediaFacts, OpenOptions, OpenedMedia, SelectDemuxer, TrackFact, wire_error,
};

/// Open an ASF source (the open-path doc's §4.2 per-container shape):
/// the probe already named `asf`; this constructs the demuxer, runs
/// the host pre-pass `start()` (the CLI reads the track list and the
/// Stream Properties facts BEFORE the demuxer moves into the engine),
/// clamps `--start-time` and validates it through the demuxer's own
/// seek query (the Simple Index lane, or the bounded linear scan the
/// indexless audio family rides), then wraps the demuxer in the
/// skip/selection wrapper.
///
/// # Errors
/// Typed [`CommandError`]s (stage `demux`): the demuxer's own
/// `demux.asf.*` refusals (`not-asf`, `broadcast-unsupported`,
/// `no-streams`, `packet.variable-size-unsupported`, …) and
/// seek-range violations.
pub(crate) fn open(
    stream: Box<dyn SourceStream>,
    opts: &OpenOptions,
) -> Result<OpenedMedia, CommandError> {
    // 1. Demuxer + the host pre-pass (track list + SP facts).
    let mut demuxer = AsfDemuxer::new(stream).map_err(|err| wire_error(&err))?;
    let tracks = demuxer.start().map_err(|err| wire_error(&err))?;
    let facts = harvest_facts(&demuxer, &tracks);
    // ASF declares no track extents (the packet stamps are the only
    // timing truth), so the clamp bound is the unknown-duration
    // sentinel — the demuxer's own seek query stays the validator.
    let duration_us = facts.duration_us().unwrap_or(i64::MAX / 4);
    // 2. Clamp the start position (doc 05 §2.4: clamping is truth).
    let start_us = opts.start_time_us.unwrap_or(0).clamp(0, duration_us);
    let mut skip_until_ns = None;
    if start_us > 0 {
        // The pure seek query validates the target against the Simple
        // Index (or the bounded linear lane) before the session exists
        // — the target is nanosecond-based (the engine clock's base).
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

/// Harvest the per-track facts from a started ASF demuxer: each
/// track's Stream Properties record is the decoder-config truth (see
/// the module docs for the per-family seeding).
fn harvest_facts(demuxer: &AsfDemuxer, tracks: &[Track]) -> MediaFacts {
    let mut facts = Vec::with_capacity(tracks.len());
    for track in tracks {
        let record = demuxer.stream_record_for_track(track.id);
        // The registry descriptor the SP record minted — the
        // demuxer's own §4.5 map, never a local copy.
        let codec = record.map_or_else(
            || "unknown".to_string(),
            |record| record.codec.as_str().to_string(),
        );
        // The PCM lane's `with_format` pair — the demuxer's own
        // `pcm_fact` accessor (`None` for non-PCM tracks).
        let pcm = demuxer
            .pcm_fact(track.id)
            .map(|(channels, rate)| (u32::from(channels), rate));
        // The verbatim TSD blob for every non-PCM audio stream (the
        // ADPCM decoder's configure blob, the WMA future's cookie);
        // PCM's truth is the pair above, video's is in-frame.
        let extra_data = record.and_then(|record| {
            (record.kind == MediaKind::Audio && !record.codec.as_str().starts_with("pcm_"))
                .then(|| record.tsd_bytes.clone())
        });
        let dimensions = record
            .and_then(|record| record.video_info)
            .map(|video| (video.width, video.height));
        // ASF declares no frame rate (the module docs' honest note) —
        // `frame_ns` stays None and the scheduler's default period
        // applies; the span stays unknown until the packet stamps.
        let span_end_ticks = track.timing.span.end.timestamp().ok().map(|ts| ts.ticks);
        facts.push(TrackFact {
            id: track.id,
            kind: track.kind,
            codec,
            base: track.timing.base,
            span_end_ticks,
            pcm,
            extra_data,
            frame_ns: None,
            dimensions,
        });
    }
    MediaFacts {
        tracks: tracks.to_vec(),
        facts,
        container: "asf".to_string(),
        chapters: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demux_host::open_source;
    use commands::catalog::types::SourceSpec;
    use plugin_api::DemuxEvent;
    use testkit::Must;

    // ------------------------------------------------------------------
    // The crafted-bytes seam: the demux crate's own public
    // `test_support` builders (the in-crate ASF-b/c vector grammar —
    // the same builders the demuxer's own tests drive) plus a local
    // copy of the data-packet vector builder (the demux crate's
    // `data_packet`, non-exported — copied verbatim with its
    // lineage comment).
    // ------------------------------------------------------------------

    /// One synthesized payload spec (the ffmpeg-verified field set —
    /// `crates/demux/src/asf/tests.rs`'s `P`).
    struct P {
        stream: u16,
        keyframe: bool,
        mo: u8,
        offset: u32,
        replicated: Option<(u32, u32)>,
        data: Vec<u8>,
    }

    /// Encode one payload header + data (the `5d` property-flags form
    /// — the demux tests' `payload_bytes` verbatim).
    fn payload_bytes(p: &P) -> Vec<u8> {
        let mut b = Vec::new();
        b.push((if p.keyframe { 0x80 } else { 0x00 }) | u8::try_from(p.stream).unwrap_or(0x7F));
        b.push(p.mo);
        b.extend_from_slice(&p.offset.to_le_bytes());
        match p.replicated {
            Some((size, pts)) => {
                b.push(8);
                b.extend_from_slice(&size.to_le_bytes());
                b.extend_from_slice(&pts.to_le_bytes());
            }
            None => b.push(0),
        }
        b.extend_from_slice(&(p.data.len() as u16).to_le_bytes());
        b.extend_from_slice(&p.data);
        b
    }

    /// Build one fixed-size data packet (the demux tests' `data_packet`
    /// verbatim: audio-spread EC, flags 0x11, property flags 0x5d,
    /// padding patched to close the packet exactly).
    fn data_packet(send_ms: u32, duration_ms: u16, payloads: &[P], total: usize) -> Vec<u8> {
        let mut b = Vec::with_capacity(total);
        b.extend_from_slice(&[0x82, 0x00, 0x00]); // Error correction
        b.push(0x11); // Packet flags: type 01 + padding field present
        b.push(0x5d); // Property flags (the ffmpeg constant)
        b.extend_from_slice(&[0x00, 0x00]); // Padding length (patched)
        b.extend_from_slice(&send_ms.to_le_bytes());
        b.extend_from_slice(&duration_ms.to_le_bytes());
        b.push(0x80 | payloads.len() as u8); // Payload count (high bit)
        for p in payloads {
            b.extend_from_slice(&payload_bytes(p));
        }
        let padding = total - b.len();
        assert!(padding <= u16::MAX as usize, "packet overflow");
        b[5..7].copy_from_slice(&(padding as u16).to_le_bytes());
        b.extend(std::iter::repeat_n(0u8, padding));
        assert_eq!(b.len(), total);
        b
    }

    /// A completed-object payload spec (the demux tests' `object`).
    fn object(stream: u16, keyframe: bool, mo: u8, pts_ms: u32, data: &[u8]) -> P {
        P {
            stream,
            keyframe,
            mo,
            offset: 0,
            replicated: Some((data.len() as u32, pts_ms)),
            data: data.to_vec(),
        }
    }

    /// The crafted PCM lane: 8 kHz mono 16-bit, four 66-byte packets
    /// each carrying one completed 34-byte object (17 sample frames a
    /// packet — 68 sample frames total).
    fn crafted_pcm_asf() -> std::sync::Arc<[u8]> {
        let wfx = demux::asf::test_support::waveformatex(0x0001, 1, 8000, 2, 16);
        let packets: Vec<Vec<u8>> = (0..4u32)
            .map(|index| {
                data_packet(
                    index * 100,
                    100,
                    &[object(
                        1,
                        true,
                        (index as u8) + 1,
                        index * 100,
                        &[(index * 7 % 256) as u8; 34],
                    )],
                    66,
                )
            })
            .collect();
        demux::asf::test_support::asf_with_packets(&wfx, 0, 66, &packets, None)
    }

    /// A demux-crate committed fixture (sha256-pinned by the demux
    /// suite — cross-crate read-only, the registry_roundtrip.rs
    /// crate-relative convention).
    fn demux_fixture(name: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/demux/src/asf/fixtures")
            .join(name)
    }

    /// Open a source through the REAL CLI open path (canonicalize →
    /// access → probe → this container host).
    fn open(path: std::path::PathBuf, start_us: Option<i64>) -> crate::demux_host::OpenedMedia {
        match open_source(&SourceSpec::File { path }, start_us, false, false) {
            Ok(opened) => opened,
            Err(err) => unreachable!("{err}"),
        }
    }

    /// The crafted PCM file, written to a temp path (the wav.rs
    /// in-module convention).
    fn crafted_path() -> std::path::PathBuf {
        let path = std::env::temp_dir().join("lumen-cli-asf-crafted-pcm.wma"); // lumen-allow-literal: cfg(test) scratch filename — test-only, never a shipped surface
        std::fs::write(&path, crafted_pcm_asf()).must();
        path
    }

    /// The crafted PCM lane opens with the recorded facts: container
    /// `asf` (the probe's id, routed through the registry), one audio
    /// track, the demuxer's own `pcm_s16le` descriptor, the
    /// channels/rate pair, no blob (PCM's truth is the pair).
    #[test]
    fn crafted_pcm_file_opens_with_expected_facts() {
        let path = crafted_path();
        let opened = open(path, None);
        std::fs::remove_file(
            std::env::temp_dir().join("lumen-cli-asf-crafted-pcm.wma"), // lumen-allow-literal: cfg(test) scratch filename — test-only, never a shipped surface
        )
        .ok();
        assert_eq!(opened.facts.container, "asf");
        assert_eq!(opened.facts.tracks.len(), 1);
        let fact = &opened.facts.facts[0];
        assert_eq!(fact.kind, MediaKind::Audio);
        assert_eq!(fact.codec, "pcm_s16le");
        assert_eq!(fact.pcm, Some((1, 8000)));
        assert!(fact.extra_data.is_none(), "PCM carries no blob");
        assert!(fact.frame_ns.is_none(), "ASF declares no frame rate");
        assert!(
            fact.span_end_ticks.is_none(),
            "the span stays unknown until the stamps"
        );
        assert_eq!(opened.start_position_ns, 0);
    }

    /// The committed fixture family opens through the host with the
    /// recorded facts: the MJPEG video geometry (64×48 from the
    /// BITMAPINFOHEADER), the PCM pair, and the ADPCM TSD blob (the
    /// WAVEFORMATEX body — the decoder's configure seam).
    #[test]
    fn committed_fixtures_open_with_their_facts() {
        let mjpeg = open(demux_fixture("asf_mjpeg.asf"), None);
        assert_eq!(mjpeg.facts.container, "asf");
        assert_eq!(mjpeg.facts.tracks.len(), 1);
        let fact = &mjpeg.facts.facts[0];
        assert_eq!(fact.kind, MediaKind::Video);
        assert_eq!(fact.codec, "mjpeg");
        assert_eq!(fact.dimensions, Some((64, 48)));
        assert!(
            fact.extra_data.is_none(),
            "MJPEG is self-describing per frame"
        );

        let pcm = open(demux_fixture("asf_pcm_s16le.wma"), None);
        assert_eq!(pcm.facts.container, "asf");
        let fact = &pcm.facts.facts[0];
        assert_eq!(fact.codec, "pcm_s16le");
        assert_eq!(fact.pcm, Some((1, 8000)));

        let adpcm = open(demux_fixture("asf_adpcm_ms.wma"), None);
        assert_eq!(adpcm.facts.container, "asf");
        let fact = &adpcm.facts.facts[0];
        assert_eq!(fact.codec, "adpcm_ms");
        assert!(
            fact.pcm.is_none(),
            "ADPCM's truth is the blob, not the pair"
        );
        let extra = fact
            .extra_data
            .as_ref()
            .unwrap_or_else(|| unreachable!("the verbatim TSD rides extra_data"));
        assert_eq!(
            extra.len(),
            50,
            "18-byte WAVEFORMATEX + the 32-byte MS tail"
        );
        assert_eq!(&extra.as_slice()[..2], &0x0002u16.to_le_bytes());
    }

    /// A crafted `--start-time` open drives the demuxer's own bounded
    /// linear seek lane (the indexless audio family): the wrapper
    /// skips the early objects, the landing position is the target.
    #[test]
    fn start_time_rides_the_linear_seek_lane() {
        let path = crafted_path();
        let mut mid = open(path, Some(200_000));
        std::fs::remove_file(
            std::env::temp_dir().join("lumen-cli-asf-crafted-pcm.wma"), // lumen-allow-literal: cfg(test) scratch filename — test-only, never a shipped surface
        )
        .ok();
        // 200 ms: the first packet whose send time reaches it is #3
        // (send 200), so the walk resumes there — objects 3 and 4
        // survive the skip watermark, objects 1 and 2 are skipped.
        assert_eq!(mid.start_position_ns, 200_000_000);
        let _ = mid.demuxer.start().unwrap_or_else(|e| unreachable!("{e}"));
        let mut packets = 0u32;
        loop {
            match mid.demuxer.next_event() {
                Ok(DemuxEvent::Packet(packet)) => {
                    packets += 1;
                    if let Stamp::Present(pts) = packet.pts {
                        let ns = pts
                            .convert(&media_clock::NANO_BASE)
                            .unwrap_or_else(|e| unreachable!("{e:?}"));
                        assert!(
                            ns.ticks >= 200_000_000,
                            "packet before the skip watermark survived: {}",
                            ns.ticks
                        );
                    }
                }
                Ok(DemuxEvent::EndOfStream) => break,
                Ok(_) => {}
                Err(err) => unreachable!("{err}"),
            }
        }
        // Objects 3 and 4 (pts 200/300 ms) survive the 200 ms target;
        // objects 1 and 2 (0/100 ms) are skipped.
        assert_eq!(packets, 2);
    }

    /// Non-ASF bytes that still anchor the probe (the Header GUID
    /// intact, the object sizes broken) refuse honestly at the demux
    /// stage — the probe named the family, the container host's
    /// construction/start is the typed refusal (the wav.rs twin).
    #[test]
    fn broken_object_sizes_refuse_at_the_demux_stage() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&demux::asf::guid::HEADER.as_bytes());
        bytes.extend_from_slice(&[0u8; 14]);
        let path = std::env::temp_dir().join("lumen-cli-asf-broken.asf"); // lumen-allow-literal: cfg(test) scratch filename — test-only, never a shipped surface
        std::fs::write(&path, &bytes).must();
        let err = match open_source(&SourceSpec::File { path: path.clone() }, None, false, false) {
            Ok(_) => unreachable!("a broken object-size table must refuse"),
            Err(err) => err,
        };
        std::fs::remove_file(&path).ok();
        assert_eq!(err.stage, commands::Stage::Demux, "{err}");
        assert_eq!(
            err.details.get("code").map(String::as_str),
            Some("demux.asf.bad-object-size"),
            "{err}"
        );
    }
}
