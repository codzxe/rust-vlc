//! FX10-A02 — the chapter harvest regression (FIX-PLAN §5 F3.4's
//! chapter-title half; REALITY-RESCORE §2.2 row 222's exact finding:
//! host.rs:1366 answered `chapters: []` unconditionally because
//! `MediaFacts` carried no chapter vocabulary). The harvest is now
//! real: MP4 `tref/chap`/`chpl` markers and MKV edition targets
//! flow into `MediaFacts::chapters` through the one shared wire
//! conversion (`containers/mp4.rs::chapters_wire`).
//!
//! What is pinned here, through the REAL CLI open path
//! (`lumen_cli::demux_host::open_source` — the
//! containers/mp4.rs:379-385 test-harness shape):
//!
//! - **MP4**: the committed three-title fixture
//!  (`generated/valid/mp4_chapters.mp4`) answers three wire
//!  `Chapter` rows in movie-timeline order — indexed 0.., µs
//!  starts, `next-start` lengths for all but the open-ended last
//!  (`Duration::Unknown` — playback-engine chapters.rs:124-128's
//!  containment treats the absent length as open-ended).
//! - **The chapter-less families**: the committed wav/avi/ogg
//!  fixtures (plus the marker-less mp4 parent) answer the honest
//!  empty list.
//! - **MKV**: a full `Chapters` element crafted in-test (the
//!  fx9_a03 crafted-in-test convention — the EBML byte-builders of
//!  the demux crate's own `mkv_extras_wiring.rs` vocabulary) parsed
//!  by the REAL demuxer during the open walk and reduced through
//!  the conversion helper: declared `end-minus-start` lengths, the
//!  open end's `Stamp::Missing` → `Duration::Unknown`.

use std::path::PathBuf;

use commands::catalog::types::{Duration, SourceSpec, Timestamp};
use demux::mkv::chapters;
use demux::mkv::ebml;
use lumen_cli::demux_host::{open_source, OpenedMedia};
use testkit::Must;

/// A committed fixture under the root `tests/fixtures`.
fn fixture(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(relative)
}

/// Open a source through the REAL CLI open path (probe → container
/// host → the wrapped demuxer the engine would receive — the
/// containers/mp4.rs:379-385 harness shape).
fn open(path: PathBuf) -> OpenedMedia {
    match open_source(&SourceSpec::File { path }, None, false, false) {
        Ok(opened) => opened,
        Err(err) => unreachable!("{err}"),
    }
}

// ---------------------------------------------------------------------------
// The EBML byte-builder vocabulary (the demux crate's own
// mkv_extras_wiring.rs builders, copied for the in-test craft)
// ---------------------------------------------------------------------------

/// The minimal big-endian bytes of an element id (marker form).
fn id_bytes(id: u32) -> Vec<u8> {
    let be = id.to_be_bytes();
    let first = be.iter().position(|&b| b != 0).unwrap_or(3);
    be[first..].to_vec()
}

/// The EBML size vint for `n` (shortest encoding, marker bit set).
fn size_vint(n: u64) -> Vec<u8> {
    for len in 1usize..=8 {
        let max_val = (1u64 << (7 * len)) - 1;
        if n <= max_val {
            let mut out = n.to_be_bytes()[8 - len..].to_vec();
            out[0] |= 1u8 << (8 - len);
            return out;
        }
    }
    unreachable!("u64 fits the 8-octet vint")
}

/// One element: id + size + payload.
fn el(id: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = id_bytes(id);
    out.extend(size_vint(payload.len() as u64));
    out.extend_from_slice(payload);
    out
}

/// A uint element (minimal-width big-endian payload).
fn el_uint(id: u32, v: u64) -> Vec<u8> {
    let be = v.to_be_bytes();
    let first = be.iter().position(|&b| b != 0).unwrap_or(7);
    el(id, &be[first..])
}

/// A string element.
fn el_str(id: u32, s: &str) -> Vec<u8> {
    el(id, s.as_bytes())
}

/// Concatenate element buffers.
fn cat(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for p in parts {
        out.extend_from_slice(p);
    }
    out
}

/// A minimal `EBML` header for DocType `matroska` (the probe's magic
/// and the demuxer's own doctype gate).
fn ebml_header() -> Vec<u8> {
    cat(&[
        el(0x4286, &[1]), // EBMLVersion
        el(0x42F7, &[1]), // EBMLReadVersion
        el(0x42F2, &[4]), // EBMLMaxIDLength
        el(0x42F3, &[8]), // EBMLMaxSizeLength
        el_str(0x4282, "matroska"),
        el(0x4287, &[2]), // DocTypeVersion
        el(0x4285, &[2]), // DocTypeReadVersion
    ])
}

