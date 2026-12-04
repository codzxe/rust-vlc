//! The AU demuxer's unit tests (card 5.A2, row 011 — FX15-A02): the
//! encoding vocabulary, the info-field skip, the size sentinels, and
//! the typed error paths — truncated head, declared > actual, zero
//! data, unsupported encodings, bad header params, trailing partial
//! frames. No committed ffmpeg fixture lane exists for this family
//! (row 011's "5.A2 sibling; trivial"); the crafted vectors here ARE
//! the byte-level evidence, recorded in the matrix note.

use media_types::time::{Stamp, TimeBase, TimeSpan, Timestamp};
use plugin_api::{DemuxEvent, Demuxer, SeekSupport};

use super::AuDemuxer;
use super::error;
use super::format::{self, SIZE_SENTINEL};
use super::test_support::{au_file, mem_stream, minimal_au};

/// Drain the demuxer, returning (payload bytes, events).
fn drain(au: &mut AuDemuxer) -> (Vec<u8>, Vec<DemuxEvent>) {
    let mut bytes = Vec::new();
    let mut events = Vec::new();
    loop {
        match au.next_event() {
            Ok(DemuxEvent::Packet(packet)) => bytes.extend_from_slice(&packet.data),
            Ok(event) => events.push(event),
            Err(err) => unreachable!("drain failed: {err}"),
        }
        if events.last() == Some(&DemuxEvent::EndOfStream) {
            break;
        }
    }
    (bytes, events)
}

fn started_au(bytes: std::sync::Arc<[u8]>) -> AuDemuxer {
    let mut au = AuDemuxer::new(mem_stream(bytes).unwrap_or_else(|e| unreachable!("{e}")))
        .unwrap_or_else(|e| unreachable!("new: {e}"));
    let _ = au.start().unwrap_or_else(|e| unreachable!("start: {e}"));
    au
}

/// A raw header builder with explicit fields (the odd-shape tests —
/// the lying sizes, the sentinel declarations).
fn raw_au(
    data_offset: u32,
    data_size: u32,
    encoding: u32,
    rate: u32,
    channels: u32,
    info_and_samples: &[u8],
) -> std::sync::Arc<[u8]> {
    let mut b = Vec::new();
    b.extend_from_slice(&format::MAGIC);
    b.extend_from_slice(&data_offset.to_be_bytes());
    b.extend_from_slice(&data_size.to_be_bytes());
    b.extend_from_slice(&encoding.to_be_bytes());
    b.extend_from_slice(&rate.to_be_bytes());
    b.extend_from_slice(&channels.to_be_bytes());
    b.extend_from_slice(info_and_samples);
    std::sync::Arc::from(b)
}

#[test]
fn drains_linear16be_whole_frames() {
    let samples: Vec<u8> = (0..12u8).collect();
    let mut au = started_au(minimal_au(2, 8_000, format::ENC_LINEAR16, &samples));
    let (bytes, events) = drain(&mut au);
    assert_eq!(bytes, samples);
    assert_eq!(events, vec![DemuxEvent::EndOfStream]);
    let header = au.header().unwrap_or_else(|| unreachable!("header"));
    assert_eq!(header.channels, 2);
    assert_eq!(header.sample_rate, 8_000);
    assert_eq!(header.encoding, format::ENC_LINEAR16);
    assert_eq!(au.info_field_bytes(), Some(0));
    let track = &au.tracks.clone().unwrap_or_else(|| unreachable!())[0];
    assert_eq!(track.codec.as_str(), "pcm_s16be");
    assert_eq!(au.damage_total(), 0);
}

#[test]
fn big_endian_samples_arrive_verbatim() {
    // One frame of s16be: 0x1234 — the payload must be untouched
    // (byte-order normalization is the codec's job, not the
    // demuxer's).
    let mut au = started_au(minimal_au(1, 44_100, format::ENC_LINEAR16, &[0x12, 0x34]));
    match au.next_event() {
        Ok(DemuxEvent::Packet(p)) => assert_eq!(p.data.as_ref(), &[0x12, 0x34]),
        other => unreachable!("packet expected, got {other:?}"),
    }
    match au.next_event() {
        Ok(DemuxEvent::EndOfStream) => {}
        Ok(event) => unreachable!("unexpected {event:?}"),
        Err(err) => unreachable!("next: {err}"),
    }
}

