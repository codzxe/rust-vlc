//! The playback lane (FX10-A05, FIX-PLAN §5 F3.4): the four
//! catalog-defined-but-unserved verbs — `playback.step-frame` (class
//! A, gen), `tracks.set-video-track` / `tracks.set-audio-track`
//! (class A, gen; card 3.A3's seven-step switch flow), and
//! `video.take-screenshot` (class A) — as one `impl CliHost` block in
//! its own file (the wave's way to parallelize host work; every
//! member is `pub(crate)` for [`crate::dispatch`]'s arms — the
//! FX9-A01 lane's pattern, host half only).
//!
//! # The compositions (every engine half already existed)
//!
//! - **`playback.step-frame`** (spec §2.4): auto-pause first — when
//!   the session is `Playing` the host submits the engine's `Pause`
//!   through [`CliHost::submit_and_await`] (VLC's frame step pauses
//!   before advancing; the catalog row says "auto-pause then step one
//!   frame") — then the pure planning seam
//!   [`playback_engine::plan_frame_step`] (frame_step.rs:91) is fed
//!   the **media's real frame period** from the host's own harvest
//!   ([`MediaFacts`]'s first video [`crate::demux_host::TrackFact`]'s
//!   `frame_ns` — demux_host.rs:167; the MKV/AVI families declare it,
//!   the MP4 family honestly answers `None` for being VFR — and `None`
//!   falls back to the 24 fps cinema default, frame_step.rs:70), and
//!   the resulting one-frame-period **relative seek** rides the
//!   existing seek lane [`CliHost::dispatch_seek`] — the class-A
//!   accept answers here, the landing truth is the seek terminal
//!   (`timing.seek-completed`), and the engine clamps the target
//!   (`[0, duration]` — stepping before the first frame parks at 0;
//!   clamping is truth, not failure, frame_step.rs:22-26).
//!
//! - **`tracks.set-video-track` / `tracks.set-audio-track`**: the
//!   FX9-A01 `set_subtitle_track` composition's A/V siblings —
//!   FX10-A03's [`CliHost::submit_selector_and_await`] seam submits
//!   the engine's `SelectVideo`/`SelectAudio` session command (card
//!   3.A3's seven-step switch flow: resolve pre-table, mint, limb
//!   swap, re-prime, the `tracks.changed` terminal under the switch's
//!   own generation), [`CliHost::receipt_outcome`] answers the class-A
//!   accept, and the landing truth — the `tracks.changed` wire
//!   terminal — is awaited bounded here (the seek lane's own terminal
//!   discipline, host.rs `dispatch_seek`'s step 3) so the drain-side
//!   observables settled before the response returns. An id this
//!   session does not have is the executor's own typed `TrackNotFound`
//!   (the pre-table rejection — `not-found`, never a mint).
//!
//! - **`video.take-screenshot`** (spec §2.7): the host half of the
//!   renderer readback seam the audit called DISPROVEN-at-host.rs:450
//!   (REALITY-RESCORE §2.3 rows 149/152 — the "no pixel-readback seam"
//!   claim): pump bounded until the live surface holds a **presented**
//!   frame, encode it through [`CliHost::screenshot_png`] (the
//!   renderer's `readback_rgba` + the byte-stable stored-deflate PNG
//!   encoder, renderer-wgpu screenshot.rs:28), `std::fs::write` the
//!   bytes, and push the completion — the `video.screenshot-saved`
//!   wire event (catalog event.rs:189-199: path/width/height, the
//!   extent read back from the frame's own IHDR the encoder stamped)
//!   through FX10-A03's [`CliHost::record_wire_event`] seam. The
//!   events-contract gap marker (playback-engine
//!   tests/events_contract.rs:1681, handoff H-5 "the sink seam never
//!   writes files") is closed for the HOST half by this lane: the verb
//!   serves, the file lands, the event rides the wire; the
//!   engine-side emission of the same event id remains the H-5 engine
//!   half (the engine's own harness still owns its ignored marker).
//!
//! # The recorded drifts (the honest deltas vs the row's text)
//!
//! - **The direction type**: the row names `StepDirection`; the wire
//!   type is [`commands::catalog::types::StepDirection`] (the catalog
//!   vocabulary) and the engine's is
//!   [`playback_engine::FrameStepDirection`] — the conversion is this
//!   lane's, at the host boundary (the `TrackSelector::from_wire`
//!   precedent).
//! - **The frame period's wire granularity**: the seek lane's wire
//!   target carries milliseconds (`SeekTarget::Relative { delta_ms }`),
//!   so the plan's nanosecond period is rounded to the nearest
//!   millisecond (≤ 500 ns of error — the MKV family's 100 ms period is
//!   exact; the 24 fps fallback's 41.666… ms lands at 42 ms).
//! - **The keyframe-safe landing**: the step is a seek, and the seek
//!   lands on the container's keyframe-safe position ≤ the target (the
//!   `Demuxer::reanchor` contract, frame_step.rs's own "what is
//!   deliberately v0" note) — a fixture whose sync-sample grid is
//!   coarser than one frame parks the position at the keyframe (the
//!   mp4_h264_aac fixture holds 2 sync samples in 9), which is the
//!   truth the tests assert, never a failure.
//! - **A present needs the time-advancing pump**: the row says
//!   "pump_pipeline_until a present"; pipeline-only pumps never
//!   present (the video scheduler ticks inside the host's
//!   time-advancing `advance_time` half — `pump`/`pump_until`), so the
//!   screenshot lane awaits its live frame with [`CliHost::pump_until`]
//!   (full pumps, bounded), the same primitive the `advance` verb
//!   drives.