/// The `Info` master: the 1 ms TimestampScale + a 4 s declared
/// duration (the third atom's 3.9 s start stays inside it, so the
/// tolerant beyond-duration note flags nothing).
fn info() -> Vec<u8> {
    let mut body = el_uint(ebml::ID_TIMESTAMP_SCALE, 1_000_000);
    body.extend(el(ebml::ID_DURATION, &4.0_f64.to_be_bytes()));
    el(ebml::ID_INFO, &body)
}

/// One audio `TrackEntry` (number 1, uid 77, A_OPUS — the wiring
/// vector's own shape).
fn track_entry() -> Vec<u8> {
    let mut entry = el_uint(ebml::ID_TRACK_NUMBER, 1);
    entry.extend(el_uint(ebml::ID_TRACK_UID, 77));
    entry.extend(el_uint(ebml::ID_TRACK_TYPE, 2)); // audio
    entry.extend(el_str(ebml::ID_CODEC_ID, "A_OPUS"));
    el(ebml::ID_TRACK_ENTRY, &entry)
}

/// One `SimpleBlock`: single frame, keyframe, no lacing (the
/// mkv_fixtures.rs block-body convention).
fn simple_block(track: u64, rel_tc: i16, payload: &[u8]) -> Vec<u8> {
    let mut body = vec![0x80 | (track as u8)];
    body.extend_from_slice(&rel_tc.to_be_bytes());
    body.push(0x80);
    body.extend_from_slice(payload);
    el(ebml::ID_SIMPLE_BLOCK, &body)
}

/// One cluster at timecode 0 carrying one block (the walk's
/// first-cluster requirement).
fn cluster() -> Vec<u8> {
    let mut body = el_uint(ebml::ID_TIMECODE, 0);
    body.extend(simple_block(1, 0, b"pkt"));
    el(ebml::ID_CLUSTER, &body)
}

/// A full hand-built file: EBML header + `Segment` over `children`
/// (the segment declares its payload size).
fn mkv_file(children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = el(0x1A45DFA3, &ebml_header());
    let payload = cat(children);
    out.extend(id_bytes(ebml::ID_SEGMENT));
    out.extend(size_vint(payload.len() as u64));
    out.extend(payload);
    out
}

/// One `ChapterDisplay` master (title + language).
fn chapter_display(title: &str) -> Vec<u8> {
    el(
        chapters::ID_CHAPTER_DISPLAY,
        &cat(&[
            el_str(chapters::ID_CHAP_STRING, title),
            el_str(chapters::ID_CHAP_LANGUAGE, "eng"),
        ]),
    )
}

/// One `ChapterAtom`: the ns start, the declared ns end when given,
/// the uid, and the display.
fn chapter_atom(uid: u64, start_ns: u64, end_ns: Option<u64>, title: &str) -> Vec<u8> {
    let mut body = el_uint(chapters::ID_CHAPTER_TIME_START, start_ns);
    if let Some(end_ns) = end_ns {
        body.extend(el_uint(chapters::ID_CHAPTER_TIME_END, end_ns));
    }
    body.extend(el_uint(chapters::ID_CHAPTER_UID, uid));
    body.extend(chapter_display(title));
    el(chapters::ID_CHAPTER_ATOM, &body)
}

/// A temp dir that removes itself (the fx9_a03 convention).
struct TempDir(PathBuf);
impl TempDir {
    fn new() -> TempDir {
        let dir = std::env::temp_dir().join(format!("lumen-fx10-a02-{}", std::process::id()));
        std::fs::create_dir_all(&dir).must();
        TempDir(dir)
    }
    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).must();
        path
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---------------------------------------------------------------------------
// The pins
// ---------------------------------------------------------------------------

