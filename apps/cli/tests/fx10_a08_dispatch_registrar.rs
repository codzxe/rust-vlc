//! FX10-A08 — the registrar's regression suite (FIX-PLAN §5 F3.3/
//! F3.4; REALITY-SCORE rows 105/108/109/110 + 136-138, REALITY-RESCORE
//! §7's "the verbs remain unserved" SHALLOW class): the wave's twenty-
//! two verbs — the thirteen `playlist.*` (FX10-A03's queue lane), the
//! five `media.*` chapter/bookmark verbs (FX10-A04's navigation lane),
//! and `playback.step-frame` + `tracks.set-video-track`/
//! `set-audio-track` + `video.take-screenshot` (FX10-A05's playback
//! lane) — all parsed cleanly through the catalog while the shipped
//! host answered every one with `[command-layer.unsupported-for-host]`.
//! This suite proves the ROUTING: every one of the twenty-two ids
//! answers its own lane (never the capability refusal), the session-
//! scoped ones keep the honest `not-ready` without a session, and the
//! real binary's `--control-stdio` machine mode answers one NDJSON
//! line per request across a scripted open plus ALL twenty-two verbs —
//! the refusal string gone from stdout AND stderr (the FX4-A02/
//! FX5-A03/FX9-A01 machine-mode precedents; the a03/a04/a05 lane
//! suites carry each verb's deeper read-back oracles).
//!
//! The registrar composes the siblings' landed host halves only —
//! every payload oracle below is the lane's own truth, never the
//! request echoed.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command as StdCommand, Stdio};

use commands::catalog::types::{
    PlaylistEnqueueItem, PlaylistItemId, RepeatMode, SourceSpec, StepDirection, Timestamp,
    TrackSelector,
};
use commands::envelope::RequestId;
use commands::{
    Command, CommandError, CommandOutcome, CommandResult, ErrorCode, WireRequest,
};
use lumen_cli::dispatch::lumen_dispatch;
use lumen_cli::host::CliHost;
use testkit::Must;

