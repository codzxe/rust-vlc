//! FX15-A01 — the raw-FLAC ES demuxer's regression suite (row 009
//! `container-flac-native`, the retired `open_flac` refusal's landing
//! card): crafted-header framing truth, the dead-zone regression, the
//! typed refusals, and the committed-fixture differential against the
//! codecs crate's recorded ffprobe reference
//! (`crates/codecs/tests/data/flac_bitexact_reference.txt` — frame
//! counts and per-frame first samples measured there with ffmpeg
//! 7.1.5 itself).
//!
//! **The dead-zone regression (the assignment's core lesson):** the
//! previous session's walk clipped its scan *reads* at the declared
//! STREAMINFO max-frame bound, so a frame whose next header sat at the
//! read edge was unparseable in-window and the frame was dropped as
//! phantom "damage" — reproduced with its own oracle
//! (`scripts/fx15_flac_rustwalk.py`) on the committed fixtures:
//! `flac_s16_stereo_44100` walks **4 of 5** frames (frame 3's size is
//! exactly the declared 1326-byte bound), `flac_s24_stereo_48000`
//! **4 of 5** (frame 2's size is exactly the declared 9025-byte
//! bound), `flac_s16_stereo_44100_seektable` **42 of 44**. The
//! re-landed scan reads to the stream end and carries every frame:
//! the counts below are the reference's own.

use std::sync::Arc;

use media_types::EngineError;
use media_types::time::Stamp;
use plugin_api::{DemuxEvent, Demuxer};
use testkit::Must;

use demux::avi::test_support::mem_stream;
use demux::es::flac::RawFlacDemuxer;

/// Boxed in-memory source (the crate's shared test seam, the
/// es/tests.rs convention).
fn mem(bytes: &[u8]) -> Box<dyn plugin_api::SourceStream> {
    let owned: Arc<[u8]> = Arc::from(bytes);
    match mem_stream(owned) {
        Ok(stream) => stream,
        Err(err) => unreachable!("mem stream never fails: {err:?}"),
    }
}

/// One drained walk: packets, event labels, terminal error (the
/// es/tests.rs shape).
fn drain(demux: &mut dyn Demuxer) -> Result<Walk, EngineError> {
    let tracks = demux.start()?;
    let mut packets = Vec::new();
    let mut events = Vec::new();
    let mut err = None;
    for track in &tracks {
        events.push(format!(
            "track:{}:{}",
            track.id.handle(),
            track.codec.as_str()
        ));
    }
    loop {
        match demux.next_event() {
            Ok(DemuxEvent::Packet(p)) => packets.push(p),
            Ok(DemuxEvent::EndOfStream) => break,
            Ok(DemuxEvent::Recovered { skipped, reason }) => {
                events.push(format!("recovered:{skipped}:{reason}"));
            }
            Ok(DemuxEvent::Discontinuity) => events.push("discontinuity".to_string()),
            Err(e) => {
                err = Some(e);
                break;
            }
        }
    }
    Ok((packets, events, err))
}

type Walk = (Vec<media_types::Packet>, Vec<String>, Option<EngineError>);

// ---------------------------------------------------------------------------
// The crafted-fixture builder: the frame-header grammar from the walk
// oracle (`scripts/fx15_flac_walk.py`), CRC-8-correct.
// ---------------------------------------------------------------------------

