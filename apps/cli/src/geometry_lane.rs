//! The video geometry + A/V delay lane (FIX-PLAN §5 F3.4's verb tail +
//! the Phase-4 geometry rows, FX14-A04): the five REFUSED catalog verbs
//! — `video.set-aspect-ratio`, `video.set-crop`, `video.set-zoom`,
//! `video.set-delay` and `audio.set-delay` — as one `impl CliHost`
//! block in its own file (the FX10-A04/A08 lane pattern: handlers as
//! [`CliHost`] methods, the dispatch arms call them by exact name,
//! host.rs untouched — the wave's parallelization shape).
//!
//! # The pre-wave defect (the REALITY-SCORE rows 155/157/162)
//!
//! All five ids parse cleanly through the catalog (command.rs:266/:272/
//! :278/:284/:207 — the payloads below) while the shipped host answered
//! every one with the catch-all's `unsupported-for-host` refusal
//! (dispatch.rs:297): the geometry/delay surface had no lane at all.
//! This module is the verb half; the execution half lives at the
//! consumer's accept seams (`crate::pipeline_host`), fed by this file's
//! pure helpers.
//!
//! # The two halves (the honest delimit the report carries)
//!
//! - **crop**: FRAME-level — the decoded, converted RGBA rows are
//!   cropped to the visible region before the scheduler push (the
//!   renderer's upload extent is the cropped one; bounded: the output
//!   is never larger than the input).
//! - **zoom**: FRAME-level — nearest-neighbor software scaling of the
//!   decoded frame (video-engine carries NO scaler — the report says
//!   so; the identity at 1.0 is byte-identical).
//! - **aspect-ratio**: PRESENTATION-level — the display-ratio override
//!   applied where the shipped frame lane derives presentation
//!   geometry: the surface extent (the headless display), which the
//!   lane re-derives per frame; `Default` answers the processed
//!   frame's own size (the pre-lane behavior), an explicit ratio is
//!   height-preserving, and the frame letter/pillarboxes into it
//!   through the renderer's own `Fit` placement — the honest VLC
//!   subset for a headless surface whose extent IS the display.
//! - **video.set-delay**: the frame's scheduling slot — each video
//!   frame's PTS shifted by the signed offset against the session
//!   clock at the accept seam (a positive delay presents the frame
//!   exactly `delay_ms` later on the clock; a negative one earlier —
//!   early frames the clock has already passed answer the scheduler's
//!   own late-drop discipline, never a fabricated present).
//! - **audio.set-delay**: the audio limb's own schedule — the null
//!   ring's content. A positive delta inserts silence ahead of the
//!   staged future (the ring's counter — the session clock's truth
//!   source — keeps running through it, so every sample behind the
//!   insertion lands exactly the offset later on the media timeline);
//!   a negative delta skips the offset of incoming samples (the
//!   content lands earlier). The insertion is bounded by the ring's
//!   free space; a delay beyond it ramps across accepts as the pump
//!   renders (bounded memory, the same posture the ring itself
//!   takes) — the honest executable subset at this seam, recorded in
//!   the report.
//!
//! # The lane store (per-session, the media_lane lifetime)
//!
//! The store is a thread-local keyed by a [`Weak`] to the session's
//! [`MediaFacts`] allocation — the one identity BOTH halves hold: the
//! verb handlers read it through [`CliHost::facts`], the accept seams
//! through the consumer's own facts clone. A closed session's store
//! dies with the allocation, so the next media's frames are never
//! served a leaked geometry — even under allocator address reuse
//! (the `Weak` is identity-exact, not address-based). The verb side
//! re-keys on a facts mismatch, resetting the settings to neutral
//! (the media_lane.rs way: the per-media lifetime riding the session's
//! own identity). Threading: the engine is the synchronous
//! single-writer (session.rs:9-16 — the host's `Engine::poll` call IS
//! the session thread), so the verb handler and the accept seams share
//! one thread; the shipped CLI modes (argv/REPL/`--control-stdio`) are
//! single-threaded run loops. A host that dispatches on one thread and
//! pumps on another (the desktop shell's possible shape) would need the
//! store hoisted into the consumer — recorded as the lane's followup
//! risk, not silently assumed away.
//!
//! # The verbs' contracts (spec.rs:347-430 — all class S)
//!
//! Class-S set-verbs answering the catalog's own applied payloads
//! (`AppliedAspectRatio`/`AppliedCrop`/`AppliedZoom`/`AppliedDelayMs`):
//! the applied read-back is the lane's own stored setting (what IS now
//! in effect); the execution evidence is the frame path above, not the
//! echoed value. Validation is typed, never clamped: zoom outside
//! `0.25..=4.0`, delays beyond ±60 000 ms, zero-extent crops and
//! zero-component ratios answer `invalid-argument`. No session answers
//! the family's `not-ready` (stage `session`), the media verbs' shape.

use std::cell::RefCell;
use std::sync::{Arc, Weak};

use commands::catalog::command::CommandResult;
use commands::catalog::types::{AspectRatioSpec, CropSpec};
use commands::{CommandError, ErrorCode, Stage};
use media_clock::NANO_BASE;
use media_types::frame::{AudioFrame, AudioLayout, FrameStorage, VideoFrame};
use media_types::packet::SharedBytes;
use media_types::time::{Stamp, Timestamp};

use crate::demux_host::MediaFacts;
use crate::host::CliHost;

/// The delay verbs' documented range (command.rs:208/:285 — "Signed
/// delay (ms), ±60 000").
const MAX_DELAY_MS: i64 = 60_000;

/// The zoom verb's product range (§2.7 — "display scaling, 0.25..=4.0").
const ZOOM_RANGE: (f32, f32) = (0.25, 4.0);