/// The committed chapters fixture through the REAL open path: the
/// `tref/chap` text trak's three titled markers flow to
/// `facts.chapters` in movie-timeline order — indexed 0.., µs
/// starts, `next-start` lengths for all but the open-ended last
/// (the fixture's own recipe: First@0, Second@600 ms, Third@1500 ms,
/// the movie 2 s long).
#[test]
fn fx10_a02_mp4_chapters_fixture_flows_three_titled_chapters_in_movie_order() {
    let opened = open(fixture("generated/valid/mp4_chapters.mp4"));
    assert_eq!(opened.facts.container, "mp4");
    let rows = &opened.facts.chapters;
    assert_eq!(rows.len(), 3, "the fixture's three markers");
    // Movie order: index 0.., the text trak's sample starts 0 /
    // 600 ms / 1500 ms as µs.
    assert_eq!(rows[0].index, 0);
    assert_eq!(rows[0].time_start, Timestamp(0));
    assert_eq!(rows[0].duration, Duration::Known { time: Timestamp(600_000) });
    assert_eq!(rows[0].title.as_deref(), Some("First"));
    assert_eq!(rows[1].index, 1);
    assert_eq!(rows[1].time_start, Timestamp(600_000));
    assert_eq!(rows[1].duration, Duration::Known { time: Timestamp(900_000) });
    assert_eq!(rows[1].title.as_deref(), Some("Second"));
    // The open-ended last: no next marker to bound it — the honest
    // Unknown (chapters.rs:124-128's containment treats it as
    // "to the end of the movie").
    assert_eq!(rows[2].index, 2);
    assert_eq!(rows[2].time_start, Timestamp(1_500_000));
    assert_eq!(rows[2].duration, Duration::Unknown);
    assert_eq!(rows[2].title.as_deref(), Some("Third"));
}

/// The chapter-less families open with the honest empty list: the
/// committed wav/avi/ogg fixtures, plus the marker-less mp4 parent
/// (the mp4 harvest itself answering "none" — not a hole).
#[test]
fn fx10_a02_chapterless_fixtures_answer_no_chapters() {
    for name in [
        "generated/valid/wav_pcm_s16le_44k1_st.wav",
        "generated/valid/avi_mjpeg_pcm.avi",
        "generated/valid/ogg_vorbis_16k_mono.ogg",
        "generated/valid/mp4_h264_aac.mp4",
    ] {
        let opened = open(fixture(name));
        assert!(
            opened.facts.chapters.is_empty(),
            "{name}: a chapter-less family answers no chapters"
        );
    }
}

/// The MKV craft through the REAL open path: the `Chapters` element
/// (one default edition, three titled atoms — two declared ends and
/// the open-ended third) rides after the cluster (ffmpeg's own
/// layout), the real demuxer parses and retains it at `start()`,
/// `chapter_targets()` surfaces the opened edition, and the shared
/// conversion reduces it to wire rows: index by position, ns → µs,
/// declared `end-minus-start` lengths, `Stamp::Missing` → the
/// open end's `Unknown`.
#[test]
fn fx10_a02_mkv_crafted_chapters_flow_through_the_real_open_path() {
    let dir = TempDir::new();
    let edition = el(
        chapters::ID_EDITION_ENTRY,
        &cat(&[
            el_uint(chapters::ID_EDITION_UID, 5),
            el(chapters::ID_EDITION_FLAG_DEFAULT, &[1]),
            chapter_atom(501, 0, Some(1_500_000_000), "First Chapter"),
            chapter_atom(502, 1_500_000_000, Some(3_900_000_000), "Second Chapter"),
            // No ChapterTimeEnd: the open end.
            chapter_atom(503, 3_900_000_000, None, "Open End Chapter"),
        ]),
    );
    let bytes = mkv_file(&[
        info(),
        el(ebml::ID_TRACKS, &track_entry()),
        cluster(),
        el(chapters::ID_CHAPTERS, &edition),
    ]);
    let opened = open(dir.write("chapters.mkv", &bytes));
    assert_eq!(opened.facts.container, "matroska");
    let rows = &opened.facts.chapters;
    assert_eq!(rows.len(), 3, "the crafted edition's three atoms");
    // 1 ms TimestampScale: the ns starts 0 / 1.5 s / 3.9 s as µs,
    // the declared ends bounding the lengths.
    assert_eq!(rows[0].index, 0);
    assert_eq!(rows[0].time_start, Timestamp(0));
    assert_eq!(rows[0].duration, Duration::Known { time: Timestamp(1_500_000) });
    assert_eq!(rows[0].title.as_deref(), Some("First Chapter"));
    assert_eq!(rows[1].index, 1);
    assert_eq!(rows[1].time_start, Timestamp(1_500_000));
    assert_eq!(rows[1].duration, Duration::Known { time: Timestamp(2_400_000) });
    assert_eq!(rows[1].title.as_deref(), Some("Second Chapter"));
    // The open end: `Stamp::Missing` — the honest Unknown.
    assert_eq!(rows[2].index, 2);
    assert_eq!(rows[2].time_start, Timestamp(3_900_000));
    assert_eq!(rows[2].duration, Duration::Unknown);
    assert_eq!(rows[2].title.as_deref(), Some("Open End Chapter"));
}