/// FLAC header CRC-8 (poly 0x07, init 0) — the demuxer's own
/// `crc8_flac` twin, hand-copied so the fixtures carry their own
/// independently computed checksums.
fn crc8(data: &[u8]) -> u8 {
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

/// One crafted frame: a header with the grammar's fixed half
/// (`bs_code`/`sr_code`/channel/bps codes, the blocking bit, the
/// UTF-8-coded number — one byte below 0x80, the two-byte form above)
/// plus `body` payload bytes (the subframes are decode payload, never
/// parsed by this demuxer).
fn frame(
    bs_code: u8,
    sr_code: u8,
    channel: u8,
    bps_code: u8,
    number: u64,
    variable: bool,
    body: &[u8],
) -> Vec<u8> {
    let mut head = vec![
        0xFF,
        0xF8 | u8::from(variable),
        (bs_code << 4) | sr_code,
        (channel << 4) | (bps_code << 1),
    ];
    if number < 0x80 {
        head.push(u8::try_from(number).unwrap_or(0x7F));
    } else {
        head.push(0xC0 | (number >> 6) as u8);
        head.push(0x80 | (number & 0x3F) as u8);
    }
    head.push(crc8(&head));
    let mut out = head;
    out.extend_from_slice(body);
    out
}

/// A 34-byte STREAMINFO body (spec §5.1 layout: block-size pair, the
/// frame-size pair, the packed rate/channels/bps/total field).
fn streaminfo(
    min_block: u16,
    max_block: u16,
    min_frame: u32,
    max_frame: u32,
    rate: u32,
    channels: u32,
    bps: u32,
    total: u64,
) -> Vec<u8> {
    let mut body = vec![0u8; 34];
    body[0..2].copy_from_slice(&min_block.to_be_bytes());
    body[2..4].copy_from_slice(&max_block.to_be_bytes());
    body[4..7].copy_from_slice(&min_frame.to_be_bytes()[1..4]);
    body[7..10].copy_from_slice(&max_frame.to_be_bytes()[1..4]);
    let packed: u64 = (u64::from(rate) << 44)
        | (u64::from(channels - 1) << 41)
        | (u64::from(bps - 1) << 36)
        | (total & 0x0000_000F_FFFF_FFFF);
    body[10..18].copy_from_slice(&packed.to_be_bytes());
    body
}

/// A crafted native-FLAC stream: the marker, one last-flagged
/// STREAMINFO block, then the frames concatenated.
fn flac_stream(streaminfo: &[u8], frames: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"fLaC");
    out.push(0x80); // last block + type 0 (STREAMINFO)
    out.extend_from_slice(&(streaminfo.len() as u32).to_be_bytes()[1..4]);
    out.extend_from_slice(streaminfo);
    for f in frames {
        out.extend_from_slice(f);
    }
    out
}

/// The canonical crafted lane: fixed 4608-sample blocks (code 5),
/// 48 kHz (code 10) stereo 16-bit, ordinals 0..2, 100-byte bodies.
fn crafted_three_frames() -> Vec<u8> {
    let si = streaminfo(4608, 4608, 96, 106, 48_000, 2, 16, 3 * 4608);
    let frames: Vec<Vec<u8>> = (0..3u64)
        .map(|number| frame(5, 10, 1, 0, number, false, &[0x5Au8; 100]))
        .collect();
    flac_stream(&si, &frames)
}

#[test]
fn fx15_a01_flac_walks_frames_with_exact_boundaries() {
    let bytes = crafted_three_frames();
    let mut demux = RawFlacDemuxer::new(mem(&bytes)).unwrap_or_else(|e| unreachable!("{e:?}"));
    let (packets, events, err) = drain(&mut demux).unwrap_or_else(|e| unreachable!("{e:?}"));
    assert!(err.is_none(), "{err:?}");
    assert_eq!(events.len(), 1, "one audio track: {events:?}");
    assert_eq!(events[0], "track:0:flac");
    assert_eq!(packets.len(), 3);
    for (i, p) in packets.iter().enumerate() {
        // Header: 4 fixed + 1 number byte + 1 CRC-8; body: 100.
        assert_eq!(p.data.len(), 106, "frame {i}'s exact boundary");
        let Stamp::Present(pts) = p.pts else {
            unreachable!("flac pts are present")
        };
        assert_eq!(
            pts.ticks,
            (i as i64) * 4608,
            "frame {i}: ordinal {i} x the stream's fixed 4608 block"
        );
        assert_eq!(
            p.duration,
            Some(media_types::time::Duration::Known(
                media_types::time::Nanoseconds(96_000_000)
            )),
            "frame {i}: 4608 samples at 48 kHz"
        );
        assert!(p.keyframe, "FLAC frames decode independently");
    }
    let total: usize = packets.iter().map(|p| p.data.len()).sum();
    assert_eq!(total + 42, bytes.len(), "contiguous coverage of the frames");
    assert_eq!(demux.frames_demuxed(), 3);
    assert_eq!(demux.metadata_skipped(), 42, "marker 4 + block 38");
    assert_eq!(demux.damage_total(), 0);
    let facts = demux
        .facts()
        .unwrap_or_else(|| unreachable!("start pinned it"));
    assert_eq!(facts.sample_rate, 48_000);
    assert_eq!(facts.channels, 2);
    assert_eq!(facts.total_samples, Some(3 * 4608));
    let body = demux
        .streaminfo_body()
        .unwrap_or_else(|| unreachable!("the blob is the decode gate"));
    assert_eq!(body.len(), 34);
}