/// The lane's settings half — the per-session geometry/delay state the
/// five verbs write and the accept seams read (a `Copy` snapshot: the
/// accept path pays one thread-local read and one integer compare per
/// frame in the neutral case — no allocation, D-1 honored).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GeometrySettings {
    /// The active display-ratio override (`Default` = the track's own
    /// display ratio).
    pub aspect: AspectRatioSpec,
    /// The active source-rect crop (`None` = no crop).
    pub crop: CropSpec,
    /// The active display-scaling factor (`1.0` = identity).
    pub zoom: f32,
    /// The video limb's signed scheduling offset (ms).
    pub video_delay_ms: i64,
    /// The audio limb's signed scheduling offset (ms).
    pub audio_delay_ms: i64,
}

impl GeometrySettings {
    /// The neutral lane: no override of anything (every seam the lane
    /// touches answers the pre-lane behavior byte-identically).
    pub(crate) const NEUTRAL: GeometrySettings = GeometrySettings {
        aspect: AspectRatioSpec::Default,
        crop: CropSpec::None,
        zoom: 1.0,
        video_delay_ms: 0,
        audio_delay_ms: 0,
    };
}

/// The store itself: one entry per LIVE session — the session key (a
/// `Weak` to the session's facts allocation) plus that session's
/// settings. Private to this module — the halves speak through
/// [`configure`] / [`active_for`].
struct VideoLane {
    key: Weak<MediaFacts>,
    settings: GeometrySettings,
}

impl VideoLane {
    /// Whether this entry is keyed to THIS session's facts allocation —
    /// the identity both halves hold (the `Weak` upgrade is exact, so
    /// a freed-and-reused address never aliases a new session).
    fn keyed_to(&self, facts: &Arc<MediaFacts>) -> bool {
        self.key
            .upgrade()
            .is_some_and(|live| Arc::ptr_eq(&live, facts))
    }
}

thread_local! {
    /// The process's video geometry lane, one entry per live session
    /// allocation. The engine is single-session v0 and the CLI run
    /// modes are single-threaded (the module docs' threading note), so
    /// the vec holds one entry in every shipped posture; per-test
    /// isolation rides the thread itself (each test thread owns its
    /// own lane), and a second live allocation interleaving verbs on
    /// one thread still reads its OWN entry — the keying stays exact
    /// per allocation (the store tests pin this).
    static LANE: RefCell<Vec<VideoLane>> = RefCell::new(Vec::new());
}

/// Write the lane's settings for THIS session (the verb half): a NEW
/// entry — neutral first — when no entry names this session's facts,
/// then apply the edit. A closed session's entry dies with its facts
/// allocation (the prune below); the first verb of the next session
/// lands on a clean, neutral entry (the media_lane.rs reset shape
/// expressed through the session's own identity).
pub(crate) fn configure(facts: &Arc<MediaFacts>, edit: impl FnOnce(&mut GeometrySettings)) {
    LANE.with(|lane| {
        let mut lane = lane.borrow_mut();
        // The prune: dead keys (the freed facts allocations) never
        // alias a reused address later — they leave now.
        lane.retain(|entry| entry.key.upgrade().is_some());
        let found = lane.iter_mut().find(|entry| entry.keyed_to(facts));
        match found {
            Some(entry) => edit(&mut entry.settings),
            None => {
                let mut settings = GeometrySettings::NEUTRAL;
                edit(&mut settings);
                lane.push(VideoLane {
                    key: Arc::downgrade(facts),
                    settings,
                });
            }
        }
    });
}

/// Read the lane's settings for THIS session (the accept half): the
/// stored settings when an entry is keyed to this session's facts,
/// neutral otherwise. One thread-local read + one `Weak` probe per
/// frame — no allocation.
pub(crate) fn active_for(facts: &Arc<MediaFacts>) -> GeometrySettings {
    LANE.with(|lane| {
        lane.borrow()
            .iter()
            .find(|entry| entry.keyed_to(facts))
            .map(|entry| entry.settings)
            .unwrap_or(GeometrySettings::NEUTRAL)
    })
}

// ---------------------------------------------------------------------------
// The verb half (impl CliHost — the dispatch arms call these by name)
// ---------------------------------------------------------------------------

impl CliHost {
    /// The `video.set-aspect-ratio` verb (class S, §2.7): store the
    /// active display-ratio override for this session. The execution
    /// half re-derives the surface extent per frame (`Default` answers
    /// the processed frame's own size — the pre-lane behavior; an
    /// explicit ratio is height-preserving and the frame letter/
    /// pillarboxes into it through the renderer's own placement).
    ///
    /// # Errors
    /// No session (`not-ready`, stage `session`); a zero-component
    /// ratio (`invalid-argument`, stage `video-output` — a ratio needs
    /// both terms).
    pub(crate) fn video_set_aspect_ratio(
        &mut self,
        ratio: AspectRatioSpec,
    ) -> Result<CommandResult, CommandError> {
        let facts = live_facts(self)?;
        validate_ratio(ratio)?;
        configure(&facts, |settings| settings.aspect = ratio);
        Ok(CommandResult::AppliedAspectRatio { ratio })
    }