use std::path::PathBuf;

use commands::catalog::command::CommandResult;
use commands::catalog::types::{
    SeekTarget as WireSeekTarget, SettingValue, StepDirection, TrackChangeKind, TrackKind,
    TrackSelector as WireSelector,
};
use commands::envelope::{CommandOutcome, Generation};
use commands::{CommandError, ErrorCode, EventKind, PlaybackState, Stage, WireEvent};
use media_types::MediaKind;
use playback_engine::{
    FrameStepDirection, SeekTarget as EngineSeekTarget, SessionCommandKind,
    TrackSelector as EngineSelector, plan_frame_step,
};

use crate::demux_host::{MediaFacts, wire_error};
use crate::host::CliHost;

/// The bounded pumps awaiting one track-switch terminal (the seek
/// lane's `AWAIT_PUMPS` generosity, mirrored locally — the const is
/// private to the `host` module).
const SWITCH_TERMINAL_PUMPS: usize = 64;

/// The bounded full pumps awaiting the first presented frame (the
/// screenshot's live frame — see the module docs' pump drift note).
const PRESENT_PUMPS: usize = 64;

impl CliHost {
    /// The `playback.step-frame` verb (class A, gen-bumping; spec
    /// §2.4): auto-pause when playing, then one real-frame-period
    /// **relative seek** through the existing seek lane. The receipt
    /// answers the class-A accept here; the landing truth is the
    /// seek terminal (`timing.seek-completed` / `timing.seek-failed`)
    /// — see the module docs.
    ///
    /// # Errors
    /// Typed at each honest boundary, all through the existing seams:
    /// no session (`not-ready`, the seek lane's own gate), the pause
    /// input's refusal ([`CliHost::receipt_outcome`]), or the seek
    /// flow's own typed failures (the state table's refusal, the
    /// bounded terminal wait — never a fabricated landing).
    pub(crate) fn playback_step_frame(
        &mut self,
        direction: StepDirection,
    ) -> Result<CommandOutcome<CommandResult>, CommandError> {
        // Auto-pause first: a playing session steps to a FROZEN frame
        // (VLC's own semantics). The pause's class-A receipt is
        // awaited to its landing; a refusal here stops the step — a
        // step that cannot pause cannot show the adjacent frame.
        let was_playing = self.state() == PlaybackState::Playing;
        if was_playing {
            let receipt = self.submit_and_await(SessionCommandKind::Pause)?;
            let _ = self.receipt_outcome(receipt)?;
        }
        // The media's real frame period from the host's own harvest
        // (the first video track's `frame_ns`; `None` — the MP4 VFR
        // family's honest answer — falls back to 24 fps inside the
        // pure seam, never a guess here).
        let frame_ns = video_frame_ns(self.facts());
        // Plan → the wire relative target → the seek lane (the class-A
        // accept; the landing truth is the seek terminal).
        let target = step_frame_wire_target(direction, frame_ns, was_playing);
        self.dispatch_seek(target)
    }