#[test]
fn fx15_a01_frame_at_the_declared_bound_is_carried_not_dropped() {
    // (a) THE dead-zone shape, measured on the committed
    // flac_s16_stereo_44100.flac: a frame whose size is EXACTLY the
    // declared max-frame bound (its next header sits at the bound
    // edge). The previous session's walk clipped the scan read at the
    // bound, could not parse the edge-straddling header, and dropped
    // the frame as phantom damage — this stream pins the carry.
    let si = streaminfo(4608, 4608, 96, 106, 48_000, 2, 16, 3 * 4608);
    let frames: Vec<Vec<u8>> = (0..3u64)
        .map(|number| frame(5, 10, 1, 0, number, false, &[0x5Au8; 100]))
        .collect();
    let bytes = flac_stream(&si, &frames);
    let mut demux = RawFlacDemuxer::new(mem(&bytes)).unwrap_or_else(|e| unreachable!("{e:?}"));
    let (packets, _, err) = drain(&mut demux).unwrap_or_else(|e| unreachable!("{e:?}"));
    assert!(err.is_none(), "{err:?}");
    assert_eq!(packets.len(), 3, "every frame carried — none dropped");
    let total: usize = packets.iter().map(|p| p.data.len()).sum();
    assert_eq!(total + 42, bytes.len(), "contiguous coverage");

    // (b) The over-bound shape: the declared bound (50) is smaller
    // than every real frame (106) — the bound is advisory metadata
    // and never gates the walk (the module docs' honest rule).
    let si = streaminfo(4608, 4608, 10, 50, 48_000, 2, 16, 3 * 4608);
    let bytes = flac_stream(&si, &frames);
    let mut demux = RawFlacDemuxer::new(mem(&bytes)).unwrap_or_else(|e| unreachable!("{e:?}"));
    let (packets, _, err) = drain(&mut demux).unwrap_or_else(|e| unreachable!("{e:?}"));
    assert!(err.is_none(), "{err:?}");
    assert_eq!(packets.len(), 3, "the lying bound costs nothing");
    assert_eq!(demux.damage_total(), 0, "no phantom damage was logged");
}