    /// The `video.set-crop` verb (class S, §2.7): store the source-rect
    /// crop. The execution half crops the decoded (converted RGBA)
    /// frames before the scheduler — a `Ratio` crops centered (never
    /// enlarging), a `Rect` is intersected with the frame (offsets may
    /// address outside it; a disjoint rect is the counted drop, never
    /// an error).
    ///
    /// # Errors
    /// No session (`not-ready`, stage `session`); a zero-extent
    /// rectangle or a zero-component ratio (`invalid-argument`, stage
    /// `video-output` — an empty crop is not a crop).
    pub(crate) fn video_set_crop(&mut self, crop: CropSpec) -> Result<CommandResult, CommandError> {
        let facts = live_facts(self)?;
        validate_crop(crop)?;
        configure(&facts, |settings| settings.crop = crop);
        Ok(CommandResult::AppliedCrop { crop })
    }

    /// The `video.set-zoom` verb (class S, §2.7): store the display
    /// scaling factor. The execution half resamples the decoded frames
    /// nearest-neighbor (video-engine carries no scaler — the report
    /// names this) and the display extent tracks the scaled frame; the
    /// identity at `1.0` is byte-identical passthrough.
    ///
    /// # Errors
    /// No session (`not-ready`, stage `session`); a factor outside
    /// `0.25..=4.0` (`invalid-argument`, stage `video-output`).
    pub(crate) fn video_set_zoom(&mut self, factor: f32) -> Result<CommandResult, CommandError> {
        let facts = live_facts(self)?;
        validate_zoom(factor)?;
        configure(&facts, |settings| settings.zoom = factor);
        Ok(CommandResult::AppliedZoom { factor })
    }

    /// The `video.set-delay` verb (class S, §2.7 — the atomic sync
    /// parameter): store the video limb's signed scheduling offset. The
    /// execution half shifts every video frame's PTS by the offset at
    /// the accept seam — a positive delay presents the frame exactly
    /// `delay_ms` later against the session clock.
    ///
    /// # Errors
    /// No session (`not-ready`, stage `session`); a delay beyond
    /// ±60 000 ms (`invalid-argument`, stage `video-output`).
    pub(crate) fn video_set_delay(&mut self, delay_ms: i64) -> Result<CommandResult, CommandError> {
        let facts = live_facts(self)?;
        validate_delay(Stage::VideoOutput, delay_ms)?;
        configure(&facts, |settings| settings.video_delay_ms = delay_ms);
        Ok(CommandResult::AppliedDelayMs { delay_ms })
    }

    /// The `audio.set-delay` verb (class S, §2.6 — the atomic sync
    /// parameter): store the audio limb's signed scheduling offset. The
    /// execution half shifts the null ring's content schedule — a
    /// positive delta inserts silence ahead of the staged future (the
    /// clock — the ring's own counter — runs through it, so the content
    /// lands exactly the offset later on the media timeline), a
    /// negative delta skips the offset of incoming samples.
    ///
    /// # Errors
    /// No session (`not-ready`, stage `session`); a delay beyond
    /// ±60 000 ms (`invalid-argument`, stage `audio-output`).
    pub(crate) fn audio_set_delay(&mut self, delay_ms: i64) -> Result<CommandResult, CommandError> {
        let facts = live_facts(self)?;
        validate_delay(Stage::AudioOutput, delay_ms)?;
        configure(&facts, |settings| settings.audio_delay_ms = delay_ms);
        Ok(CommandResult::AppliedDelayMs { delay_ms })
    }
}

/// The session's facts (the lane's key and the no-session gate) — the
/// media verbs' own family shape (`facts().ok_or_else`, host.rs's
/// cleared-on-close `facts`).
fn live_facts(host: &CliHost) -> Result<Arc<MediaFacts>, CommandError> {
    match host.facts() {
        Some(facts) => Ok(Arc::clone(facts)),
        None => Err(no_session_open()),
    }
}

/// The no-session refusal — the audio/media verb family's shape
/// (host.rs:1442): stage `session`, `not-ready`, the state truth.
fn no_session_open() -> CommandError {
    CommandError::new(Stage::Session, ErrorCode::NotReady, "no session open")
}

/// A zero-component ratio is not a ratio (§2.7's `AspectRatioSpec`
/// carries both terms) — refused typed, never clamped.
fn validate_ratio(ratio: AspectRatioSpec) -> Result<(), CommandError> {
    if let AspectRatioSpec::Ratio { w, h } = ratio
        && (w == 0 || h == 0)
    {
        return Err(CommandError::new(
            Stage::VideoOutput,
            ErrorCode::InvalidArgument,
            format!("an aspect ratio needs both terms non-zero: {w}:{h}"),
        ));
    }
    Ok(())
}

/// A zero-extent crop rectangle (or a zero-component crop ratio) has no
/// visible region at all — refused typed, never applied as an empty
/// crop.
fn validate_crop(crop: CropSpec) -> Result<(), CommandError> {
    let zero = match crop {
        CropSpec::None => false,
        CropSpec::Ratio { w, h } => w == 0 || h == 0,
        CropSpec::Rect { w, h, .. } => w == 0 || h == 0,
    };
    if zero {
        return Err(CommandError::new(
            Stage::VideoOutput,
            ErrorCode::InvalidArgument,
            format!("a crop needs a non-zero extent: {crop:?}"),
        ));
    }
    Ok(())
}

/// The zoom verb's product range (§2.7: "display scaling,
/// `0.25..=4.0`") — refused typed outside it (NaN compares outside
/// every range, so it refuses too, never a clamp).
fn validate_zoom(factor: f32) -> Result<(), CommandError> {
    if ZOOM_RANGE.0 <= factor && factor <= ZOOM_RANGE.1 {
        return Ok(());
    }
    Err(CommandError::new(
        Stage::VideoOutput,
        ErrorCode::InvalidArgument,
        format!("zoom factor must be within 0.25..=4.0: {factor}"),
    ))
}