/// The chapters fixture (FX10-A04's oracle media: h264 + aac + the
/// three titled `tref/chap` markers — a session that serves BOTH the
/// chapter reads and the video limb the screenshot needs).
fn chapters_fixture() -> String {
    format!(
        "{}/../../tests/fixtures/generated/valid/mp4_chapters.mp4",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// The stereo PCM fixture (the queue lane's enqueued item — A03's own
/// nominated media).
fn wav_fixture() -> String {
    format!(
        "{}/../../tests/fixtures/generated/valid/wav_pcm_s16le_44k1_st.wav",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// A temp dir that removes itself (the fx1_a09 suite's convention).
struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!(
            "lumen-fx10-a08-{tag}-{}",
            std::process::id()
        )); // lumen-allow-literal: cfg(test) scratch filename — test-only, never a shipped surface
        std::fs::create_dir_all(&dir).must();
        TempDir(dir)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Dispatch one catalog command through the REAL entry (the same
/// `lumen_dispatch` the machine mode and the desktop/tauri shells
/// drive — ARCH-5: one command layer).
fn dispatch(
    host: &mut CliHost,
    command: Command,
) -> Result<CommandOutcome<CommandResult>, CommandError> {
    lumen_dispatch(
        host,
        &WireRequest {
            request_id: RequestId(1),
            command,
        },
    )
    .result
}

/// Whether an outcome is the capability refusal the audit recorded
/// (the registrar's answer for every one of the 22 ids must be no).
fn is_unsupported(outcome: &Result<CommandOutcome<CommandResult>, CommandError>) -> bool {
    matches!(
        outcome,
        Err(error) if error.code == ErrorCode::UnsupportedForHost
    )
}

/// THE registrar inversion, in-process: every one of the twenty-two
/// ids routes to its own lane — the queue verbs answer their model
/// read-backs or the lane's own typed refusals (NotFound/NotReady, the
/// empty-batch InvalidArgument), the session-scoped verbs answer the
/// honest NotReady — and NONE answers the `unsupported-for-host`
/// capability lie the audit recorded. (A missing arm is exactly what
/// this catches: the catch-all would mint UnsupportedForHost.)
#[test]
fn fx10_a08_every_one_of_the_twenty_two_ids_routes_to_its_lane() {
    let dir = TempDir::new("route");
    let mut host = CliHost::new();
    let wav = SourceSpec::File {
        path: wav_fixture().into(),
    };
    let commands = [
        Command::PlaylistEnqueue {
            source: wav.clone(),
            title: Some("One".to_string()),
        },
        Command::PlaylistEnqueueMany {
            items: vec![PlaylistEnqueueItem {
                source: wav,
                title: None,
            }],
        },
        Command::PlaylistPlayItem { id: PlaylistItemId(1) },
        Command::PlaylistNext,
        Command::PlaylistPrev,
        Command::PlaylistSkip { n: 1 },
        Command::PlaylistRemove { id: PlaylistItemId(1) },
        Command::PlaylistMove {
            id: PlaylistItemId(1),
            to_index: 0,
        },
        Command::PlaylistClear,
        Command::PlaylistSetShuffle { enabled: true },
        Command::PlaylistSetRepeat {
            mode: RepeatMode::All,
        },
        Command::PlaylistSave {
            path: dir.path("save.m3u8"),
            format: None,
        },
        Command::PlaylistLoad {
            path: dir.path("save.m3u8"),
            append: true,
        },
        Command::MediaGetChapters,
        Command::MediaSetChapter { index: 1 },
        Command::MediaGetBookmarks,
        Command::MediaAddBookmark {
            time: Timestamp(600_000),
            label: None,
        },
        Command::MediaRemoveBookmark { id: 1 },
        Command::PlaybackStepFrame {
            direction: StepDirection::Next,
        },
        Command::TracksSetVideoTrack {
            selector: TrackSelector::None,
        },
        Command::TracksSetAudioTrack {
            selector: TrackSelector::None,
        },
        Command::VideoTakeScreenshot {
            path: Some(dir.path("never.png")),
        },
    ];
    assert_eq!(commands.len(), 22, "the wave's twenty-two ids");
    for command in commands {
        let outcome = dispatch(&mut host, command.clone());
        assert!(
            !is_unsupported(&outcome),
            "{command:?} answered the capability refusal: {outcome:?}"
        );
    }
}

/// The session-scoped nine (the media navigation lane + the playback
/// lane's verbs) without a session: the honest `not-ready` (stage
/// `session`), the audio-verb family's refusal shape — never the
/// `unsupported-for-host` lie, never a panic. (The queue verbs are
/// sessionless by design — the first test covers their routing.)
#[test]
fn fx10_a08_session_scoped_verbs_without_a_session_refuse_not_ready() {
    let mut host = CliHost::new();
    let verbs = [
        Command::MediaGetChapters,
        Command::MediaSetChapter { index: 1 },
        Command::MediaGetBookmarks,
        Command::MediaAddBookmark {
            time: Timestamp(600_000),
            label: None,
        },
        Command::MediaRemoveBookmark { id: 1 },
        Command::PlaybackStepFrame {
            direction: StepDirection::Next,
        },
        Command::TracksSetVideoTrack {
            selector: TrackSelector::None,
        },
        Command::TracksSetAudioTrack {
            selector: TrackSelector::None,
        },
        Command::VideoTakeScreenshot { path: None },
    ];
    for verb in verbs {
        match dispatch(&mut host, verb.clone()) {
            Err(error) => {
                assert_eq!(error.code, ErrorCode::NotReady, "{verb:?}: {error}");
                assert_eq!(error.stage, commands::Stage::Session, "{verb:?}: {error}");
            }
            Ok(_) => unreachable!("{verb:?} without a session must refuse"),
        }
    }
}

/// THE machine-mode registrar chain through the real binary: one
/// NDJSON line per request across a scripted open plus ALL twenty-two
/// verbs — the row's representative families asserted by payload
/// (`playlist.enqueue`'s assigned id, `playlist.set-shuffle`'s applied
/// flag, the chapters fixture's three titled rows, the created
/// bookmark row, the step-frame/track-select/screenshot accepts), one
/// response per request id 1..=23, and the `unsupported-for-host`
/// refusal string gone from the whole transcript (stdout AND stderr).
/// Order notes (each the lane's own contract, and load-bearing on
/// this tiny fixture — the a05 suite's own drift note): every
/// session-lifecycle-dependent class-A verb runs EARLY, ahead of the
/// media's honest end — the screenshot first (the video limb is still
/// selected, and its bounded present-wait is what drives the session
/// to Playing), set-chapter's seek next with both limbs live, then
/// the video deselect (the aac limb survives it — the session stays
/// live and Playing), then the step-frame (its seek needs the aac
/// limb's parked decode holding the demux walk short of
/// end-of-stream), and the audio deselect LAST among the session
/// verbs — retiring the aac limb is where the drain honestly
/// finishes, harmless here because every media verb after it is the
/// state-blind class-S kind (facts()/lane reads, valid across the
/// session's end).
#[test]
fn fx10_a08_machine_mode_all_twenty_two_verbs_answered_never_refused() {
    let dir = TempDir::new("machine-mode");
    let shot = dir.path("lumen-fx10-a08-shot.png");
    let saved = dir.path("lumen-fx10-a08-list.m3u8");
    let wav = wav_fixture();
    let script = format!(
        concat!(
            "{{\"requestId\": 1, \"cmd\": \"session.open\", \"args\": {{\"source\": {{\"kind\": \"file\", \"path\": \"{media}\"}}}}}}\n",
            "{{\"requestId\": 2, \"cmd\": \"video.take-screenshot\", \"args\": {{\"path\": \"{shot}\"}}}}\n",
            "{{\"requestId\": 3, \"cmd\": \"media.set-chapter\", \"args\": {{\"index\": 1}}}}\n",
            "{{\"requestId\": 4, \"cmd\": \"tracks.set-video-track\", \"args\": {{\"selector\": {{\"kind\": \"none\"}}}}}}\n",
            "{{\"requestId\": 5, \"cmd\": \"playback.step-frame\", \"args\": {{\"direction\": \"next\"}}}}\n",
            "{{\"requestId\": 6, \"cmd\": \"tracks.set-audio-track\", \"args\": {{\"selector\": {{\"kind\": \"none\"}}}}}}\n",
            "{{\"requestId\": 7, \"cmd\": \"media.get-chapters\"}}\n",
            "{{\"requestId\": 8, \"cmd\": \"media.add-bookmark\", \"args\": {{\"time\": 600000, \"label\": null}}}}\n",
            "{{\"requestId\": 9, \"cmd\": \"media.get-bookmarks\"}}\n",
            "{{\"requestId\": 10, \"cmd\": \"media.remove-bookmark\", \"args\": {{\"id\": 1}}}}\n",
            "{{\"requestId\": 11, \"cmd\": \"playlist.enqueue\", \"args\": {{\"source\": {{\"kind\": \"file\", \"path\": \"{wav}\"}}, \"title\": \"Machine added\"}}}}\n",
            "{{\"requestId\": 12, \"cmd\": \"playlist.enqueue-many\", \"args\": {{\"items\": [{{\"source\": {{\"kind\": \"file\", \"path\": \"{wav}\"}}, \"title\": \"Batch one\"}}]}}}}\n",
            "{{\"requestId\": 13, \"cmd\": \"playlist.set-shuffle\", \"args\": {{\"enabled\": true}}}}\n",
            "{{\"requestId\": 14, \"cmd\": \"playlist.set-repeat\", \"args\": {{\"mode\": \"all\"}}}}\n",
            "{{\"requestId\": 15, \"cmd\": \"playlist.play-item\", \"args\": {{\"id\": 2}}}}\n",
            "{{\"requestId\": 16, \"cmd\": \"playlist.next\"}}\n",
            "{{\"requestId\": 17, \"cmd\": \"playlist.prev\"}}\n",
            "{{\"requestId\": 18, \"cmd\": \"playlist.skip\", \"args\": {{\"n\": 0}}}}\n",
            "{{\"requestId\": 19, \"cmd\": \"playlist.move\", \"args\": {{\"id\": 2, \"toIndex\": 0}}}}\n",
            "{{\"requestId\": 20, \"cmd\": \"playlist.remove\", \"args\": {{\"id\": 2}}}}\n",
            "{{\"requestId\": 21, \"cmd\": \"playlist.save\", \"args\": {{\"path\": \"{saved}\", \"format\": null}}}}\n",
            "{{\"requestId\": 22, \"cmd\": \"playlist.load\", \"args\": {{\"path\": \"{saved}\", \"append\": true}}}}\n",
            "{{\"requestId\": 23, \"cmd\": \"playlist.clear\"}}\n"
        ),
        media = chapters_fixture(),
        shot = shot.display(),
        wav = wav,
        saved = saved.display(),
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
        23,
        "one NDJSON response per request (open + all 22 verbs):\n{out}{err}"
    );
    // One response per request id, exactly once each (the comma
    // disambiguates 1 from 11..19 etc.).
    for id in 1..=23_u32 {
        let needle = format!("\"requestId\":{id},");
        let occurrences = lines.iter().filter(|line| line.contains(&needle)).count();
        assert_eq!(occurrences, 1, "request {id}: {out}");
    }

    // The open is accepted (class A; the machine mode never settles).
    let response = lines[0];
    assert!(response.contains("\"accepted\""), "{response}");
    // THE screenshot representative: the class-A accept, and the PNG
    // itself landed (the frame's own signature bytes) — FIRST among
    // the session verbs: the video limb is still selected, and the
    // verb's bounded present-wait is what drives the session to
    // Playing.
    let response = lines[1];
    assert!(response.contains("\"accepted\""), "{response}");
    let bytes = std::fs::read(&shot).must();
    assert_eq!(
        &bytes[..8],
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        "the screenshot landed as a real PNG"
    );
    // THE set-chapter/video-deselect/step-frame/audio-deselect
    // representatives: the four class-A accepts, every one dispatched
    // while the aac limb still held the pipeline short of the tiny
    // media's honest end (their arrival truths stream as wire events
    // — pinned by the a05 suite's own machine test, asserted there).
    for index in [2_usize, 3, 4, 5] {
        let response = lines[index];
        assert!(response.contains("\"accepted\""), "{response}");
    }
    // THE chapters representative: the fixture's three TITLED rows —
    // the class-S read is state-blind (the session's harvested
    // facts), still served after the session's honest end.
    let response = lines[6];
    assert!(response.contains("\"kind\":\"chapters\""), "{response}");
    for title in ["First", "Second", "Third"] {
        assert!(response.contains(title), "the titled row: {response}");
    }
    // THE bookmark representatives: the created row + the read-backs —
    // the class-S lane state, equally state-blind across the end.
    let response = lines[7];
    assert!(response.contains("\"kind\":\"bookmark-added\""), "{response}");
    assert!(response.contains("\"id\":1"), "{response}");
    let response = lines[8];
    assert!(response.contains("\"kind\":\"bookmarks\""), "{response}");
    let response = lines[9];
    assert!(response.contains("\"kind\":\"bookmarks\""), "{response}");
    // THE playlist representatives: the assigned ids, the applied mode
    // flags, and the open-lifecycle accepts of the navigation verbs.
    let response = lines[10];
    assert!(response.contains("\"kind\":\"playlist-item\""), "{response}");
    assert!(response.contains("\"id\":1"), "{response}");
    let response = lines[11];
    assert!(response.contains("\"kind\":\"playlist-items\""), "{response}");
    assert!(response.contains("\"ids\":[2]"), "{response}");
    let response = lines[12];
    assert!(response.contains("\"kind\":\"applied-bool\""), "{response}");
    assert!(response.contains("\"value\":true"), "{response}");
    let response = lines[13];
    assert!(response.contains("\"kind\":\"applied-repeat\""), "{response}");
    assert!(response.contains("\"mode\":\"all\""), "{response}");
    for index in [14_usize, 15, 16, 17] {
        let response = lines[index];
        assert!(response.contains("\"accepted\""), "{response}");
    }
    // The Unit answers of move/remove/save/clear, and the load's
    // assigned ids (the queue's counter never rewinds: item 3).
    for index in [18_usize, 19, 20, 22] {
        let response = lines[index];
        assert!(response.contains("\"kind\":\"unit\""), "{response}");
    }
    let response = lines[21];
    assert!(response.contains("\"kind\":\"playlist-items\""), "{response}");
    assert!(response.contains("\"ids\":[3]"), "{response}");
    // The audit's refusal string is gone from the whole transcript.
    for line in lines {
        assert!(
            !line.contains("unsupported-for-host"),
            "the FX10 refusal must be gone: {line}"
        );
    }
    assert!(!err.contains("unsupported-for-host"), "{err}");
}