#[test]
fn fx15_a01_committed_fixtures_match_the_ffprobe_reference() {
    // (file, frames, total, rate, channels) from
    // crates/codecs/tests/data/flac_bitexact_reference.txt (the
    // codecs crate's ffmpeg-measured oracle) — the counts are the rows
    // the previous session's clipped walk could not reach (4/5, 4/5,
    // 42/44 on three of these four files — the doc header's
    // reproduction with its own walk oracle).
    for (name, frames, total, rate, channels) in [
        (
            "flac_s16_stereo_44100.flac",
            5u64,
            22_050u64,
            44_100u32,
            2u32,
        ),
        ("flac_mono_s16_44100.flac", 3, 11_025, 44_100, 1),
        ("flac_s24_stereo_48000.flac", 5, 19_200, 48_000, 2),
        (
            "flac_s16_stereo_44100_seektable.flac",
            44,
            198_450,
            44_100,
            2,
        ),
    ] {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/codecs/tests/fixtures")
            .join(name);
        let bytes = std::fs::read(&path).must();
        let mut demux = RawFlacDemuxer::new(mem(&bytes)).unwrap_or_else(|e| unreachable!("{e:?}"));
        let (packets, _, err) = drain(&mut demux).unwrap_or_else(|e| unreachable!("{e:?}"));
        assert!(err.is_none(), "{name}: {err:?}");
        assert_eq!(
            packets.len() as u64,
            frames,
            "{name}: the reference's frame count"
        );
        // Fixed-blocksize streams (min == max in every fixture): the
        // first sample is ordinal x 4608 — the reference's recorded
        // first_samples lists are exactly this arithmetic, tail frame
        // included.
        for (i, p) in packets.iter().enumerate() {
            let Stamp::Present(pts) = p.pts else {
                unreachable!("{name}: flac pts are present");
            };
            assert_eq!(
                pts.ticks,
                (i as i64) * 4608,
                "{name}: frame {i}'s first sample"
            );
        }
        // Contiguous coverage: every frame byte + the metadata head.
        let total_bytes: u64 = packets.iter().map(|p| p.data.len() as u64).sum();
        assert_eq!(
            total_bytes + demux.metadata_skipped(),
            bytes.len() as u64,
            "{name}: whole-file coverage, nothing dropped"
        );
        assert_eq!(demux.frames_demuxed(), frames, "{name}");
        assert_eq!(demux.damage_total(), 0, "{name}: a clean walk");
        let facts = demux.facts().unwrap_or_else(|| unreachable!("{name}"));
        assert_eq!(facts.sample_rate, rate, "{name}");
        assert_eq!(facts.channels, channels, "{name}");
        assert_eq!(facts.total_samples, Some(total), "{name}");
        assert_eq!(
            demux.streaminfo_body().map(<[u8]>::len),
            Some(34),
            "{name}: the decode-gate blob"
        );
        // The track's declared extent is the reference's total.
        let track = demux.start().must().remove(0);
        let span_end = match track.timing.span.end {
            Stamp::Present(ts) => ts.ticks,
            Stamp::Missing => unreachable!("{name}: the declared extent"),
        };
        assert_eq!(span_end, total as i64, "{name}");
    }
}

#[test]
fn fx15_a01_variable_blocking_pts_are_sample_numbers() {
    let si = streaminfo(4608, 4608, 6, 26, 44_100, 1, 16, 0);
    // The numbers ride the two-byte UTF-8 form (777, 999 < 4096):
    // variable blocking codes the FIRST SAMPLE directly.
    let frames = vec![
        frame(5, 9, 0, 0, 777, true, &[0x11u8; 20]),
        frame(5, 9, 0, 0, 999, true, &[0x22u8; 20]),
    ];
    let bytes = flac_stream(&si, &frames);
    let mut demux = RawFlacDemuxer::new(mem(&bytes)).unwrap_or_else(|e| unreachable!("{e:?}"));
    let (packets, _, err) = drain(&mut demux).unwrap_or_else(|e| unreachable!("{e:?}"));
    assert!(err.is_none(), "{err:?}");
    assert_eq!(packets.len(), 2);
    for (i, p) in packets.iter().enumerate() {
        let Stamp::Present(pts) = p.pts else {
            unreachable!("variable pts are present");
        };
        assert_eq!(
            pts.ticks,
            [777, 999][i],
            "frame {i}: the coded sample number itself"
        );
    }
}