/// The delay verbs' documented range (command.rs: "Signed delay (ms),
/// ±60 000") — refused typed beyond it, at the calling verb's own stage.
fn validate_delay(stage: Stage, delay_ms: i64) -> Result<(), CommandError> {
    if delay_ms.unsigned_abs() <= MAX_DELAY_MS.unsigned_abs() {
        return Ok(());
    }
    Err(CommandError::new(
        stage,
        ErrorCode::InvalidArgument,
        format!("a delay must be within ±60 000 ms: {delay_ms}"),
    ))
}

// ---------------------------------------------------------------------------
// The pure geometry half (the accept seams' helpers — all integer math,
// no allocation beyond the frame's own resized buffer)
// ---------------------------------------------------------------------------

/// The crop's visible region in frame pixels (top-left origin).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CropPlan {
    /// No crop (the spec's `None`).
    None,
    /// The visible region: a rectangle inside the frame.
    Rect {
        /// Left edge.
        x: u32,
        /// Top edge.
        y: u32,
        /// Region width.
        width: u32,
        /// Region height.
        height: u32,
    },
    /// The region holds no pixel (a fully disjoint rectangle) — the
    /// caller's counted drop, never an error (the pre-scheduler crop
    /// cannot surface the renderer's present-path `CropEmpty` as a
    /// decode failure; the drop-and-count is the scheduler's own
    /// unschedulable discipline).
    Empty,
}

/// Resolve the crop's visible region against a frame of `size`: a
/// `Ratio` crops centered to the ratio (never enlarging — the
/// params.rs `crop_to_ratio` semantics, reimplemented here because the
/// renderer's own helper is private to its crate); a `Rect` is
/// intersected with the frame (offsets may address outside it).
#[must_use = "the plan decides the frame's visible extent"]
pub(crate) fn crop_plan(size: (u32, u32), crop: CropSpec) -> CropPlan {
    let width = u64::from(size.0);
    let height = u64::from(size.1);
    match crop {
        CropSpec::None => CropPlan::None,
        CropSpec::Ratio { w: rw, h: rh } => {
            if rw == 0 || rh == 0 || width == 0 || height == 0 {
                // A degenerate ratio is refused at set time; a
                // degenerate frame is the decoder's own corruption —
                // neither has a visible region.
                return CropPlan::Empty;
            }
            let (region_w, region_h) = if width * u64::from(rh) > u64::from(rw) * height {
                // Too wide for the ratio: narrow the width, centered.
                let narrowed = round_div(height * u64::from(rw), u64::from(rh)).min(width);
                (narrowed, height)
            } else {
                // Too tall (or exact): narrow the height, centered.
                let narrowed = round_div(width * u64::from(rh), u64::from(rw)).min(height);
                (width, narrowed)
            };
            centered(width, height, region_w, region_h)
        }
        CropSpec::Rect { x, y, w: cw, h: ch } => {
            // The intersection of [x, x+cw) × [y, y+ch) with the frame
            // (i64 offsets: a rect may address outside the frame; the
            // intersection is the visible region).
            let x0 = x.clamp(0, width as i64) as u64;
            let y0 = y.clamp(0, height as i64) as u64;
            let x1 = x.saturating_add(cw as i64).clamp(0, width as i64) as u64;
            let y1 = y.saturating_add(ch as i64).clamp(0, height as i64) as u64;
            if x1 <= x0 || y1 <= y0 {
                return CropPlan::Empty;
            }
            CropPlan::Rect {
                x: x0 as u32,
                y: y0 as u32,
                width: (x1 - x0) as u32,
                height: (y1 - y0) as u32,
            }
        }
    }
}

/// The centered `(region_w × region_h)` rectangle inside `width ×
/// height` (the ratio crop's placement).
fn centered(width: u64, height: u64, region_w: u64, region_h: u64) -> CropPlan {
    CropPlan::Rect {
        x: ((width - region_w) / 2) as u32,
        y: ((height - region_h) / 2) as u32,
        width: region_w as u32,
        height: region_h as u32,
    }
}

/// `a / b` rounded to nearest, ties away from zero (both positive).
fn round_div(a: u64, b: u64) -> u64 {
    (a + b / 2) / b
}

/// Crop one converted RGBA-family frame to the plan — the frame's own
/// rows copied into the visible extent (the output is never larger
/// than the input; `None` is the empty region, the caller's counted
/// drop). A storage shorter than the frame's declared extent passes
/// through untouched (the renderer's own size-match refusal owns that
/// corruption — surfacing it here would pre-empt the present path's
/// degrade discipline).
#[must_use = "None is the empty crop — the caller must count the drop"]
pub(crate) fn crop_frame(frame: VideoFrame, plan: CropPlan) -> Option<VideoFrame> {
    match plan {
        CropPlan::None => Some(frame),
        CropPlan::Empty => None,
        CropPlan::Rect {
            x,
            y,
            width,
            height,
        } => {
            let (frame_w, frame_h) = (frame.size.0 as u64, frame.size.1 as u64);
            let bytes = match &frame.data {
                FrameStorage::Cpu(bytes) => bytes,
                FrameStorage::OpaqueHandle(_) => {
                    // Hardware frames never reach this site (the
                    // conversion above refuses them first) — the
                    // passthrough keeps the contract total.
                    return Some(frame);
                }
            };
            let data = bytes.as_slice();
            if (data.len() as u64) < frame_w * frame_h * 4 {
                return Some(frame);
            }
            let stride = (frame_w * 4) as usize;
            let x_bytes = (u64::from(x) * 4) as usize;
            let mut cropped = Vec::with_capacity((width as usize) * (height as usize) * 4);
            for row in 0..height as usize {
                let base = (y as usize + row) * stride + x_bytes;
                let row_bytes = &data[base..base + width as usize * 4];
                cropped.extend_from_slice(row_bytes);
            }
            Some(VideoFrame {
                size: (width, height),
                data: FrameStorage::Cpu(SharedBytes::from_vec(cropped)),
                ..frame
            })
        }
    }
}