    /// The `tracks.set-video-track` verb (class A, gen; card 3.A3):
    /// the engine's seven-step switch flow for the video kind through
    /// FX10-A03's selector seam. See the module docs.
    ///
    /// # Errors
    /// No session (`not-ready`), the executor's own typed refusals
    /// (`TrackNotFound` for an id this session does not have), or the
    /// bounded switch-terminal wait expiring.
    pub(crate) fn tracks_set_video_track(
        &mut self,
        selector: WireSelector,
    ) -> Result<CommandOutcome<CommandResult>, CommandError> {
        self.tracks_set_track(
            SessionCommandKind::SelectVideo,
            TrackChangeKind::Video,
            selector,
        )
    }

    /// The `tracks.set-audio-track` verb (class A, gen; card 3.A3) —
    /// the audio-switch shape (the clock freezes at the old position
    /// at accept and re-anchors on the new track's first delivered
    /// frame at completion). See the module docs.
    ///
    /// # Errors
    /// As [`CliHost::tracks_set_video_track`].
    pub(crate) fn tracks_set_audio_track(
        &mut self,
        selector: WireSelector,
    ) -> Result<CommandOutcome<CommandResult>, CommandError> {
        self.tracks_set_track(
            SessionCommandKind::SelectAudio,
            TrackChangeKind::Audio,
            selector,
        )
    }

    /// The `video.take-screenshot` verb (class A; spec §2.7 —
    /// "captures the next presented frame"): resolve the output path
    /// (explicit, or the `video.screenshot-dir` setting), await a
    /// presented frame bounded, encode the surface through the
    /// renderer readback seam, write the PNG, and record the
    /// completion event (`video.screenshot-saved`) through FX10-A03's
    /// wire-event seam. See the module docs.
    ///
    /// # Errors
    /// Typed at each honest boundary: no session (`not-ready`), no
    /// video limb to screenshot, the screenshot-dir setting unset or
    /// unknown (`config` / `invalid-argument` — honest under either
    /// landing order of the settings wave), no presented frame within
    /// the bound, the renderer's typed readback/encode failure, or the
    /// write's own I/O failure.
    pub(crate) fn video_take_screenshot(
        &mut self,
        path: Option<PathBuf>,
    ) -> Result<CommandOutcome<CommandResult>, CommandError> {
        if self.session_id().is_none() {
            return Err(no_session_open());
        }
        // A video limb is selected at open (the honest pre-check over
        // the cached engine rows — a `--no-video` session carries the
        // video row deselected, so the refusal is the truthful
        // diagnosis, never a bound-expired guess).
        let video_selected = self
            .track_snapshot()
            .iter()
            .any(|row| row.kind == TrackKind::Video && row.is_selected);
        if !video_selected {
            return Err(no_video_limb());
        }
        // The output path: explicit, or the `video.screenshot-dir`
        // setting (unset or unknown answers the typed refusal — the
        // settings wave's own honest error under either landing
        // order).
        let path = match path {
            Some(path) => path,
            None => self.screenshot_dir_path()?,
        };
        // A live presented frame (bounded full pumps — the module
        // docs' pump drift note: the scheduler presents on the
        // time-advancing half). A session that already presented
        // (e.g. paused after playback) answers at the first check —
        // the surface holds the last presented frame.
        let presented = self.pump_until(
            |host| {
                host.headless_accounting()
                    .is_some_and(|stats| stats.video_presented > 0)
            },
            PRESENT_PUMPS,
        );
        if !presented {
            return Err(CommandError::new(
                Stage::Renderer,
                ErrorCode::NotReady,
                "no presented frame to capture yet (the bounded present wait expired)",
            ));
        }
        // Encode the surface (the renderer's own readback + the
        // byte-stable encoder — the seam host.rs:450 already owned).
        let png = match self.screenshot_png() {
            Some(result) => result.map_err(|error| wire_error(&error))?,
            None => return Err(no_video_limb()),
        };
        // The frame's own extent, read back from the encoder's IHDR
        // (the encoder stamped the renderer's extent — the surface the
        // frame was presented into; never a second geometry source).
        let (width, height) = png_dimensions(&png).ok_or_else(|| {
            CommandError::new(
                Stage::Control,
                ErrorCode::Internal,
                "the screenshot encoder's PNG lost its IHDR extent (the readback is corrupt)",
            )
        })?;
        std::fs::write(&path, &png).map_err(|error| {
            CommandError::new(
                Stage::Input,
                ErrorCode::Inaccessible,
                format!("cannot write the screenshot {}: {error}", path.display()),
            )
        })?;
        // The completion: the `video.screenshot-saved` wire event
        // (path/width/height — the arrival truth for the class-A
        // answer), pushed through FX10-A03's synthesized-event seam.
        // The `seq` field is the seam's to mint (A03 owns the
        // counter); the placeholder zero is overwritten there.
        self.record_wire_event(WireEvent {
            seq: 0,
            session: self.session_id(),
            generation: self.generation(),
            origin: None,
            kind: EventKind::VideoScreenshotSaved {
                path: path.clone(),
                width,
                height,
            },
        });
        Ok(CommandOutcome::Accepted {
            session: self.session_id(),
            generation: self.generation().unwrap_or(Generation(0)),
        })
    }