#[test]
fn the_encoding_vocabulary_demuxes() {
    for (code, descriptor, frame_bytes) in [
        (format::ENC_LINEAR16, "pcm_s16be", 2usize),
        (format::ENC_LINEAR24, "pcm_s24be", 3),
        (format::ENC_LINEAR32, "pcm_s32be", 4),
        (format::ENC_FLOAT32, "pcm_f32be", 4),
        (format::ENC_FLOAT64, "pcm_f64be", 8),
    ] {
        // Two mono frames of the width.
        let samples = vec![0x5Au8; frame_bytes * 2];
        let mut au = started_au(minimal_au(1, 48_000, code, &samples));
        let track = &au.tracks.clone().unwrap_or_else(|| unreachable!())[0];
        assert_eq!(track.codec.as_str(), descriptor, "{}", descriptor);
        let (bytes, _) = drain(&mut au);
        assert_eq!(bytes.len(), frame_bytes * 2, "{descriptor}");
        assert_eq!(bytes, samples, "{descriptor} verbatim");
    }
}

#[test]
fn the_info_field_is_skipped_positionally() {
    // An info field (NUL-terminated display text) between the fixed
    // header and the sound: never read, the sound demuxes whole.
    let info = b"lumen-fx15-a02\0";
    let mut au = started_au(au_file(
        1,
        44_100,
        format::ENC_LINEAR16,
        info,
        &[0x11, 0x22, 0x33, 0x44],
    ));
    assert_eq!(au.info_field_bytes(), Some(info.len() as u32));
    assert_eq!(
        au.header().map(|header| header.data_offset),
        Some(24 + info.len() as u32)
    );
    let (bytes, events) = drain(&mut au);
    assert_eq!(bytes, vec![0x11, 0x22, 0x33, 0x44]);
    assert_eq!(events, vec![DemuxEvent::EndOfStream], "no damage");
    assert_eq!(au.damage_total(), 0);
}

#[test]
fn size_sentinels_resolve_to_the_stream_end() {
    // Both unknown conventions — 0xFFFFFFFF and NeXT's 0 — resolve
    // the extent to the stream length: the four bytes present are
    // two whole frames.
    for sentinel in [SIZE_SENTINEL, 0] {
        let bytes = raw_au(
            24,
            sentinel,
            format::ENC_LINEAR16,
            44_100,
            1,
            &[0x01, 0x02, 0x03, 0x04],
        );
        let mut au = started_au(bytes);
        let (bytes, events) = drain(&mut au);
        assert_eq!(bytes, vec![0x01, 0x02, 0x03, 0x04], "{sentinel}");
        assert_eq!(events, vec![DemuxEvent::EndOfStream], "{sentinel}");
        assert_eq!(au.frames(), Some(2), "{sentinel}");
    }
}

#[test]
fn a_declared_size_shorter_than_the_tail_honors_the_declaration() {
    // data_size 4 with 8 bytes present: the declared sound is the
    // extent (the trailing 4 bytes are junk, not sound) — delivered
    // whole, EOS, no damage.
    let bytes = raw_au(
        24,
        4,
        format::ENC_LINEAR16,
        44_100,
        1,
        &[0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08],
    );
    let mut au = started_au(bytes);
    let (bytes, events) = drain(&mut au);
    assert_eq!(bytes, vec![0x01, 0x02, 0x03, 0x04]);
    assert_eq!(events, vec![DemuxEvent::EndOfStream]);
    assert_eq!(au.damage_total(), 0);
    assert_eq!(au.frames(), Some(2));
}

#[test]
fn truncated_head_is_typed() {
    let mut au = AuDemuxer::new(
        mem_stream(b".snd\x00\x00\x00\x00\x00\x00".to_vec())
            .unwrap_or_else(|e| unreachable!("{e}")),
    )
    .unwrap_or_else(|e| unreachable!("new: {e}"));
    let err = match au.start() {
        Ok(_) => unreachable!("must refuse"),
        Err(e) => e,
    };
    assert_eq!(err.context.code, "demux.au.truncated");

    // Not an AU at all.
    let mut au = AuDemuxer::new(
        mem_stream(b"RIFF\x00\x00\x00\x00WAVEjunk".to_vec())
            .unwrap_or_else(|e| unreachable!("{e}")),
    )
    .unwrap_or_else(|e| unreachable!("new: {e}"));
    let err = match au.start() {
        Ok(_) => unreachable!("must refuse"),
        Err(e) => e,
    };
    assert_eq!(err.context.code, "demux.au.not-au");
}

#[test]
fn data_offset_inside_the_fixed_header_is_structural() {
    // data_offset 20: the info field would invade the fixed header.
    let bytes = raw_au(20, 8, format::ENC_LINEAR16, 44_100, 1, &[0u8; 8]);
    let mut au = AuDemuxer::new(mem_stream(bytes).unwrap_or_else(|e| unreachable!("{e}")))
        .unwrap_or_else(|e| unreachable!("new: {e}"));
    let err = match au.start() {
        Ok(_) => unreachable!("must refuse"),
        Err(e) => e,
    };
    assert_eq!(err.context.code, "demux.au.bad-structure");
}

