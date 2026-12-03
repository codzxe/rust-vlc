//! FX10-A04 — the cataloged-but-unserved media navigation verbs
//! (REALITY-SCORE rows 108/109; FIX-PLAN §5 F3.4): `media.get-chapters`
//! / `set-chapter` and the issue #32 bookmark trio all parse cleanly
//! through the catalog while every shipped host answered them with
//! the dispatch catch-all's `[command-layer.unsupported-for-host]`
//! refusal — the engine's pure halves (chapters.rs `chapter_target`,
//! bookmarks.rs `BookmarkList`) had zero production callers, so real
//! sessions always reported `chapters: []` and the bookmark
//! substance could never work.
//!
//! This suite drives the FX10-A04 host lane (apps/cli/src/media_lane.rs)
//! through the REAL dispatch entry ([`lumen_dispatch`] — the machine
//! mode and the desktop shells drive the same single command layer)
//! and the REAL binary's `--control-stdio` machine mode:
//!
//! - **chapters**: the committed three-title fixture
//!   (`generated/valid/mp4_chapters.mp4` — `tref/chap` + `chpl`,
//!   First@0 / Second@600 ms / Third@1500 ms, the movie 2 s long)
//!   answers three titled wire rows through the verb; the chapter-less
//!   WAV family answers the honest empty list.
//! - **set-chapter** (class A, gen-bumping): the chapter's own start
//!   resolved through the engine's `chapter_target` rides the existing
//!   `dispatch_seek` flow — the `timing.seek-completed` terminal at
//!   the chapter's own start (chapter 0's start is the movie head, so
//!   the terminal is exact), a mid-movie chapter seeks through the
//!   same mp4 seek lane (real since FX5) landing keyframe-safe at/below
//!   its start (the fixture's h264 GOP carries one sync sample — the
//!   movie head), and a not-found index answers the typed `NotFound`,
//!   never a guessed neighbor.
//! - **bookmarks**: the CRUD read-backs — add answers the created
//!   rows with ids 1, 2 (creation-ordered from 1), the list reads
//!   back insertion order, remove answers the UPDATED list without
//!   renumbering, a bogus id answers `NotFound`, a negative time
//!   answers `InvalidArgument`.
//! - **per-media lifetime**: close + reopen resets the ids to 1
//!   (bookmarks.rs:105-110 — A03's session-closed interlock).
//! - **no session**: every one of the five verbs answers the honest
//!   `not-ready` (stage `session`) — the audio-verb family's refusal
//!   shape, never the `unsupported-for-host` capability lie the audit
//!   recorded.

use std::io::Write;
use std::process::{Command as StdCommand, Stdio};

use commands::catalog::types::{Bookmark, Chapter, Duration, SourceSpec, Timestamp};
use commands::envelope::{Generation, RequestId};
use commands::{Command, CommandOutcome, CommandResult, EventKind, PlaybackState, WireRequest};
use lumen_cli::dispatch::lumen_dispatch;
use lumen_cli::host::CliHost;
use testkit::Must;