/// Nearest-neighbor software scaling of one converted RGBA-family
/// frame by `factor` (video-engine carries no scaler — the report
/// names this; the pure software resample is the honest v0 subset).
/// The identity at `1.0` returns the frame byte-identical; the output
/// extent is the rounded source extent × factor (both axes, ≥ 1 px),
/// and each destination pixel samples the nearest source pixel —
/// `(dst_i * src_len) / dst_len` per axis, the standard nearest map.
#[must_use = "the scaled frame replaces the source — nothing else carries it"]
pub(crate) fn scale_frame_nearest(frame: VideoFrame, factor: f32) -> VideoFrame {
    if factor == 1.0 || frame.size.0 == 0 || frame.size.1 == 0 {
        return frame;
    }
    let (src_w, src_h) = (frame.size.0 as u64, frame.size.1 as u64);
    let dst_w = ((src_w as f64) * f64::from(factor))
        .round()
        .clamp(1.0, (src_w * 4) as f64) as u64;
    let dst_h = ((src_h as f64) * f64::from(factor))
        .round()
        .clamp(1.0, (src_h * 4) as f64) as u64;
    let bytes = match &frame.data {
        FrameStorage::Cpu(bytes) => bytes,
        FrameStorage::OpaqueHandle(_) => return frame,
    };
    let data = bytes.as_slice();
    if (data.len() as u64) < src_w * src_h * 4 {
        return frame;
    }
    let mut scaled = Vec::with_capacity((dst_w * dst_h * 4) as usize);
    for dst_y in 0..dst_h {
        let src_y = dst_y * src_h / dst_h;
        for dst_x in 0..dst_w {
            let src_x = dst_x * src_w / dst_w;
            let base = (src_y * src_w + src_x) as usize * 4;
            scaled.extend_from_slice(&data[base..base + 4]);
        }
    }
    VideoFrame {
        size: (dst_w as u32, dst_h as u32),
        data: FrameStorage::Cpu(SharedBytes::from_vec(scaled)),
        ..frame
    }
}

/// The presentation display extent the lane derives for a (processed)
/// frame size under the aspect setting: the frame's own size under
/// `Default` (the pre-lane derivation — the surface extent built from
/// the frame's size), or the ratio override applied height-preserving
/// (the display's height is the frame's; its width carries the forced
/// ratio — the frame letter/pillarboxes into it through the renderer's
/// own `Fit` placement, the honest VLC subset for a headless surface
/// whose extent IS the display).
#[must_use = "the accept seam sizes the surface from this"]
pub(crate) fn display_extent(size: (u32, u32), aspect: AspectRatioSpec) -> (u32, u32) {
    match aspect {
        AspectRatioSpec::Default => size,
        AspectRatioSpec::Ratio { w, h } => {
            if size.1 == 0 || w == 0 || h == 0 {
                // Degenerate inputs (refused at set time / the
                // decoder's own corruption) answer the frame's own
                // size — never a fabricated extent.
                return size;
            }
            let width = round_div(u64::from(size.1) * u64::from(w), u64::from(h))
                .clamp(1, u64::from(u32::MAX));
            (width as u32, size.1)
        }
    }
}

/// The frame-level geometry application — crop then zoom (the source
/// rectangle first, the display scaling second, VLC's order), the
/// neutral lane passing the frame through byte-identical. `None` is
/// the empty crop region (the caller's counted drop).
#[must_use = "None is the empty crop — the caller must count the drop"]
pub(crate) fn apply_frame_geometry(
    frame: VideoFrame,
    settings: &GeometrySettings,
) -> Option<VideoFrame> {
    let plan = crop_plan(frame.size, settings.crop);
    let cropped = crop_frame(frame, plan)?;
    Some(scale_frame_nearest(cropped, settings.zoom))
}

/// Shift one video frame's presentation timestamp by the signed
/// scheduling offset (the `video.set-delay` execution half): the
/// stamp is converted to the clock's nanosecond base, offset, and
/// restamped — the scheduler's own PTS comparison then presents the
/// frame exactly the offset later (or earlier) against the session
/// clock. A missing stamp is untouched (the scheduler infers those
/// from the stream's continuation — there is no stamped slot to
/// shift); an unconvertible stamp is left for the scheduler's own
/// `UnschedulablePts` discipline.
#[must_use = "the shifted frame replaces the source"]
pub(crate) fn delay_video_pts(frame: VideoFrame, delay_ms: i64) -> VideoFrame {
    if delay_ms == 0 {
        return frame;
    }
    match shift_stamp(frame.pts, delay_ms.saturating_mul(1_000_000)) {
        Some(shifted) => VideoFrame {
            pts: shifted,
            ..frame
        },
        // A missing or unconvertible stamp: no stamped slot to shift —
        // the frame flows on its own stamp (the scheduler's inference
        // or its own `UnschedulablePts` discipline owns it).
        None => frame,
    }
}

/// The sample instants of `delta_ms` at `rate_hz`, rounded to nearest
/// (the ms→samples conversion at the wire's own granularity; a
/// degenerate rate answers zero — no shift a broken rate can size).
#[must_use = "the caller sizes its silence/skip budget from this"]
pub(crate) fn delay_samples_at_rate(delta_ms: i64, rate_hz: u32) -> u64 {
    if delta_ms <= 0 || rate_hz == 0 {
        return 0;
    }
    round_div(
        u64::try_from(delta_ms).unwrap_or(u64::MAX) * u64::from(rate_hz),
        1_000,
    )
}