#[test]
fn fx15_a01_midstream_garbage_is_absorbed_by_the_frame_extent() {
    // The framing truth the module docs state: FLAC frames carry NO
    // size field, so the demuxer's only extent signal is the next
    // TRUE header's start — bytes between frames are undetectable
    // without decoding. They ride INSIDE the preceding frame's packet
    // (the CRC-16 mismatch surfaces as the decoder's own typed error,
    // never a demuxer-side phantom "recovered" event). The walk
    // oracle's own grammar carries this posture: garbage between
    // frames does not break the frame walk.
    let si = streaminfo(4608, 4608, 6, 30, 48_000, 2, 16, 2 * 4608);
    let head_len = {
        // The frame builder's own header length (code-5/code-10 coded
        // numbers + the CRC-8 tail) — measured from the builder, not
        // guessed: re-build one frame and take its length minus body.
        let f = frame(5, 10, 1, 0, 0, false, &[0u8; 0]);
        f.len()
    };
    let mut bytes = flac_stream(&si, &[frame(5, 10, 1, 0, 0, false, &[0x5Au8; 24])]);
    bytes.extend_from_slice(&[0xEE; 7]); // garbage between frames
    bytes.extend_from_slice(&frame(5, 10, 1, 0, 1, false, &[0x5Au8; 24]));
    let mut demux = RawFlacDemuxer::new(mem(&bytes)).unwrap_or_else(|e| unreachable!("{e:?}"));
    let (packets, events, err) = drain(&mut demux).unwrap_or_else(|e| unreachable!("{e:?}"));
    assert!(err.is_none(), "{err:?}");
    assert_eq!(packets.len(), 2);
    // Packet 1: the frame PLUS the absorbed garbage (its extent runs
    // to the next TRUE header — the format's only boundary signal).
    assert_eq!(
        packets[0].data.len(),
        head_len + 24 + 7,
        "the inter-frame garbage rides the preceding extent"
    );
    // Packet 2: clean to EOF.
    assert_eq!(packets[1].data.len(), head_len + 24);
    // No phantom recovery: nothing demuxer-detectable happened.
    assert!(
        events.iter().all(|e| !e.starts_with("recovered")),
        "{events:?}"
    );
    assert_eq!(demux.damage_total(), 0);
}

#[test]
fn fx15_a01_bare_frame_stream_walks_without_the_container() {
    // No fLaC marker: the bare form — the open scan finds the first
    // frame, the track's rate is the first header's coded value, and
    // the STREAMINFO surfaces honestly do not exist.
    let frames = vec![
        frame(5, 9, 1, 2, 0, false, &[0x33u8; 40]),
        frame(5, 9, 1, 2, 1, false, &[0x44u8; 40]),
    ];
    let mut bytes = Vec::new();
    for f in &frames {
        bytes.extend_from_slice(f);
    }
    let mut demux = RawFlacDemuxer::new(mem(&bytes)).unwrap_or_else(|e| unreachable!("{e:?}"));
    let (packets, events, err) = drain(&mut demux).unwrap_or_else(|e| unreachable!("{e:?}"));
    assert!(err.is_none(), "{err:?}");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0], "track:0:flac");
    assert_eq!(packets.len(), 2);
    let total: usize = packets.iter().map(|p| p.data.len()).sum();
    assert_eq!(total, bytes.len(), "coverage from byte 0");
    assert!(demux.facts().is_none(), "no metadata chain exists");
    assert!(demux.streaminfo_body().is_none(), "no blob to harvest");
    assert_eq!(demux.metadata_skipped(), 0);

    // The bare form's honest refusal: a first frame that defers its
    // rate to STREAMINFO (rate code 0) — nothing names the rate.
    let bytes = frame(5, 0, 1, 0, 0, false, &[0x33u8; 40]);
    let mut demux = RawFlacDemuxer::new(mem(&bytes)).unwrap_or_else(|e| unreachable!("{e:?}"));
    let err = demux
        .start()
        .err()
        .unwrap_or_else(|| unreachable!("the deferred rate must refuse"));
    assert_eq!(err.context.code, "demux.es.flac.no-rate");
}

