//! FX10-A05 — the F3.4 playback verbs' host half, verified
//! end-to-end (the REALITY-SCORE rows 105/110 class: `playback.
//! step-frame`, `tracks.set-video-track`/`set-audio-track`, and
//! `video.take-screenshot` all parsed cleanly through the catalog
//! while the shipped host answered every one with
//! `[command-layer.unsupported-for-host]` — REALITY-RESCORE §2.3
//! rows 149/152 + §3 row 106's SHALLOW "audio/video switching is
//! still refused in every shipped host").
//!
//! Every verb is driven through the REAL dispatch entry
//! ([`lumen_dispatch`], ARCH-5) against the engine's own machinery —
//! the pure frame-step plan (frame_step.rs:91) over the host's real
//! harvested frame period, card 3.A3's seven-step switch flow through
//! the real `SelectVideo`/`SelectAudio` session commands, and the
//! renderer readback seam at host.rs:450 (the byte-stable PNG encoder
//! the REALITY-RESCORE §2.3 "no pixel-readback seam" claim was
//! disproven by) — plus the REAL binary's `--control-stdio --json`
//! machine mode, where the observed events stream as NDJSON lines
//! after each response (run.rs's machine-mode surface — asserted
//! accordingly).
//!
//! # The recorded fixture truths these tests hold (the drift notes)
//!
//! - **`mp4_h264_aac.mp4` declares no frame period** (the MP4 family's
//!   honest VFR rule — `frame_ns: None`, mp4.rs:222), so the pure
//!   seam's documented 24 fps fallback plans the step; the landing is
//!   then the container's keyframe-safe position ≤ the target (this
//!   fixture holds 2 sync samples in 9 on a 166.67 ms grid), which
//!   parks a one-frame step at the sample-1 keyframe at position 0 —
//!   frame_step.rs's own "what is deliberately v0" landing truth,
//!   asserted here as truth, never as failure. The frame_ns-vs-
//!   fallback arithmetic itself is pinned in the module's unit tests
//!   (`apps/cli/src/playback_lane.rs`), through the REAL
//!   [`playback_engine::plan_frame_step`] with the fixtures' real
//!   periods.
//! - **The switch flow's wire terminal** (`tracks.changed` with the
//!   now-selected track) is the selection flip's arrival truth; the
//!   host's cached `tracks.list` rows refresh from the engine's
//!   once-per-open full-list event only (the A/V terminal's drain-side
//!   mirror exists for the subtitle kind alone, host.rs's FX9-A01
//!   arm), so the flag read-back in the cached rows is recorded as the
//!   host.rs follow-up this lane cannot reach.
//! - **The multitrack fixture's null-lane play-out settles the session
//!   at the audio switch's own drain** (the a03 auto-advance design,
//!   the same Ended-via-pumps the auto-advance tests lean on): the
//!   selected aac limb's decode parks on the null ring's fill, which
//!   parks the demux walk short of end-of-stream — and the audio
//!   switch, the one verb that retires that limb (its packets drop by
//!   policy at the routing boundary), is where the drain honestly
//!   finishes. The track-selection test therefore orders the video
//!   deselect BEFORE the audio switch and leans on the tail verbs'
//!   state-independence (the pre-table `TrackNotFound`, the class-S
//!   cached rows) — never on a Playing session outliving the media.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command as StdCommand, Stdio};

use commands::catalog::types::{
    OpenOptions, SourceSpec, StepDirection, TrackId, TrackKind, TrackSelector,
};
use commands::envelope::RequestId;
use commands::{Command, CommandOutcome, CommandResult, EventKind, PlaybackState, WireRequest};
use lumen_cli::dispatch::lumen_dispatch;
use lumen_cli::host::CliHost;
use testkit::Must;

/// A fixture under the root `tests/fixtures` (the fx5 convention).
fn fixture(relative: &str) -> String {
    format!(
        "{}/../../tests/fixtures/{}",
        env!("CARGO_MANIFEST_DIR"),
        relative
    )
}

/// The prescribed step-frame fixture: h264 + aac, 1.533 s, 128x96 —
/// 9 video samples on a 166.67 ms grid with sync samples 1 and 7.
fn mp4_h264_aac() -> String {
    fixture("generated/valid/mp4_h264_aac.mp4")
}