/// Skip `skip_instants` of incoming audio head-first: the returned
/// frame is the staged remainder (its own PTS advanced by exactly the
/// skipped duration), `None` when the whole frame was consumed (the
/// caller drops it — the skip's own discipline, the counted drop the
/// report carries). The second element is the instants actually
/// skipped (whole frames drop whole; a partial frame trims its head —
/// interleaved and planar layouts alike).
pub(crate) fn skip_audio_head(frame: &AudioFrame, skip_instants: u64) -> (Option<AudioFrame>, u64) {
    let sample_bytes = u64::from(frame.format.sample.bytes_per_sample());
    let channels = u64::from(frame.format.channels);
    if skip_instants == 0 || sample_bytes == 0 || channels == 0 {
        return (Some(frame.clone()), 0);
    }
    let frame_bytes = channels * sample_bytes;
    let instants = match frame.format.frames_in(frame.samples.len()) {
        Some(instants) => instants,
        None => {
            // Not a whole number of frames — the decode boundary's own
            // corruption; the skip cannot size it, so it stages as-is.
            return (Some(frame.clone()), 0);
        }
    };
    if instants == 0 {
        return (Some(frame.clone()), 0);
    }
    let take = skip_instants.min(instants);
    // The whole frame consumed answers no remainder frame (the accept
    // seam stages nothing) and the full count — the skip's own
    // `(None, instants)` contract its tests pin.
    if take == instants {
        return (None, take);
    }
    let data = frame.samples.as_slice();
    let trimmed: Vec<u8> = match frame.format.layout {
        AudioLayout::Interleaved => {
            let head = (take * frame_bytes) as usize;
            data[head..].to_vec()
        }
        AudioLayout::Planar => {
            // One plane per channel, concatenated: trim each plane's
            // head by the skipped instants.
            let plane_len = (instants * sample_bytes) as usize;
            let head = (take * sample_bytes) as usize;
            let mut out = Vec::with_capacity((instants - take) as usize * frame_bytes as usize);
            for plane in 0..channels as usize {
                let base = plane * plane_len;
                out.extend_from_slice(&data[base + head..base + plane_len]);
            }
            out
        }
    };
    let skipped = take;
    // The remainder's own PTS advanced by exactly the skipped duration
    // (a missing stamp keeps its own — there is no slot to move).
    let pts =
        shift_stamp(frame.pts, samples_to_ns(skipped, frame.format.rate)).unwrap_or(frame.pts);
    (
        Some(AudioFrame {
            samples: SharedBytes::from_vec(trimmed),
            pts,
            ..frame.clone()
        }),
        skipped,
    )
}

/// A stamp shifted by whole nanoseconds (saturating; a missing or
/// unconvertible stamp answers unchanged — there is no stamped slot to
/// shift).
fn shift_stamp(stamp: Stamp, delta_ns: i64) -> Option<Stamp> {
    let Stamp::Present(ts) = stamp else {
        return None;
    };
    let ns = ts.convert(&NANO_BASE).ok()?;
    let shifted = ns.ticks.saturating_add(delta_ns);
    Some(Stamp::Present(Timestamp::new(shifted, NANO_BASE)))
}