#[test]
fn fx15_a01_metadata_lies_are_typed_refusals() {
    let good = streaminfo(4608, 4608, 6, 30, 48_000, 2, 16, 4608);
    // (a) The STREAMINFO body truncated past end-of-stream: the file
    // is 4 (marker) + 4 (block header) + 34 (body) + 36 (frame);
    // truncating to 30 bytes cuts inside the body.
    let mut bytes = flac_stream(&good, &[frame(5, 10, 1, 0, 0, false, &[0x5Au8; 30])]);
    bytes.truncate(30);
    let mut demux = RawFlacDemuxer::new(mem(&bytes)).unwrap_or_else(|e| unreachable!("{e:?}"));
    let err = demux
        .start()
        .err()
        .unwrap_or_else(|| unreachable!("the truncated body must refuse"));
    assert_eq!(err.context.code, "demux.es.truncated");
    assert!(matches!(
        err.kind,
        media_types::ErrorKind::Corrupt {
            detail: media_types::error::CorruptDetail::Truncated { .. }
        }
    ));
    // Sticky: the same shape replays.
    let again = demux
        .start()
        .err()
        .unwrap_or_else(|| unreachable!("sticky"));
    assert_eq!(again.context.code, "demux.es.truncated");

    // (b) The spec-invalid block type 127.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"fLaC");
    bytes.push(0x80 | 127);
    bytes.extend_from_slice(&[0, 0, 4]);
    bytes.extend_from_slice(&[0xEE; 4]);
    let mut demux = RawFlacDemuxer::new(mem(&bytes)).unwrap_or_else(|e| unreachable!("{e:?}"));
    let err = demux
        .start()
        .err()
        .unwrap_or_else(|| unreachable!("type 127 is invalid"));
    assert_eq!(err.context.code, "demux.es.bad-header");

    // (c) A chain with no STREAMINFO at all (a last-flagged padding
    // block alone): the container form's own contract refuses.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"fLaC");
    bytes.push(0x80 | 1); // last + padding
    bytes.extend_from_slice(&[0, 0, 8]);
    bytes.extend_from_slice(&[0x00u8; 8]);
    let mut demux = RawFlacDemuxer::new(mem(&bytes)).unwrap_or_else(|e| unreachable!("{e:?}"));
    let err = demux
        .start()
        .err()
        .unwrap_or_else(|| unreachable!("no STREAMINFO in the chain"));
    assert_eq!(err.context.code, "demux.es.bad-header");

    // (d) A duplicate STREAMINFO.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"fLaC");
    bytes.extend_from_slice(&[0x00, 0, 0, 34]); // first, not last
    bytes.extend_from_slice(&good);
    bytes.extend_from_slice(&[0x80, 0, 0, 34]); // last + a second STREAMINFO
    bytes.extend_from_slice(&good);
    let mut demux = RawFlacDemuxer::new(mem(&bytes)).unwrap_or_else(|e| unreachable!("{e:?}"));
    let err = demux
        .start()
        .err()
        .unwrap_or_else(|| unreachable!("a duplicate STREAMINFO refuses"));
    assert_eq!(err.context.code, "demux.es.bad-header");
}

#[test]
fn fx15_a01_bare_no_sync_and_contract_refusals_are_typed() {
    // Garbage: the bounded open scan finds nothing — the typed
    // no-sync refusal with the sniffed bytes.
    let mut demux =
        RawFlacDemuxer::new(mem(&[0x11u8; 300])).unwrap_or_else(|e| unreachable!("{e:?}"));
    let err = demux
        .start()
        .err()
        .unwrap_or_else(|| unreachable!("garbage must refuse"));
    assert_eq!(err.context.code, "demux.es.no-sync");
    assert!(matches!(
        err.kind,
        media_types::ErrorKind::Unsupported { .. }
    ));

    // The empty source refuses at construction (the family's shared
    // SourceReader contract).
    let err = RawFlacDemuxer::new(mem(&[]))
        .err()
        .unwrap_or_else(|| unreachable!("empty must refuse"));
    assert!(matches!(
        err.kind,
        media_types::ErrorKind::Unsupported { .. }
    ));

    // The contract-order violation: next_event before start.
    let frames = vec![frame(5, 10, 1, 0, 0, false, &[0x5Au8; 30])];
    let mut demux = RawFlacDemuxer::new(mem(&flac_stream(
        &streaminfo(4608, 4608, 6, 36, 48_000, 2, 16, 4608),
        &frames,
    )))
    .unwrap_or_else(|e| unreachable!("{e:?}"));
    let err = demux
        .next_event()
        .err()
        .unwrap_or_else(|| unreachable!("contract order"));
    assert_eq!(err.context.code, "demux.es.not-started");

    // The seek refusal (the family's typed posture).
    let target = media_types::time::TimeSpan {
        start: Stamp::Missing,
        end: Stamp::Missing,
    };
    let err = demux
        .seek(target)
        .err()
        .unwrap_or_else(|| unreachable!("the ES family refuses seeks"));
    assert_eq!(err.context.code, "demux.es.flac.seek.unsupported");
}