#[test]
fn unsupported_encodings_are_typed() {
    // mu-law (1), 8-bit linear (2), fragmented (8), DVI ADPCM (10),
    // G.721 (18), G.723 (23), G.726 (27).
    for code in [format::ENC_MULAW, format::ENC_LINEAR8, 8, 10, 18, 23, 27] {
        let bytes = raw_au(24, 4, code, 8_000, 1, &[0u8; 4]);
        let mut au = AuDemuxer::new(mem_stream(bytes).unwrap_or_else(|e| unreachable!("{e}")))
            .unwrap_or_else(|e| unreachable!("new: {e}"));
        let err = match au.start() {
            Ok(_) => unreachable!("{code} must refuse"),
            Err(e) => e,
        };
        assert_eq!(
            err.context.code, "demux.au.unsupported-encoding",
            "encoding {code}"
        );
    }
}

#[test]
fn bad_header_params_are_typed() {
    for (rate, channels) in [(0u32, 1u32), (44_100, 0), (44_100, 65)] {
        let bytes = raw_au(24, 4, format::ENC_LINEAR16, rate, channels, &[0u8; 4]);
        let mut au = AuDemuxer::new(mem_stream(bytes).unwrap_or_else(|e| unreachable!("{e}")))
            .unwrap_or_else(|e| unreachable!("new: {e}"));
        let err = match au.start() {
            Ok(_) => unreachable!("({rate}, {channels}) must refuse"),
            Err(e) => e,
        };
        assert_eq!(
            err.context.code, "demux.au.bad-header",
            "rate {rate} channels {channels}"
        );
    }
}

#[test]
fn declared_data_past_stream_delivers_prefix_then_truncated() {
    // data_size declares 2 more bytes than the stream carries (4
    // sound bytes present).
    let bytes = raw_au(
        24,
        6,
        format::ENC_LINEAR16,
        44_100,
        1,
        &[0x11, 0x22, 0x33, 0x44],
    );
    let mut au = started_au(bytes);
    match au.next_event() {
        Ok(DemuxEvent::Recovered { skipped, reason }) => {
            assert_eq!(skipped, 2);
            assert_eq!(reason, "data-extends-past-stream");
        }
        other => unreachable!("damage record first, got {other:?}"),
    }
    match au.next_event() {
        Ok(DemuxEvent::Packet(p)) => assert_eq!(p.data.as_ref(), &[0x11, 0x22, 0x33, 0x44]),
        other => unreachable!("prefix packet expected, got {other:?}"),
    }
    let err = match au.next_event() {
        Ok(_) => unreachable!("must refuse"),
        Err(e) => e,
    };
    assert_eq!(err.context.code, "demux.au.truncated");
}

#[test]
fn empty_sound_is_no_data_and_declared_past_stream_is_truncated() {
    // Exactly the 24-byte header: no sound bytes at all.
    let bytes = raw_au(24, 0, format::ENC_LINEAR16, 44_100, 1, &[]);
    let mut au = AuDemuxer::new(mem_stream(bytes).unwrap_or_else(|e| unreachable!("{e}")))
        .unwrap_or_else(|e| unreachable!("new: {e}"));
    let err = match au.start() {
        Ok(_) => unreachable!("must refuse"),
        Err(e) => e,
    };
    assert_eq!(err.context.code, "demux.au.no-data");

    // A declared size past an empty sound: truncation (the header
    // promises 4 bytes the stream does not carry).
    let bytes = raw_au(24, 4, format::ENC_LINEAR16, 44_100, 1, &[]);
    let mut au = AuDemuxer::new(mem_stream(bytes).unwrap_or_else(|e| unreachable!("{e}")))
        .unwrap_or_else(|e| unreachable!("new: {e}"));
    let err = match au.start() {
        Ok(_) => unreachable!("must refuse"),
        Err(e) => e,
    };
    assert_eq!(err.context.code, "demux.au.truncated");
}

#[test]
fn trailing_partial_frame_is_damaged_and_dropped() {
    // 2 whole s16 frames + 1 dangling byte.
    let bytes = raw_au(24, 5, format::ENC_LINEAR16, 8_000, 1, &[1, 0, 2, 0, 9]);
    let mut au = started_au(bytes);
    let (bytes, events) = drain(&mut au);
    assert_eq!(bytes, vec![1, 0, 2, 0]);
    assert!(
        events.iter().any(|e| matches!(
            *e,
            DemuxEvent::Recovered {
                reason: "data-not-frame-aligned",
                ..
            }
        )),
        "{events:?}"
    );
}