/// `instants / rate` in whole nanoseconds (rounded to nearest; a
/// degenerate rate answers zero — never a fabricated duration).
fn samples_to_ns(instants: u64, rate_hz: u32) -> i64 {
    if rate_hz == 0 {
        return 0;
    }
    i64::try_from(round_div(instants * 1_000_000_000, u64::from(rate_hz))).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use media_types::frame::{AudioFormat, ColorDescription, PixelFormat, SampleFormat};
    use testkit::Must;

    /// A minimal RGBA frame with per-pixel identity bytes (pixel =
    /// (x, y, 255, 255) — every cropped/scaled assertion reads exact
    /// pixels back).
    fn rgba_frame(width: u32, height: u32) -> VideoFrame {
        let mut data = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                data.extend_from_slice(&[x as u8, y as u8, 255, 255]);
            }
        }
        VideoFrame {
            format: PixelFormat::Rgba8,
            size: (width, height),
            data: FrameStorage::Cpu(SharedBytes::from_vec(data)),
            pts: Stamp::Present(Timestamp::from_parts(0, 1, 1_000).must()),
            color: ColorDescription::BT709_LIMITED,
            interlaced: false,
            generation: media_types::GenerationId::FIRST,
        }
    }

    /// A facts value for the store tests only (the identity the keying
    /// reads — the fields carry nothing).
    fn empty_facts() -> Arc<MediaFacts> {
        Arc::new(MediaFacts {
            tracks: Vec::new(),
            facts: Vec::new(),
            container: String::new(),
            chapters: Vec::new(),
        })
    }

    /// The store's per-session keying: a second session's facts re-key
    /// clean (the media_lane reset shape through the session's own
    /// identity) and never observes the first session's settings.
    #[test]
    fn the_store_is_keyed_per_session_and_rekeys_neutral() {
        let first = empty_facts();
        let second = empty_facts();
        configure(&first, |settings| {
            settings.crop = CropSpec::Rect {
                x: 0,
                y: 0,
                w: 2,
                h: 2,
            };
            settings.zoom = 2.0;
        });
        let active = active_for(&first);
        assert_eq!(active.zoom, 2.0, "the keyed session reads its settings");
        assert_ne!(active.crop, CropSpec::None);
        // A different session's facts read NEUTRAL — never the first
        // session's geometry.
        assert_eq!(active_for(&second), GeometrySettings::NEUTRAL);
        // The second session's first verb re-keys (resetting to
        // neutral first — the first session's crop/zoom die with it).
        configure(&second, |settings| settings.video_delay_ms = 100);
        assert_eq!(active_for(&second).crop, CropSpec::None);
        assert_eq!(active_for(&second).zoom, 1.0);
        assert_eq!(active_for(&second).video_delay_ms, 100);
        // And the first session — keyed to a live allocation — still
        // reads its own settings (two hosts interleaving verbs on one
        // thread is outside the engine's single-session posture, but
        // the keying itself stays exact per allocation).
        assert_eq!(active_for(&first).zoom, 2.0);
    }

    /// The neutral lane passes frames through byte-identically (the
    /// passthrough contract the neutral-defaults test pins end to end).
    #[test]
    fn neutral_settings_pass_frames_through_unchanged() {
        let frame = rgba_frame(4, 2);
        let processed = apply_frame_geometry(frame.clone(), &GeometrySettings::NEUTRAL).must();
        assert_eq!(processed, frame, "neutral = byte-identical passthrough");
        assert_eq!(
            delay_video_pts(frame.clone(), 0),
            frame,
            "zero delay = the stamp untouched"
        );
    }

    /// The crop plan: the rect intersection (offsets may address
    /// outside), the centered ratio crop, and the empty region.
    #[test]
    fn crop_plan_intersects_rects_and_crops_ratios_centered() {
        use CropPlan::*;
        // The exact inside rect flows through.
        assert_eq!(
            crop_plan(
                (320, 240),
                CropSpec::Rect {
                    x: 40,
                    y: 30,
                    w: 160,
                    h: 120,
                },
            ),
            Rect {
                x: 40,
                y: 30,
                width: 160,
                height: 120
            }
        );
        // A rect addressing outside the frame intersects.
        assert_eq!(
            crop_plan(
                (320, 240),
                CropSpec::Rect {
                    x: -50,
                    y: -50,
                    w: 100,
                    h: 100,
                },
            ),
            Rect {
                x: 0,
                y: 0,
                width: 50,
                height: 50
            }
        );
        // A fully disjoint rect holds no pixel.
        assert_eq!(
            crop_plan(
                (320, 240),
                CropSpec::Rect {
                    x: 500,
                    y: 500,
                    w: 10,
                    h: 10,
                },
            ),
            Empty
        );
        // A 16:9 ratio crop of 4:3 narrows the height, centered — the
        // params.rs reference rectangle (320×240 → 320×180 at y 30).
        assert_eq!(
            crop_plan((320, 240), CropSpec::Ratio { w: 16, h: 9 }),
            Rect {
                x: 0,
                y: 30,
                width: 320,
                height: 180
            }
        );
        // A too-wide frame for the ratio narrows the width, centered.
        assert_eq!(
            crop_plan((320, 240), CropSpec::Ratio { w: 4, h: 3 }),
            Rect {
                x: 0,
                y: 0,
                width: 320,
                height: 240
            }
        );
    }

    /// The frame crop slices the exact RGBA rows.
    #[test]
    fn crop_frame_slices_the_exact_rows() {
        let frame = rgba_frame(4, 2);
        let cropped = crop_frame(
            frame,
            CropPlan::Rect {
                x: 1,
                y: 0,
                width: 2,
                height: 1,
            },
        )
        .must();
        assert_eq!(cropped.size, (2, 1));
        assert_eq!(
            cropped.data,
            FrameStorage::Cpu(SharedBytes::from_vec(vec![
                1, 0, 255, 255, // (1, 0)
                2, 0, 255, 255, // (2, 0)
            ]))
        );
    }

    /// The nearest-neighbor scaler: identity at 1.0, the exact
    /// doubling of a 2×2 grid, and a downsampling half.
    #[test]
    fn scale_frame_nearest_doubles_and_halves_exactly() {
        let frame = rgba_frame(2, 2);
        assert_eq!(scale_frame_nearest(frame.clone(), 1.0), frame);
        let doubled = scale_frame_nearest(frame.clone(), 2.0);
        assert_eq!(doubled.size, (4, 4), "2×2 doubled is 4×4");
        let data = match doubled.data {
            FrameStorage::Cpu(bytes) => bytes,
            FrameStorage::OpaqueHandle(_) => unreachable!("software frames stay CPU"),
        };
        // Every source pixel becomes a 2×2 block of itself.
        for block_y in 0..2u8 {
            for block_x in 0..2u8 {
                for dy in 0..2usize {
                    for dx in 0..2usize {
                        let index =
                            ((block_y as usize * 2 + dy) * 4 + block_x as usize * 2 + dx) * 4;
                        assert_eq!(
                            &data.as_slice()[index..index + 2],
                            &[block_x, block_y][..],
                            "every source pixel becomes its own 2×2 block"
                        );
                    }
                }
            }
        }
        let halved = scale_frame_nearest(frame, 0.5);
        assert_eq!(halved.size, (1, 1), "2×2 halved is 1×1 (rounded)");
        let data = match halved.data {
            FrameStorage::Cpu(bytes) => bytes,
            FrameStorage::OpaqueHandle(_) => unreachable!("software frames stay CPU"),
        };
        assert_eq!(
            &data.as_slice()[..2],
            &[0u8, 0][..],
            "the (0,0) source pixel"
        );
    }

    /// The display extent: `Default` answers the frame's own size, the
    /// ratio override is height-preserving (the 427×240 16:9 display
    /// of a 320×240 frame the integration suite pins).
    #[test]
    fn display_extent_is_height_preserving_under_a_ratio() {
        assert_eq!(
            display_extent((320, 240), AspectRatioSpec::Default),
            (320, 240)
        );
        assert_eq!(
            display_extent((320, 240), AspectRatioSpec::Ratio { w: 16, h: 9 }),
            (427, 240),
            "round(240 × 16 / 9) = 427"
        );
        assert_eq!(
            display_extent((320, 240), AspectRatioSpec::Ratio { w: 4, h: 3 }),
            (320, 240),
            "the track's own ratio answers its own size"
        );
    }

    /// The delay conversions: the PTS shift on the nanosecond base and
    /// the ms→instants arithmetic at the fixtures' rates.
    #[test]
    fn delay_conversions_are_exact() {
        let one_second = Stamp::Present(Timestamp::from_parts(90_000, 1, 90_000).must());
        let shifted = shift_stamp(one_second, 250_000_000).must();
        let ns = shifted.timestamp().must().convert(&NANO_BASE).must();
        assert_eq!(ns.ticks, 1_250_000_000, "1 s + 250 ms on the clock base");
        // The delay shifts backward too.
        let back = shift_stamp(one_second, -500_000_000).must();
        let ns = back.timestamp().must().convert(&NANO_BASE).must();
        assert_eq!(ns.ticks, 500_000_000);
        // A missing stamp has no slot to shift.
        assert!(shift_stamp(Stamp::Missing, 250_000_000).is_none());
        // The fixture's own arithmetic: 250 ms at 44 100 Hz is exactly
        // 11 025 instants; 100 ms is 4 410.
        assert_eq!(delay_samples_at_rate(250, 44_100), 11_025);
        assert_eq!(delay_samples_at_rate(100, 44_100), 4_410);
        assert_eq!(delay_samples_at_rate(0, 44_100), 0);
        assert_eq!(
            delay_samples_at_rate(-100, 44_100),
            0,
            "negative deltas size separately"
        );
    }

    /// The audio skip: interleaved and planar heads trim exactly, a
    /// whole frame consumes whole, and the remainder's PTS advances by
    /// the skipped duration.
    #[test]
    fn skip_audio_head_trims_interleaved_and_planar() {
        let format = AudioFormat {
            sample: SampleFormat::S16,
            channels: 2,
            layout: AudioLayout::Interleaved,
            rate: 44_100,
        };
        let frame = AudioFrame {
            format,
            samples: SharedBytes::from_vec(vec![
                1, 0, 1, 0, // instant 0: (L=1, R=1)
                2, 0, 2, 0, // instant 1
                3, 0, 3, 0, // instant 2
            ]),
            pts: Stamp::Present(Timestamp::from_parts(0, 1, 44_100).must()),
            duration: None,
            generation: media_types::GenerationId::FIRST,
        };
        let (trimmed, skipped) = skip_audio_head(&frame, 1);
        assert_eq!(skipped, 1);
        let trimmed = trimmed.must();
        assert_eq!(
            trimmed.samples.as_slice(),
            &[2, 0, 2, 0, 3, 0, 3, 0],
            "the head instant is gone"
        );
        // The PTS advanced by one instant at 44.1 kHz: ~22 675 ns.
        let ns = trimmed
            .pts
            .timestamp()
            .must()
            .convert(&NANO_BASE)
            .must()
            .ticks;
        assert_eq!(ns, round_div(1_000_000_000, 44_100) as i64);
        // A skip covering the whole frame consumes it whole.
        let (none, skipped) = skip_audio_head(&frame, 3);
        assert_eq!(skipped, 3);
        assert!(none.is_none(), "the whole frame is consumed");
        // A planar layout trims each plane's head.
        let planar = AudioFrame {
            format: AudioFormat {
                layout: AudioLayout::Planar,
                ..format
            },
            samples: SharedBytes::from_vec(vec![
                1, 0, 2, 0, 3, 0, // L plane
                4, 0, 5, 0, 6, 0, // R plane
            ]),
            ..frame.clone()
        };
        let (trimmed, skipped) = skip_audio_head(&planar, 1);
        assert_eq!(skipped, 1);
        assert_eq!(
            trimmed.must().samples.as_slice(),
            &[2, 0, 3, 0, 5, 0, 6, 0],
            "each plane loses its head sample"
        );
    }

    /// The validations: the ranges refuse typed, never clamp.
    #[test]
    fn validations_refuse_out_of_range_typed() {
        assert!(validate_zoom(0.25).is_ok());
        assert!(validate_zoom(4.0).is_ok());
        for bad in [0.24, 4.01, f32::NAN] {
            assert!(validate_zoom(bad).is_err(), "{bad} must refuse");
        }
        assert!(validate_delay(Stage::VideoOutput, 60_000).is_ok());
        assert!(validate_delay(Stage::VideoOutput, -60_000).is_ok());
        for bad in [60_001, -60_001] {
            assert!(
                validate_delay(Stage::VideoOutput, bad).is_err(),
                "{bad} must refuse"
            );
        }
        assert!(validate_ratio(AspectRatioSpec::Default).is_ok());
        assert!(validate_ratio(AspectRatioSpec::Ratio { w: 16, h: 9 }).is_ok());
        assert!(validate_ratio(AspectRatioSpec::Ratio { w: 0, h: 9 }).is_err());
        assert!(validate_crop(CropSpec::None).is_ok());
        assert!(validate_crop(CropSpec::Ratio { w: 16, h: 9 }).is_ok());
        assert!(
            validate_crop(CropSpec::Rect {
                x: 0,
                y: 0,
                w: 0,
                h: 10,
            })
            .is_err()
        );
        assert!(
            validate_crop(CropSpec::Rect {
                x: 0,
                y: 0,
                w: 10,
                h: 0,
            })
            .is_err()
        );
    }
}