    /// The shared A/V switch composition (the two selectors' only
    /// difference is the kind): submit through FX10-A03's selector
    /// seam, answer the class-A receipt, and await the landing truth
    /// — the `tracks.changed` terminal under the switch's own
    /// generation — bounded, the seek lane's own terminal discipline
    /// (host.rs `dispatch_seek`'s step 3), so the drain-side
    /// observables (the wire stream's selection truth) settled before
    /// the response returns.
    fn tracks_set_track(
        &mut self,
        kind: SessionCommandKind,
        change: TrackChangeKind,
        selector: WireSelector,
    ) -> Result<CommandOutcome<CommandResult>, CommandError> {
        // Snapshot the event stream before submission (the seek lane's
        // discipline): THIS switch's terminal is the first
        // `tracks.changed` of the requested kind observed after the
        // snapshot — the accept poll may even complete a fast switch.
        let terminal_from = self.events().len();
        let engine_selector = EngineSelector::from_wire(selector);
        let receipt = self.submit_selector_and_await(kind, engine_selector)?;
        let outcome = self.receipt_outcome(receipt)?;
        let landed = self.pump_pipeline_until(
            |host| {
                host.events()[terminal_from..].iter().any(|event| {
                    matches!(
                        &event.kind,
                        EventKind::TracksChanged { track_kind, .. } if *track_kind == change
                    )
                })
            },
            SWITCH_TERMINAL_PUMPS,
        );
        if !landed {
            return Err(CommandError::new(
                Stage::Control,
                ErrorCode::Internal,
                "the engine never reported the track switch terminal (bounded wait expired)",
            ));
        }
        Ok(outcome)
    }