#[test]
fn trait_misuse_is_typed_not_a_panic() {
    let mut au = AuDemuxer::new(
        mem_stream(minimal_au(1, 44_100, format::ENC_LINEAR16, &[0x12, 0x34]))
            .unwrap_or_else(|e| unreachable!("{e}")),
    )
    .unwrap_or_else(|e| unreachable!("new: {e}"));
    let err = match au.next_event() {
        Ok(_) => unreachable!("must refuse"),
        Err(e) => e,
    };
    assert_eq!(err.context.code, "demux.au.not-started");
    let target = TimeSpan {
        start: Stamp::Present(Timestamp::new(
            0,
            TimeBase::new(1, 44_100).unwrap_or_else(|e| unreachable!("{e}")),
        )),
        end: Stamp::Missing,
    };
    let err = match au.seek(target) {
        Ok(_) => unreachable!("must refuse"),
        Err(e) => e,
    };
    assert_eq!(err.context.code, "demux.au.not-started");
    let err = match au.start() {
        Ok(_) => unreachable!("must refuse"),
        Err(e) => e,
    };
    assert_eq!(err.context.code, "demux.au.not-started");
}

#[test]
fn pts_ladder_and_span_count_sample_frames() {
    let samples = vec![0u8; 300 * 4];
    let mut au = started_au(minimal_au(2, 8_000, format::ENC_LINEAR16, &samples));
    match au.next_event() {
        Ok(DemuxEvent::Packet(p)) => match p.pts {
            Stamp::Present(ts) => assert_eq!(ts.ticks, 0),
            Stamp::Missing => unreachable!("pts must be present"),
        },
        other => unreachable!("packet expected, got {other:?}"),
    }
    let track = &au.tracks.clone().unwrap_or_else(|| unreachable!())[0];
    match track.timing.span.end {
        Stamp::Present(ts) => assert_eq!(ts.ticks, 300),
        Stamp::Missing => unreachable!("span end must be present"),
    }
    assert_eq!(
        track.timing.base,
        TimeBase::new(1, 8_000).unwrap_or_else(|e| unreachable!("{e}"))
    );
    // The pool settled at the quantum (the D-1 observable).
    assert_eq!(au.pool_bytes(), 1_200);
}

#[test]
fn seek_maps_frames_and_reanchors() {
    let samples = vec![0u8; 1000 * 2];
    let mut au = started_au(minimal_au(1, 8_000, format::ENC_LINEAR16, &samples));
    assert_eq!(au.seekability(), SeekSupport::Fast { indexed: false });
    let base = TimeBase::new(1, 8_000).unwrap_or_else(|e| unreachable!("{e}"));
    let target = TimeSpan {
        start: Stamp::Present(Timestamp::new(500, base)),
        end: Stamp::Missing,
    };
    let landing = au
        .seek(target)
        .unwrap_or_else(|e| unreachable!("seek: {e}"));
    match landing.start {
        Stamp::Present(ts) => assert_eq!(ts.ticks, 500),
        Stamp::Missing => unreachable!("landing must carry a stamp"),
    }
    let past = TimeSpan {
        start: Stamp::Present(Timestamp::new(1_001, base)),
        end: Stamp::Missing,
    };
    let err = match au.seek(past) {
        Ok(_) => unreachable!("must refuse"),
        Err(e) => e,
    };
    assert_eq!(err.context.code, "demux.au.seek.out-of-range");
    au.reanchor(target)
        .unwrap_or_else(|e| unreachable!("reanchor: {e}"));
    let (bytes, _) = drain(&mut au);
    assert_eq!(bytes.len(), 500 * 2);
}

#[test]
fn probe_recognizes_the_magic() {
    assert!(super::probe(b".snd\x00\x00\x00\x00\x00\x00\x00"));
    assert!(!super::probe(b".sn"));
    assert!(!super::probe(b"RIFF\x00\x00\x00\x00WAVE"));
    // The byte-swapped little-endian flavor ("dns.") is the recorded
    // known gap — never a claim this demuxer backs.
    assert!(!super::probe(b"dns.\x00\x00\x00\x00\x00\x00\x00"));
}

#[test]
fn error_constructors_keep_their_codes() {
    assert_eq!(error::not_au(b".snd").context.code, "demux.au.not-au");
    assert_eq!(error::no_data().context.code, "demux.au.no-data");
    assert_eq!(
        error::unsupported_encoding(12).context.code,
        "demux.au.unsupported-encoding"
    );
    assert_eq!(error::bad_header(16).context.code, "demux.au.bad-header");
    assert_eq!(
        error::bad_structure(4).context.code,
        "demux.au.bad-structure"
    );
}