/// The chapters fixture: h264 + aac + the `tref/chap` text trak
/// (three titled markers, the movie 2 s long — the committed corpus
/// parent behind FX10-A02's harvest).
fn chapters_fixture() -> String {
    format!(
        "{}/../../tests/fixtures/generated/valid/mp4_chapters.mp4",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// The chapter-less WAV fixture (0.200 s PCM — a live session of a
/// family that opens with the honest empty chapter list).
fn wav_fixture() -> String {
    format!(
        "{}/../../tests/fixtures/generated/valid/wav_pcm_s16le_44k1_st.wav",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// Dispatch one catalog command through the REAL entry (the same
/// `lumen_dispatch` the machine mode and the desktop shells drive —
/// ARCH-5: one command layer), answering the outcome for matching.
fn dispatch(
    host: &mut CliHost,
    command: Command,
) -> Result<CommandOutcome<CommandResult>, commands::CommandError> {
    lumen_dispatch(
        host,
        &WireRequest {
            request_id: RequestId(1),
            command,
        },
    )
    .result
}

/// Open + settle one source (the in-process host harness convention).
fn open(host: &mut CliHost, path: &str) {
    let outcome = dispatch(
        host,
        Command::SessionOpen {
            source: SourceSpec::File { path: path.into() },
            options: Default::default(),
        },
    );
    assert!(outcome.is_ok(), "open failed: {outcome:?}");
    host.settle();
}

/// The `timing.seek-completed` terminal positions in the host's event
/// stream, in order (the landing truths — exactly one per completed
/// seek, doc 05 §4.3 invariant 4).
fn seek_completed_positions(host: &CliHost) -> Vec<Timestamp> {
    host.events()
        .iter()
        .filter_map(|event| match event.kind {
            EventKind::TimingSeekCompleted { position, .. } => Some(position),
            _ => None,
        })
        .collect()
}

/// How many `timing.seek-failed` terminals the stream holds — the
/// honest completed lanes answer zero.
fn seek_failed_count(host: &CliHost) -> usize {
    host.events()
        .iter()
        .filter(|event| matches!(event.kind, EventKind::TimingSeekFailed { .. }))
        .count()
}

/// How many times `needle` occurs in `line` (the machine-mode
/// row-count helper — e.g. one `"index":` per chapter row).
fn count_occurrences(line: &str, needle: &str) -> usize {
    line.match_indices(needle).count()
}

/// THE row-108 flip oracle, in-process: the chapters fixture answers
/// its three TITLED wire chapters through the served verb — the exact
/// rows FX10-A02's harvest pinned (movie order, µs starts,
/// `next-start` lengths, the open-ended last `Unknown`).
#[test]
fn fx10_a04_get_chapters_answers_the_three_titled_chapters() {
    let mut host = CliHost::new();
    open(&mut host, &chapters_fixture());
    match dispatch(&mut host, Command::MediaGetChapters) {
        Ok(CommandOutcome::Completed(CommandResult::Chapters { chapters })) => {
            let expected = vec![
                Chapter {
                    index: 0,
                    time_start: Timestamp(0),
                    duration: Duration::Known {
                        time: Timestamp(600_000),
                    },
                    title: Some("First".to_string()),
                },
                Chapter {
                    index: 1,
                    time_start: Timestamp(600_000),
                    duration: Duration::Known {
                        time: Timestamp(900_000),
                    },
                    title: Some("Second".to_string()),
                },
                Chapter {
                    index: 2,
                    time_start: Timestamp(1_500_000),
                    duration: Duration::Unknown,
                    title: Some("Third".to_string()),
                },
            ];
            assert_eq!(
                chapters, expected,
                "the fixture's three titled markers, movie order"
            );
        }
        other => unreachable!("media.get-chapters must be served: {other:?}"),
    }
}

/// The chapter-less family's twin read: a live WAV session answers the
/// honest EMPTY chapter list — never an error, never a fabricated
/// default row (the pre-wave host answered `chapters: []` because no
/// vocabulary existed; the served verb answers it because the family
/// declares none).
#[test]
fn fx10_a04_get_chapters_on_a_chapterless_media_answers_the_honest_empty_list() {
    let mut host = CliHost::new();
    open(&mut host, &wav_fixture());
    match dispatch(&mut host, Command::MediaGetChapters) {
        Ok(CommandOutcome::Completed(CommandResult::Chapters { chapters })) => {
            assert!(
                chapters.is_empty(),
                "the chapter-less family answers no chapters: {chapters:?}"
            );
        }
        other => unreachable!("the verb is served on chapter-less media too: {other:?}"),
    }
}

/// THE set-chapter oracle (class A, gen-bumping — spec.rs:610-617):
/// the verb resolves chapter 0 ("First", start 0) through the engine's
/// `chapter_target` and rides the existing seek flow — the class-A
/// accept under the minted generation, exactly one
/// `timing.seek-completed` terminal at the chapter's OWN start (the
/// movie head), zero fabricated failures, and the session epoch
/// survives the jump (no stop→close→reopen composition).
#[test]
fn fx10_a04_set_chapter_seeks_with_the_completed_terminal_at_the_chapter_start() {
    let mut host = CliHost::new();
    open(&mut host, &chapters_fixture());
    assert_eq!(
        host.state(),
        PlaybackState::Playing,
        "the chapter jump needs a live Playing session"
    );
    let session_before = host.session_id();
    let generation_before = host.generation();

    match dispatch(&mut host, Command::MediaSetChapter { index: 0 }) {
        Ok(CommandOutcome::Accepted { session, generation }) => {
            assert!(session.is_some(), "the jump answered inside the session");
            assert_eq!(
                Some(generation),
                generation_before.map(|generation| Generation(generation.0 + 1)),
                "the class-A chapter jump mints at accept (spec.rs:610-617)"
            );
        }
        other => unreachable!("media.set-chapter must be served: {other:?}"),
    }

    // The landing truth: one terminal at the chapter's own start —
    // never the request echoed, never a fabricated failure.
    assert_eq!(seek_failed_count(&host), 0, "{:?}", host.events());
    assert_eq!(
        seek_completed_positions(&host),
        vec![Timestamp(0)],
        "the terminal at chapter 0's own start (the movie head)"
    );
    // The epoch survives the jump (D-4/D-7): same session.
    assert_eq!(host.session_id(), session_before, "the epoch survives");
    host.settle();
    assert_eq!(
        host.state(),
        PlaybackState::Playing,
        "still in-pipeline after the chapter jump"
    );
}

/// The mid-movie chapter composes the same seek lane (the mp4 seek
/// lane is real since FX5): chapter 1 ("Second", start 600 ms) is
/// resolved and accepted, one completed terminal landing keyframe-safe
/// at/below the chapter's own start (this fixture's h264 GOP carries
/// ONE sync sample — the movie head — so the walk-back lands there:
/// the honest actual, never a guess). A chapter index the media does
/// not declare is the typed `NotFound` refusal — no seek submitted, no
/// terminal fabricated, the session left alive.
#[test]
fn fx10_a04_set_chapter_composes_the_seek_and_refuses_not_found_typed() {
    let mut host = CliHost::new();
    open(&mut host, &chapters_fixture());
    let session_before = host.session_id();

    match dispatch(&mut host, Command::MediaSetChapter { index: 1 }) {
        Ok(CommandOutcome::Accepted { session, .. }) => {
            assert!(session.is_some(), "the mid-movie jump accepted");
        }
        other => unreachable!("the 600 ms chapter jump must be served: {other:?}"),
    }
    assert_eq!(seek_failed_count(&host), 0, "{:?}", host.events());
    let landings = seek_completed_positions(&host);
    assert_eq!(landings.len(), 1, "one terminal for the chapter jump");
    let landed_us = landings[0].0;
    assert!(
        landed_us >= 0 && landed_us <= 600_000,
        "the keyframe-safe landing at/below the chapter's own 600 ms start \
         (the fixture's single-keyframe h264 GOP): {landed_us} µs"
    );

    // The not-found discipline: an index the media does not declare
    // (3 chapters: 0, 1, 2) answers typed and moves nothing.
    let terminals_before = seek_completed_positions(&host).len();
    match dispatch(&mut host, Command::MediaSetChapter { index: 7 }) {
        Err(error) => {
            assert_eq!(
                error.code,
                commands::ErrorCode::NotFound,
                "the not-found chapter is typed: {error}"
            );
            assert_eq!(error.stage, commands::Stage::Session, "{error}");
        }
        Ok(_) => unreachable!("a chapter this media does not declare must refuse"),
    }
    assert_eq!(
        seek_completed_positions(&host).len(),
        terminals_before,
        "the refusal fabricated no terminal"
    );
    assert_eq!(host.session_id(), session_before, "the session survives");
    host.settle();
    assert_eq!(
        host.state(),
        PlaybackState::Playing,
        "the session is still live after the refusal"
    );
}

/// THE bookmark CRUD read-backs (row 109's flip): add answers the
/// CREATED rows with ids 1, 2 (creation-ordered from 1), the list
/// reads back insertion order with times and labels, remove answers
/// the UPDATED list (no renumbering of the survivor), a second remove
/// of the freed id and a bogus id both answer the typed `NotFound`,
/// and a negative position is the typed `InvalidArgument` refusal (a
/// bookmark is a position, not a delta).
#[test]
fn fx10_a04_bookmark_crud_reads_back_ids_and_the_updated_list() {
    let mut host = CliHost::new();
    open(&mut host, &wav_fixture());

    // Create: the ids are creation-ordered from 1; the row read-back
    // carries the requested position and label verbatim.
    match dispatch(
        &mut host,
        Command::MediaAddBookmark {
            time: Timestamp(100_000),
            label: Some("Intro rewatch".to_string()),
        },
    ) {
        Ok(CommandOutcome::Completed(CommandResult::BookmarkAdded { bookmark })) => {
            assert_eq!(
                bookmark,
                Bookmark {
                    id: 1,
                    time: Timestamp(100_000),
                    label: Some("Intro rewatch".to_string()),
                }
            );
        }
        other => unreachable!("media.add-bookmark must be served: {other:?}"),
    }
    match dispatch(
        &mut host,
        Command::MediaAddBookmark {
            time: Timestamp(150_000),
            label: None,
        },
    ) {
        Ok(CommandOutcome::Completed(CommandResult::BookmarkAdded { bookmark })) => {
            assert_eq!(bookmark.id, 2, "the second add's id");
        }
        other => unreachable!("the second add must be served: {other:?}"),
    }

    // The list read-back: insertion order, both rows whole.
    match dispatch(&mut host, Command::MediaGetBookmarks) {
        Ok(CommandOutcome::Completed(CommandResult::Bookmarks { bookmarks })) => {
            assert_eq!(
                bookmarks,
                vec![
                    Bookmark {
                        id: 1,
                        time: Timestamp(100_000),
                        label: Some("Intro rewatch".to_string()),
                    },
                    Bookmark {
                        id: 2,
                        time: Timestamp(150_000),
                        label: None,
                    },
                ],
                "the live list, insertion order"
            );
        }
        other => unreachable!("media.get-bookmarks must be served: {other:?}"),
    }

    // Remove: the answer is the UPDATED list — id 1 gone, id 2
    // untouched (no renumbering).
    match dispatch(&mut host, Command::MediaRemoveBookmark { id: 1 }) {
        Ok(CommandOutcome::Completed(CommandResult::Bookmarks { bookmarks })) => {
            assert_eq!(
                bookmarks,
                vec![Bookmark {
                    id: 2,
                    time: Timestamp(150_000),
                    label: None,
                }],
                "remove answers the UPDATED list, the survivor not renumbered"
            );
        }
        other => unreachable!("media.remove-bookmark must be served: {other:?}"),
    }

    // The stale id and the never-existed id both refuse typed.
    for id in [1_u32, 999] {
        match dispatch(&mut host, Command::MediaRemoveBookmark { id }) {
            Err(error) => {
                assert_eq!(
                    error.code,
                    commands::ErrorCode::NotFound,
                    "the bogus id {id} is typed: {error}"
                );
                assert_eq!(error.stage, commands::Stage::Session, "{error}");
            }
            Ok(_) => unreachable!("the bogus id {id} must refuse"),
        }
    }

    // The negative position: the typed invalid-argument refusal, the
    // list untouched by the refused create.
    match dispatch(
        &mut host,
        Command::MediaAddBookmark {
            time: Timestamp(-1),
            label: None,
        },
    ) {
        Err(error) => {
            assert_eq!(
                error.code,
                commands::ErrorCode::InvalidArgument,
                "the negative position is typed: {error}"
            );
            assert_eq!(error.stage, commands::Stage::Session, "{error}");
        }
        Ok(_) => unreachable!("a negative position must refuse"),
    }
    match dispatch(&mut host, Command::MediaGetBookmarks) {
        Ok(CommandOutcome::Completed(CommandResult::Bookmarks { bookmarks })) => {
            assert_eq!(bookmarks.len(), 1, "the refused create added nothing");
            assert_eq!(bookmarks[0].id, 2);
        }
        other => unreachable!("the list must still be served: {other:?}"),
    }
}

/// The per-media lifetime (bookmarks.rs:105-110): the list is
/// session-scoped — a settled close drops it with the session-scoped
/// halves (the snapshot verbs refuse not-ready), and the next media's
/// first bookmark is id 1 again (the session-closed reset A03's
/// interlock performs over the lane).
#[test]
fn fx10_a04_bookmark_lifetime_resets_on_close_and_reopen() {
    let mut host = CliHost::new();
    open(&mut host, &wav_fixture());
    match dispatch(
        &mut host,
        Command::MediaAddBookmark {
            time: Timestamp(50_000),
            label: None,
        },
    ) {
        Ok(CommandOutcome::Completed(CommandResult::BookmarkAdded { bookmark })) => {
            assert_eq!(bookmark.id, 1, "this media's first bookmark");
        }
        other => unreachable!("the first media's add must be served: {other:?}"),
    }

    // The settled close: the bookmark snapshot refuses not-ready like
    // every other session-scoped snapshot.
    match dispatch(&mut host, Command::SessionClose) {
        Ok(CommandOutcome::Completed(CommandResult::Unit)) => {}
        other => unreachable!("the close must complete: {other:?}"),
    }
    match dispatch(&mut host, Command::MediaGetBookmarks) {
        Err(error) => {
            assert_eq!(
                error.code,
                commands::ErrorCode::NotReady,
                "no bookmark list without a session: {error}"
            );
        }
        Ok(_) => unreachable!("the closed session's list must refuse"),
    }

    // The next media: numbering restarts at 1 (VLC parity — the
    // per-media lifetime).
    open(&mut host, &wav_fixture());
    match dispatch(
        &mut host,
        Command::MediaAddBookmark {
            time: Timestamp(60_000),
            label: Some("The second media's first".to_string()),
        },
    ) {
        Ok(CommandOutcome::Completed(CommandResult::BookmarkAdded { bookmark })) => {
            assert_eq!(
                bookmark.id, 1,
                "the new media's numbering restarts at 1 (the per-media lifetime)"
            );
        }
        other => unreachable!("the second media's add must be served: {other:?}"),
    }
}

/// No session: every one of the five verbs answers the honest
/// `not-ready` (stage `session`) — the state truth, never a panic and
/// never the `unsupported-for-host` capability lie the audit
/// recorded.
#[test]
fn fx10_a04_media_navigation_verbs_without_a_session_refuse_not_ready() {
    let mut host = CliHost::new();
    let verbs = [
        Command::MediaGetChapters,
        Command::MediaSetChapter { index: 0 },
        Command::MediaGetBookmarks,
        Command::MediaAddBookmark {
            time: Timestamp(1_000),
            label: None,
        },
        Command::MediaRemoveBookmark { id: 1 },
    ];
    for verb in verbs {
        match dispatch(&mut host, verb.clone()) {
            Err(error) => {
                assert_eq!(
                    error.code,
                    commands::ErrorCode::NotReady,
                    "{verb:?}: {error}"
                );
                assert_eq!(error.stage, commands::Stage::Session, "{error}");
            }
            Ok(_) => unreachable!("{verb:?} without a session must refuse"),
        }
    }
}

/// THE machine-mode reproduction, inverted, through the REAL binary:
/// the NDJSON verbs on the wire answer their typed payloads — the
/// three titled chapters (the row-108 flip's oracle), the created
/// bookmarks with ids 1, 2, the list read-back, the remove's UPDATED
/// list — and the `unsupported-for-host` refusal string is gone from
/// the transcript (stdout AND stderr).
#[test]
fn fx10_a04_machine_mode_media_navigation_verbs_answer_payloads() {
    let script = format!(
        "{{\"requestId\": 1, \"cmd\": \"session.open\", \"args\": {{\"source\": {{\"kind\": \"file\", \"path\": \"{path}\"}}}}}}\n\
         {{\"requestId\": 2, \"cmd\": \"media.get-chapters\"}}\n\
         {{\"requestId\": 3, \"cmd\": \"media.add-bookmark\", \"args\": {{\"time\": 600000, \"label\": \"Second chapter start\"}}}}\n\
         {{\"requestId\": 4, \"cmd\": \"media.add-bookmark\", \"args\": {{\"time\": 1500000, \"label\": null}}}}\n\
         {{\"requestId\": 5, \"cmd\": \"media.get-bookmarks\"}}\n\
         {{\"requestId\": 6, \"cmd\": \"media.remove-bookmark\", \"args\": {{\"id\": 1}}}}\n\
         {{\"requestId\": 7, \"cmd\": \"media.get-bookmarks\"}}\n",
        path = chapters_fixture(),
    );
    let mut child = StdCommand::new(env!("CARGO_BIN_EXE_lumen"))
        .args(["--control-stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .must();
    {
        let stdin = child.stdin.as_mut().must();
        stdin.write_all(script.as_bytes()).must();
    }
    let output = child.wait_with_output().must();
    assert_eq!(output.status.code(), Some(0));
    let out = String::from_utf8_lossy(&output.stdout).into_owned();
    let err = String::from_utf8_lossy(&output.stderr).into_owned();
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines.len(),
        7,
        "one NDJSON response per request:\n{out}{err}"
    );

    // The open is accepted (class A; the machine mode never settles).
    let response = lines[0];
    assert!(response.contains("\"requestId\":1"), "{response}");
    assert!(response.contains("\"accepted\""), "{response}");

    // THE chapters flip: the three titled rows on the wire (the
    // fixture's 0 / 600 ms / 1500 ms starts).
    let response = lines[1];
    assert!(response.contains("\"requestId\":2"), "{response}");
    assert!(response.contains("\"kind\":\"chapters\""), "{response}");
    assert_eq!(
        count_occurrences(response, "\"index\":"),
        3,
        "the fixture's three chapters: {response}"
    );
    for title in ["First", "Second", "Third"] {
        assert!(response.contains(title), "the titled row: {response}");
    }
    for start in ["\"timeStart\":0", "\"timeStart\":600000", "\"timeStart\":1500000"] {
        assert!(response.contains(start), "the chapter start: {response}");
    }

    // The creates: ids 1 and 2, creation-ordered from 1.
    let response = lines[2];
    assert!(response.contains("\"requestId\":3"), "{response}");
    assert!(response.contains("\"kind\":\"bookmark-added\""), "{response}");
    assert!(response.contains("\"id\":1"), "{response}");
    assert!(response.contains("\"time\":600000"), "{response}");
    assert!(response.contains("Second chapter start"), "{response}");
    let response = lines[3];
    assert!(response.contains("\"requestId\":4"), "{response}");
    assert!(response.contains("\"kind\":\"bookmark-added\""), "{response}");
    assert!(response.contains("\"id\":2"), "{response}");

    // The list read-back: two rows.
    let response = lines[4];
    assert!(response.contains("\"requestId\":5"), "{response}");
    assert!(response.contains("\"kind\":\"bookmarks\""), "{response}");
    assert_eq!(
        count_occurrences(response, "\"id\":"),
        2,
        "the two rows: {response}"
    );

    // The remove: the UPDATED list — id 1 gone, id 2 the survivor.
    let response = lines[5];
    assert!(response.contains("\"requestId\":6"), "{response}");
    assert!(response.contains("\"kind\":\"bookmarks\""), "{response}");
    assert!(response.contains("\"id\":2"), "{response}");
    assert!(
        !response.contains("\"id\":1"),
        "the removed row is gone: {response}"
    );

    // The post-remove read-back agrees.
    let response = lines[6];
    assert!(response.contains("\"requestId\":7"), "{response}");
    assert!(response.contains("\"kind\":\"bookmarks\""), "{response}");
    assert_eq!(
        count_occurrences(response, "\"id\":"),
        1,
        "the survivor alone: {response}"
    );

    for line in lines {
        assert!(
            !line.contains("unsupported-for-host"),
            "the FX10 refusal must be gone: {line}"
        );
    }
    assert!(!err.contains("unsupported-for-host"), "{err}");
}