    /// Resolve the screenshot path when the verb carries none: the
    /// `video.screenshot-dir` setting (the settings wave's key). An
    /// unset (empty) or unknown key answers the typed refusal —
    /// honest under EITHER landing order of the settings wave (the
    /// unknown key refuses through the schema seam itself; the landed
    /// key's default is empty and refuses here). A set dir composes
    /// the catalog's default filename shape with the capture
    /// position as its timestamp (the template setting's own
    /// substitution grammar is the settings card's follow-up, not
    /// invented here).
    fn screenshot_dir_path(&mut self) -> Result<PathBuf, CommandError> {
        let value = match self.setting_get("video", "screenshot-dir")? {
            CommandResult::SettingResult { value, .. } => value,
            _ => {
                return Err(CommandError::new(
                    Stage::Control,
                    ErrorCode::Internal,
                    "the settings seam answered a non-setting shape for video.screenshot-dir",
                ));
            }
        };
        match value {
            SettingValue::String(dir) if !dir.is_empty() => {
                // The catalog's default filename shape with the capture
                // position as its timestamp (the template setting's own
                // substitution grammar is the settings card's follow-up).
                let name = format!("lumen-{}.png", self.position_us().max(0));
                Ok(PathBuf::from(dir).join(name))
            }
            SettingValue::String(_) => Err(CommandError::new(
                Stage::Config,
                ErrorCode::InvalidArgument,
                "video.screenshot-dir is not set — pass an explicit screenshot path",
            )),
            _ => Err(CommandError::new(
                Stage::Config,
                ErrorCode::InvalidArgument,
                "video.screenshot-dir did not answer a string setting",
            )),
        }
    }
}

/// The no-session refusal (the lane's own twin of the host's private
/// `no_session_open` — the same typed shape, kept local because the
/// helper is private to the `host` module).
fn no_session_open() -> CommandError {
    CommandError::new(Stage::Session, ErrorCode::NotReady, "no session open")
}

/// The no-video-limb refusal: a session that opened without a video
/// half (`--no-video`, a video-less media) carries no surface to
/// read back — the honest typed answer, never a fabricated black
/// frame (the audio lane's `no_audio_limb` twin).
fn no_video_limb() -> CommandError {
    CommandError::new(
        Stage::VideoOutput,
        ErrorCode::NotReady,
        "this session has no video output to screenshot (video-less or limb-less open)",
    )
}

/// The media's real video frame period, ns (the host's own harvest:
/// the FIRST video track's `frame_ns` — the MKV DefaultDuration, the
/// AVI stream rate; `None` for the honest VFR families, which the
/// pure seam maps to the 24 fps fallback).
fn video_frame_ns(facts: Option<&std::sync::Arc<MediaFacts>>) -> Option<i64> {
    facts?
        .facts
        .iter()
        .find(|fact| fact.kind == MediaKind::Video)
        .and_then(|fact| fact.frame_ns)
        .and_then(|ns| i64::try_from(ns).ok())
}

/// Plan one frame step through the REAL pure seam
/// ([`playback_engine::plan_frame_step`]) and convert the planned
/// one-frame-period relative target to the wire seek target. The
/// nanosecond period is rounded to the wire's millisecond granularity
/// (half away from zero — ≤ 500 ns of error; exact for the ms-aligned
/// families).
fn step_frame_wire_target(
    direction: StepDirection,
    frame_ns: Option<i64>,
    was_playing: bool,
) -> WireSeekTarget {
    let engine_direction = match direction {
        StepDirection::Next => FrameStepDirection::Next,
        StepDirection::Previous => FrameStepDirection::Previous,
    };
    let plan = plan_frame_step(engine_direction, frame_ns, was_playing);
    // `needs_pause` mirrors `was_playing` by construction — the host
    // honored it above (auto-pause first); only the target converts.
    match plan.target {
        EngineSeekTarget::Relative { delta_ns } => WireSeekTarget::Relative {
            delta_ms: ns_to_ms_rounded(delta_ns),
        },
        EngineSeekTarget::Absolute { position_ns } => WireSeekTarget::Absolute {
            time: commands::catalog::types::Timestamp(position_ns / 1000),
        },
        EngineSeekTarget::Percent { fraction } => WireSeekTarget::Percent { fraction },
        EngineSeekTarget::Chapter { index } => WireSeekTarget::Chapter { index },
    }
}

/// Nanoseconds → milliseconds, rounded half away from zero (the wire
/// target's own granularity; saturating at the extremes).
fn ns_to_ms_rounded(delta_ns: i64) -> i64 {
    const HALF_MS_NS: i64 = 500_000;
    if delta_ns >= 0 {
        delta_ns.saturating_add(HALF_MS_NS) / 1_000_000
    } else {
        delta_ns.saturating_sub(HALF_MS_NS) / 1_000_000
    }
}