/// The multitrack fixture: h264 (DefaultDuration 100 ms) + aac +
/// flac + subrip — 4 demux streams with 0-based ids (h264 0, aac 1,
/// flac 2, subrip 3), of which the engine's track list carries the
/// first 3 rows — the real switch-flow subject (two audio limbs to
/// switch between; the flac limb is id 2, never the subrip's slot 3).
fn mkv_multitrack() -> String {
    fixture("generated/valid/mkv_multitrack.mkv")
}

/// The all-keyframe MP4 parent: MJPEG + PCM, 2.000 s, 60 sync samples
/// on a 33.33 ms grid — the fine-landing subject for the step's
/// positional movement (the fx5 tolerance model).
fn mp4_mjpeg_pcm() -> String {
    fixture("generated/valid/mp4_mjpeg_pcm.mp4")
}

/// A temp dir that removes itself (the fx1_a09 suite's convention).
struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!(
            "lumen-fx10-a05-{tag}-{}",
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

/// Dispatch one catalog command through the REAL entry.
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

/// Open + settle one source (the in-process harness convention).
fn open(host: &mut CliHost, path: &str, options: OpenOptions) {
    let outcome = dispatch(
        host,
        Command::SessionOpen {
            source: SourceSpec::File { path: path.into() },
            options,
        },
    );
    assert!(outcome.is_ok(), "open failed: {outcome:?}");
    host.settle();
}

/// How many `timing.seek-completed` terminals the stream holds.
fn seek_completed_count(host: &CliHost) -> usize {
    host.events()
        .iter()
        .filter(|event| matches!(event.kind, EventKind::TimingSeekCompleted { .. }))
        .count()
}

/// The `timing.seek-completed` positions (µs), in order.
fn seek_completed_positions(host: &CliHost) -> Vec<i64> {
    host.events()
        .iter()
        .filter_map(|event| match event.kind {
            EventKind::TimingSeekCompleted { position, .. } => Some(position.0),
            _ => None,
        })
        .collect()
}

/// The `tracks.changed` terminals of `kind`, as the selected track
/// ids (the selection flip's arrival truths).
fn selection_terminals(
    host: &CliHost,
    kind: commands::catalog::types::TrackChangeKind,
) -> Vec<Option<TrackId>> {
    host.events()
        .iter()
        .filter_map(|event| match event.kind {
            EventKind::TracksChanged {
                track_kind,
                selected,
            } if track_kind == kind => Some(selected),
            _ => None,
        })
        .collect()
}

/// The PNG's own IHDR extent (the test-local twin of the module's
/// parse — the independent oracle over the encoder's own bytes).
fn png_ihdr_dims(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() < 24 || bytes[..8] != SIGNATURE || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Some((width, height))
}

/// The step-frame flow on the prescribed fixture: the auto-pause lands
/// first (the state trail's `Playing → Paused` when playing), the
/// class-A accept answers with a bumped generation, exactly one seek
/// terminal per step arrives at the keyframe-safe landing (this
/// fixture's 2-in-9 sync grid parks a one-frame 42 ms target at the
/// sample-1 keyframe at position 0 — frame_step.rs's documented
/// landing truth), and stepping backwards at position 0 parks at 0
/// (the `[0, duration]` clamp, frame_step.rs:22-26 — clamping is
/// truth, not failure).
#[test]
fn fx10_a05_step_frame_auto_pauses_and_parks_at_the_keyframe_safe_landing() {
    let mut host = CliHost::new();
    open(&mut host, &mp4_h264_aac(), OpenOptions::default());
    assert_eq!(host.state(), PlaybackState::Playing);
    let generation_before = host.generation().must();

    // The forward step: the auto-pause first — the state trail gains
    // the `Playing → Paused` edge (the catalog's own "auto-pause then
    // step one frame").
    match dispatch(
        &mut host,
        Command::PlaybackStepFrame {
            direction: StepDirection::Next,
        },
    ) {
        Ok(CommandOutcome::Accepted { session, generation }) => {
            assert!(session.is_some(), "the step answered inside the session");
            assert!(
                generation.0 > generation_before.0,
                "the class-A step is gen-bumping (before {}, after {})",
                generation_before.0,
                generation.0
            );
        }
        other => unreachable!("the step must be served: {other:?}"),
    }
    assert!(
        host.state_history()
            .contains(&(PlaybackState::Playing, PlaybackState::Paused)),
        "the auto-pause landed (state trail: {:?})",
        host.state_history()
    );
    assert_eq!(host.state(), PlaybackState::Paused);
    // The landing truth: exactly one seek terminal for the step, at
    // the keyframe-safe position ≤ the one-frame target — 0 on this
    // fixture's grid — and the position parks there (never past it).
    assert_eq!(seek_completed_count(&host), 1, "one terminal per step");
    assert_eq!(
        seek_completed_positions(&host),
        vec![0],
        "the one-frame 42 ms target parks at the sample-1 keyframe at 0"
    );
    // The clock re-anchored at the landing (the first audio frame's
    // own timestamp — the anchor truth; µs truncation per the fx5
    // lane's tolerance model, never an exact-equality pin).
    assert!(
        host.position_us().abs() <= 1_000,
        "the clock re-anchored at the keyframe landing ({} µs)",
        host.position_us()
    );

    // Backwards at position 0: the clamp parks at 0 — one more
    // terminal, zero failures. The already-paused step's seek is the
    // work-carrying Paused→Paused self-transition (state.rs's row),
    // confirmed by its own C8 state-changed edge.
    match dispatch(
        &mut host,
        Command::PlaybackStepFrame {
            direction: StepDirection::Previous,
        },
    ) {
        Ok(CommandOutcome::Accepted { .. }) => {}
        other => unreachable!("the backward step must be served: {other:?}"),
    }
    assert_eq!(seek_completed_count(&host), 2, "one terminal per step");
    assert_eq!(
        host.events()
            .iter()
            .filter(|event| matches!(event.kind, EventKind::TimingSeekFailed { .. }))
            .count(),
        0,
        "clamping is truth, not failure"
    );
    assert!(host.position_us().abs() <= 1_000, "the clamp parks at 0");
    assert_eq!(host.state(), PlaybackState::Paused, "the step stays paused");
    assert!(
        host.state_history()
            .contains(&(PlaybackState::Paused, PlaybackState::Paused)),
        "the paused seek's C8 self-confirmation (state trail: {:?})",
        host.state_history()
    );
}

/// The step's positional movement on a fine keyframe grid: the MP4
/// parent's every sample is a sync sample on a 33.33 ms grid, so the
/// one-frame step's landing is the adjacent frame's own slot — the
/// position moves by one frame period (the fx5 tolerance model; this
/// fixture's family declares no `frame_ns`, so the documented 24 fps
/// fallback plans the step — the real-period arithmetic is pinned in
/// the module's unit tests through the real pure seam).
#[test]
fn fx10_a05_step_frame_moves_one_frame_period_on_a_fine_keyframe_grid() {
    let mut host = CliHost::new();
    open(&mut host, &mp4_mjpeg_pcm(), OpenOptions::default());
    assert_eq!(host.state(), PlaybackState::Playing);
    assert_eq!(host.position_us(), 0, "nothing presented before the step");

    match dispatch(
        &mut host,
        Command::PlaybackStepFrame {
            direction: StepDirection::Next,
        },
    ) {
        Ok(CommandOutcome::Accepted { .. }) => {}
        other => unreachable!("the step must be served: {other:?}"),
    }
    let landed = seek_completed_positions(&host);
    assert_eq!(landed.len(), 1, "exactly one terminal");
    // The fx5 tolerance model (the fixture's committed 30 fps frame
    // grid oracle): the landing sits in the one-frame neighborhood of
    // the step's 42 ms target — the adjacent frame's own slot.
    const FRAME_TOLERANCE_US: i64 = 33_333;
    let position = landed[0];
    assert!(
        (position - 42_000).abs() <= FRAME_TOLERANCE_US,
        "the step moved the position one frame grid slot (landed at {position} µs)"
    );
    assert!(
        (host.position_us() - 42_000).abs() <= FRAME_TOLERANCE_US,
        "the clock re-anchored at the landing ({} µs)",
        host.position_us()
    );
}

/// The A/V switch flow on the multitrack fixture: the real
/// `SelectAudio`/`SelectVideo` session commands through the engine's
/// seven-step flow — the class-A accepts, the `tracks.changed` wire
/// terminals as the selection flips' arrival truths (video deselect,
/// then audio aac → flac), and the engine's own typed `TrackNotFound`
/// for a bogus id (the pre-table rejection, never a mint). The cached
/// `tracks.list` rows stay live across the switches (the flag
/// mirror's host-side follow-up is recorded in the lane's report).
///
/// The verb order is load-bearing (the fixture's own truth — the
/// module header's third drift note): this tiny file plays out
/// deterministically on the null lane, and the audio switch — the
/// verb that retires the aac limb whose parked decode is the one fact
/// holding the demux walk short of end-of-stream — is where the drain
/// honestly finishes (`eof → drained → Ended` mid-sequence, the a03
/// auto-advance design). The video deselect therefore runs FIRST
/// (video-kind: the aac limb survives it, so the session is still
/// live and `Playing` at that moment — the honest "audio keeps
/// playing" read), the audio switch runs LAST among the session
/// verbs, and the tail asserts never need the session to stay live:
/// the typed refusals are pre-table (state-independent) and the rows
/// read-back is the host's class-S cache.
#[test]
fn fx10_a05_track_selection_switches_through_the_real_engine_flow() {
    let mut host = CliHost::new();
    open(&mut host, &mkv_multitrack(), OpenOptions::default());
    assert_eq!(host.state(), PlaybackState::Playing);
    let generation_before = host.generation().must();

    // The open's own selection truth: the h264 + aac limbs (the flac
    // row deselected; the engine's track list is 3 — the ids are
    // 0-based, video 0 / aac 1 / flac 2, and the subrip stream never
    // earns a row).
    match dispatch(&mut host, Command::TracksList) {
        Ok(CommandOutcome::Completed(CommandResult::TrackList { tracks })) => {
            assert_eq!(
                tracks.iter().filter(|row| row.kind == TrackKind::Video).count(),
                1,
                "one video track (the h264 limb)"
            );
            let audio_rows: Vec<_> = tracks
                .iter()
                .filter(|row| row.kind == TrackKind::Audio)
                .collect();
            assert_eq!(audio_rows.len(), 2, "the aac + flac audio rows");
            assert!(
                audio_rows[0].is_selected,
                "the first audio limb (aac) holds the open selection"
            );
            assert!(!audio_rows[1].is_selected, "the flac row is deselected");
        }
        other => unreachable!("tracks.list must complete: {other:?}"),
    }

    // The video deselect FIRST — the order is load-bearing (the doc
    // comment's drift note): the deselect is video-kind, so the aac
    // limb (its decode parked on the null ring's fill, the demux walk
    // parked behind its queue) survives it and the session is still
    // live here. The h264 limb retires, the audio keeps playing (the
    // wire state never leaves `playing`).
    match dispatch(
        &mut host,
        Command::TracksSetVideoTrack {
            selector: TrackSelector::None,
        },
    ) {
        Ok(CommandOutcome::Accepted { .. }) => {}
        other => unreachable!("set-video-track must be served: {other:?}"),
    }
    assert_eq!(
        selection_terminals(&host, commands::catalog::types::TrackChangeKind::Video),
        vec![None],
        "the deselect's terminal carries no selected video track"
    );
    assert_eq!(host.state(), PlaybackState::Playing, "audio keeps playing");

    // The audio switch LAST among the session verbs: the flow's own
    // retirement of the aac limb frees the demux walk (the retired
    // limb's packets drop by policy at the routing boundary), so the
    // drain may honestly finish in this switch's wake — every assert
    // after its terminal is state-independent by construction. The
    // flac limb is engine track id 2 (the 0-based ground truth:
    // video 0, aac 1, flac 2 — id 3 was the subrip's demux slot,
    // which this session's 3-row track list never had).
    let flac_id = TrackId(2);
    match dispatch(
        &mut host,
        Command::TracksSetAudioTrack {
            selector: TrackSelector::Id { id: flac_id },
        },
    ) {
        Ok(CommandOutcome::Accepted { session, generation }) => {
            assert!(session.is_some(), "the switch answered inside the session");
            assert!(
                generation.0 > generation_before.0,
                "the class-A switch is gen-bumping"
            );
        }
        other => unreachable!("set-audio-track must be served: {other:?}"),
    }
    assert_eq!(
        selection_terminals(&host, commands::catalog::types::TrackChangeKind::Audio),
        vec![Some(flac_id)],
        "the tracks.changed terminal carries the now-selected flac track"
    );

    // A bogus id: the engine's own typed TrackNotFound (the
    // pre-table rejection — the menu checkmark must not wait on a
    // dead id), for both kinds. Pre-table is state-independent: the
    // refusals hold even once the session has honestly settled.
    for command in [
        Command::TracksSetAudioTrack {
            selector: TrackSelector::Id {
                id: TrackId(9_999),
            },
        },
        Command::TracksSetVideoTrack {
            selector: TrackSelector::Id {
                id: TrackId(9_999),
            },
        },
    ] {
        match dispatch(&mut host, command.clone()) {
            Err(error) => {
                assert_eq!(
                    error.code,
                    commands::ErrorCode::NotFound,
                    "the engine's TrackNotFound through the switch flow: {error}"
                );
            }
            Ok(_) => unreachable!("a track this session does not have must refuse"),
        }
    }
    // The cached rows stay live (the read-back surface answers) — the
    // class-S host-side snapshot, valid across the session's honest
    // end.
    match dispatch(&mut host, Command::TracksList) {
        Ok(CommandOutcome::Completed(CommandResult::TrackList { tracks })) => {
            assert_eq!(
                tracks.len(),
                3,
                "the engine's track list is unchanged by the switches"
            );
        }
        other => unreachable!("tracks.list must complete: {other:?}"),
    }
}

/// The screenshot flow on the prescribed fixture: the PNG lands at
/// the explicit path with the fixture's coded dimensions in its own
/// IHDR (the frame's extent the encoder stamped — mp4.rs's own
/// 128x96 pin), the PNG signature bytes are the format's own, and the
/// completion — the `video.screenshot-saved` wire event with the same
/// path/width/height — is recorded exactly once (the class-A arrival
/// truth; the events-contract gap marker
/// playback-engine/tests/events_contract.rs:1681 called this event
/// "wired-by-later" — the host half lands here).
#[test]
fn fx10_a05_take_screenshot_writes_the_png_and_records_the_event() {
    let dir = TempDir::new("screenshot");
    let shot = dir.path("lumen-fx10-a05-shot.png");
    let mut host = CliHost::new();
    open(&mut host, &mp4_h264_aac(), OpenOptions::default());

    let outcome = dispatch(
        &mut host,
        Command::VideoTakeScreenshot {
            path: Some(shot.clone()),
        },
    );
    match outcome {
        Ok(CommandOutcome::Accepted { session, .. }) => {
            assert!(session.is_some(), "the screenshot answered inside the session");
        }
        other => unreachable!("take-screenshot must be served: {other:?}"),
    }
    // The written file: the PNG signature + the IHDR extent equal to
    // the fixture's coded dims (the frame's own extent).
    let bytes = std::fs::read(&shot).must();
    assert_eq!(&bytes[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    assert_eq!(
        png_ihdr_dims(&bytes),
        Some((128, 96)),
        "the IHDR dims are the fixture's coded dims"
    );
    // The completion event: exactly one `video.screenshot-saved`,
    // carrying the same path and the same extent.
    let saved: Vec<_> = host
        .events()
        .iter()
        .filter_map(|event| match event.kind {
            EventKind::VideoScreenshotSaved {
                ref path,
                width,
                height,
            } => Some((path.clone(), width, height)),
            _ => None,
        })
        .collect();
    assert_eq!(saved.len(), 1, "one completion event");
    assert_eq!(saved[0], (shot.clone(), 128, 96));
}

/// A no-video-limb session answers the honest refusal: `--no-video`
/// opens the mp4 audio-only, the renderer never gains a surface, and
/// the verb refuses typed (`video-output` / `not-ready`) — never a
/// fabricated black frame, never a panic.
#[test]
fn fx10_a05_take_screenshot_without_a_video_limb_refuses() {
    let dir = TempDir::new("no-video");
    let shot = dir.path("never.png");
    let mut host = CliHost::new();
    open(
        &mut host,
        &mp4_h264_aac(),
        OpenOptions {
            no_video: true,
            ..OpenOptions::default()
        },
    );
    match dispatch(
        &mut host,
        Command::VideoTakeScreenshot {
            path: Some(shot.clone()),
        },
    ) {
        Err(error) => {
            assert_eq!(error.code, commands::ErrorCode::NotReady, "{error}");
            assert_eq!(error.stage, commands::Stage::VideoOutput, "{error}");
        }
        Ok(_) => unreachable!("a session without a video limb must refuse"),
    }
    assert!(!shot.exists(), "nothing was written");
}

/// A screenshot without an explicit path resolves through the
/// `video.screenshot-dir` setting: unset (or unknown, under either
/// landing order of the settings wave) answers the typed config
/// refusal — the honest refusal, never a guess.
#[test]
fn fx10_a05_take_screenshot_without_a_path_refuses_when_the_dir_is_unset() {
    let mut host = CliHost::new();
    open(&mut host, &mp4_h264_aac(), OpenOptions::default());
    match dispatch(&mut host, Command::VideoTakeScreenshot { path: None }) {
        Err(error) => {
            assert_eq!(error.code, commands::ErrorCode::InvalidArgument, "{error}");
            assert_eq!(error.stage, commands::Stage::Config, "{error}");
            assert!(
                error.message.contains("screenshot-dir"),
                "the refusal names the setting: {error}"
            );
        }
        Ok(_) => unreachable!("an unset screenshot dir must refuse"),
    }
}

/// No session: every lane verb answers the honest `not-ready`
/// (stage `session`) — the state truth, never the audit's
/// `unsupported-for-host` capability lie.
#[test]
fn fx10_a05_playback_verbs_without_a_session_refuse_not_ready() {
    let dir = TempDir::new("no-session");
    let shot = dir.path("absent.png");
    let verbs = [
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
            path: Some(shot.clone()),
        },
    ];
    let mut host = CliHost::new();
    for verb in verbs {
        match dispatch(&mut host, verb.clone()) {
            Err(error) => {
                assert_eq!(error.code, commands::ErrorCode::NotReady, "{verb:?}: {error}");
                assert_eq!(error.stage, commands::Stage::Session, "{verb:?}: {error}");
            }
            Ok(_) => unreachable!("{verb:?} without a session must refuse"),
        }
    }
    assert!(!shot.exists(), "nothing was written");
}

/// The FX10 reproduction, inverted, through the REAL binary's machine
/// mode (`--control-stdio --json`: responses as NDJSON, the observed
/// events as NDJSON lines after each response — the exact surface
/// run.rs's machine mode prints): the open, the screenshot and the
/// step all answer their class-A accepts, the `video.screenshot-saved`
/// event streams with the frame's own extent, the step's landing
/// terminal and its auto-pause trail stream after the step, and the
/// `unsupported-for-host` refusal string is gone from the whole
/// transcript.
#[test]
fn fx10_a05_machine_mode_verbs_answer_accepted_and_stream_their_events() {
    let dir = TempDir::new("machine-mode");
    let shot = dir.path("lumen-fx10-a05-machine.png");
    let script = format!(
        "{{\"requestId\": 1, \"cmd\": \"session.open\", \"args\": {{\"source\": {{\"kind\": \"file\", \"path\": \"{path}\"}}}}}}\n\
         {{\"requestId\": 2, \"cmd\": \"video.take-screenshot\", \"args\": {{\"path\": \"{shot}\"}}}}\n\
         {{\"requestId\": 3, \"cmd\": \"playback.step-frame\", \"args\": {{\"direction\": \"next\"}}}}\n",
        path = mp4_h264_aac(),
        shot = shot.display(),
    );
    let mut child = StdCommand::new(env!("CARGO_BIN_EXE_lumen"))
        .args(["--control-stdio", "--json"])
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

    // One NDJSON response per request (the events interleave as their
    // own NDJSON lines — the `--json` machine-mode surface).
    let responses: Vec<&str> = out
        .lines()
        .filter(|line| line.contains("\"requestId\""))
        .collect();
    assert_eq!(
        responses.len(),
        3,
        "one NDJSON response per request:\n{out}{err}"
    );
    for response in &responses {
        assert!(response.contains("\"accepted\""), "{response}");
    }
    // The written PNG: the signature + the fixture's coded dims.
    let bytes = std::fs::read(&shot).must();
    assert_eq!(&bytes[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    assert_eq!(png_ihdr_dims(&bytes), Some((128, 96)));
    // The completion event streams as NDJSON with the frame's own
    // extent (the arrival truth for the class-A screenshot).
    assert!(
        out.contains("\"kind\":\"video.screenshot-saved\""),
        "the completion event streams:\n{out}"
    );
    assert!(
        out.contains("\"width\":128") && out.contains("\"height\":96"),
        "the event carries the frame's own extent:\n{out}"
    );
    // The step's own arrival truths: the auto-pause's state-changed
    // (→ paused) and the seek landing terminal.
    assert!(
        out.contains("\"kind\":\"session.state-changed\"") && out.contains("\"to\":\"paused\""),
        "the auto-pause trail streams:\n{out}"
    );
    assert!(
        out.contains("\"kind\":\"timing.seek-completed\""),
        "the step's landing terminal streams:\n{out}"
    );
    // The audit's refusal string is gone from the whole transcript.
    for line in out.lines() {
        assert!(
            !line.contains("unsupported-for-host"),
            "the FX10 refusal must be gone: {line}"
        );
    }
    assert!(!err.contains("unsupported-for-host"), "{err}");
}