#[test]
fn fx15_a01_eof_cut_final_frame_is_emitted() {
    // The framing-truth divergence note, pinned: a mid-frame EOF cut is
    // not demux-detectable (no size field exists) — the short final
    // frame is emitted (the Annex-B module's own recorded posture);
    // the frame CRC-16 damage is the decoder's typed error, never a
    // demux panic.
    let si = streaminfo(4608, 4608, 6, 30, 48_000, 2, 16, 3 * 4608);
    let mut bytes = flac_stream(
        &si,
        &(0..3u64)
            .map(|number| frame(5, 10, 1, 0, number, false, &[0x5Au8; 30]))
            .collect::<Vec<_>>(),
    );
    bytes.truncate(bytes.len() - 12); // cut inside frame 3's body
    let mut demux = RawFlacDemuxer::new(mem(&bytes)).unwrap_or_else(|e| unreachable!("{e:?}"));
    let (packets, _, err) = drain(&mut demux).unwrap_or_else(|e| unreachable!("{e:?}"));
    assert!(err.is_none(), "{err:?}");
    assert_eq!(packets.len(), 3);
    assert_eq!(packets[2].data.len(), 36 - 12, "the short tail is carried");
}

/// Fuzz-lite (`+FB`, doc 04 §8.5 — the es/tests.rs family sweep over
/// the flac lane): a seeded LCG mutates the crafted stream (flips,
/// wild bytes, truncations, zero bursts); every outcome is
/// Ok-or-typed — no panic, no hang.
#[test]
fn fx15_a01_fuzz_lite_mutations_never_panic_or_hang() {
    let base = crafted_three_frames();
    let base_len = base.len();
    assert!(base_len < 200_000, "fuzz corpus stays small ({base_len})");

    let mut seed = 0x5EED_1A55_u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _round in 0..256 {
        let mut bytes = base.clone();
        let mutations = (next() % 6) + 1;
        for _ in 0..mutations {
            match next() % 4 {
                0 => {
                    // A truncated-to-empty round has nothing to flip —
                    // a skip, never an index panic.
                    if !bytes.is_empty() {
                        let at = (next() as usize) % bytes.len();
                        bytes[at] ^= 0xFF; // flip
                    }
                }
                1 => {
                    if !bytes.is_empty() {
                        let at = (next() as usize) % bytes.len();
                        bytes[at] = u8::try_from(next() % 256).unwrap_or(0xA5); // wild byte
                    }
                }
                2 => {
                    bytes.truncate((next() as usize) % (bytes.len() + 1)); // truncation
                }
                _ => {
                    let at = (next() as usize) % bytes.len().max(1);
                    let burst = ((next() % 16) + 1) as usize;
                    for i in 0..burst {
                        if let Some(slot) = bytes.get_mut(at + i) {
                            *slot = 0x00; // zero burst (sync-fooling fodder)
                        }
                    }
                }
            }
        }
        let mut demux = match RawFlacDemuxer::new(mem(&bytes)) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let _ = drain(&mut demux);
    }
}