/// The PNG's own IHDR extent (width, height) — the frame's coded
/// extent the byte-stable encoder stamped (screenshot.rs:51-53).
/// `None` for anything that is not a PNG carrying an IHDR first
/// (the honest parse, never a guess).
fn png_dimensions(png: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if png.len() < 24 || png[..8] != SIGNATURE || &png[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    Some((width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The MKV multitrack fixture's own declared period (the Video
    /// master's DefaultDuration — 10 fps) plans a +100 ms wire step:
    /// the TRACK'S own frame_ns, never the fallback.
    #[test]
    fn wire_target_uses_the_tracks_own_frame_ns_when_the_host_knows_it() {
        let target = step_frame_wire_target(StepDirection::Next, Some(100_000_000), false);
        assert_eq!(
            target,
            WireSeekTarget::Relative { delta_ms: 100 },
            "the mkv family's 100 ms period converts exactly"
        );
    }

    /// The MP4 family's honest `None` (VFR — no fixed frame duration,
    /// mp4.rs:222) plans the documented 24 fps fallback, which lands
    /// at the wire's nearest millisecond (42 ms for 41.666… ms).
    #[test]
    fn wire_target_falls_back_to_24fps_when_the_family_declares_no_frame_ns() {
        let target = step_frame_wire_target(StepDirection::Next, None, false);
        assert_eq!(
            target,
            WireSeekTarget::Relative { delta_ms: 42 },
            "the fallback period rounds to the nearest millisecond"
        );
    }

    /// A 30 fps AVI-style period (33.333… ms) rounds to 33 ms; the
    /// previous direction is the negated period.
    #[test]
    fn thirty_fps_period_rounds_and_previous_is_negated() {
        assert_eq!(
            step_frame_wire_target(StepDirection::Next, Some(33_333_333), false),
            WireSeekTarget::Relative { delta_ms: 33 }
        );
        assert_eq!(
            step_frame_wire_target(StepDirection::Previous, Some(33_333_333), false),
            WireSeekTarget::Relative { delta_ms: -33 }
        );
        assert_eq!(
            step_frame_wire_target(StepDirection::Previous, Some(100_000_000), false),
            WireSeekTarget::Relative { delta_ms: -100 }
        );
    }

    /// The auto-pause flag flows into the pure seam's plan (the
    /// playing step needs the pause input; the paused one does not)
    /// — pinned through the same call the handler makes.
    #[test]
    fn playing_steps_flag_the_pause_in_the_plan() {
        let plan = plan_frame_step(FrameStepDirection::Next, Some(100_000_000), true);
        assert!(plan.needs_pause, "the playing step pauses first");
        let plan = plan_frame_step(FrameStepDirection::Next, Some(100_000_000), false);
        assert!(!plan.needs_pause, "the paused step needs no pause input");
    }

    /// The IHDR readback: the signature + the big-endian extent.
    #[test]
    fn png_dimensions_reads_the_ihdr_extent() {
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&128u32.to_be_bytes());
        png.extend_from_slice(&96u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        assert_eq!(png_dimensions(&png), Some((128, 96)));
    }

    /// Anything that is not a PNG-with-IHDR-first answers `None`
    /// (the honest parse).
    #[test]
    fn png_dimensions_refuses_non_png_bytes() {
        assert_eq!(png_dimensions(&[0_u8; 24]), None);
        assert_eq!(png_dimensions(&[0x89, b'P', b'N', b'G']), None);
        let mut short = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        short.extend_from_slice(&[0_u8; 8]);
        assert_eq!(png_dimensions(&short), None);
    }

    /// The ms rounding: half away from zero, saturating never.
    #[test]
    fn ns_to_ms_rounds_half_away_from_zero() {
        assert_eq!(ns_to_ms_rounded(1_000_000), 1);
        assert_eq!(ns_to_ms_rounded(1_499_999), 1);
        assert_eq!(ns_to_ms_rounded(1_500_000), 2);
        assert_eq!(ns_to_ms_rounded(-1_499_999), -1);
        assert_eq!(ns_to_ms_rounded(-1_500_000), -2);
        assert_eq!(ns_to_ms_rounded(0), 0);
    }
}
