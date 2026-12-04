//! The colors-adjust settings consumer (feature row
//! `vfeat-colors-adjust` — REALITY-RESCORE §4 row 129's UNREACHABLE
//! verdict, FX14-A03, a re-land of a lost session): the five
//! `video.*` picture keys — `video.hue`, `video.brightness`,
//! `video.contrast`, `video.saturation`, `video.gamma` (the w26.f01
//! seed rows, `schemas/settings.toml:865-932`) — drive the engine's
//! real [`AdjustParams`] (video-engine `adjust.rs`, the adjust
//! filter's engine-side model): read once per session open through
//! the host's own settings seam, applied to every decoded
//! (converted) RGBA frame at the accept seam. The verdict's defect
//! was exactly this missing consumer — the adjust MATH shipped with
//! no settings-driven user of it, so the five keys answered nothing
//! at any session open.
//!
//! # The two halves (the FX14-A04 lane pattern)
//!
//! - **open half** ([`CliHost::adjust_state_from_settings`] +
//!   [`configure`]): the five keys read through
//!   [`CliHost::setting_get`] — the screenshot lane's own settings
//!   seam (stored value or schema default) — mapped into the engine
//!   domain, validated through [`AdjustParams::new`] (the ONE
//!   validator: the ranges live only at that call site), keyed to
//!   THIS session's [`MediaFacts`] allocation.
//! - **frame half** ([`apply_to`], the accept seam in
//!   [`crate::pipeline_host`]): after the I420→RGBA conversion,
//!   before the subtitle compositing — picture adjustments belong to
//!   the video, not the overlay glyphs (the order VLC's adjust filter
//!   takes ahead of subpicture blending). The neutral vector is the
//!   byte-identical passthrough: one thread-local probe, no float
//!   conversion, no row materialization.
//!
//! # The mapping (the seed's percent domain → the engine's floats)
//!
//! | key                | seed (int)  | neutral | engine field         |
//! |--------------------|-------------|---------|----------------------|
//! | `video.brightness` | `0..200`    | `100`   | `0.0..=2.0` (×1/100) |
//! | `video.contrast`   | `0..200`    | `100`   | `0.0..=2.0` (×1/100) |
//! | `video.saturation` | `0..300`    | `100`   | `0.0..=3.0` (×1/100) |
//! | `video.hue`        | `-180..180` | `0`     | `−180..=180` (degrees, verbatim) |
//! | `video.gamma`      | `0..1000`   | `100`   | `0.1..=10.0` (×1/100) |
//!
//! The four ×1/100 domains coincide with the engine's own; the gamma
//! seed's lower end (`0` → γ `0.0`) sits BELOW the engine's `0.1`
//! floor — the one seed-in-range, engine-out-of-range value.
//! [`AdjustParams::new`] refuses that vector and the lane answers
//! identity with the typed error recorded
//! ([`AdjustRefusal::Engine`]) — never a silent clamp to `0.1`, never
//! a fabricated param; the four siblings' intent falls with the
//! vector (per-key salvage is a recorded followup, not smuggled in
//! here).
//!
//! # Honest delimits (the report carries the same four)
//!
//! - **No adjust verbs exist** — the catalog carries no
//!   `video.set-adjust` id (the REALITY-RESCORE's own rows 129/226
//!   wording; rg over `crates/commands` = no adjust verb): this lane
//!   is the SETTINGS consumer alone; a verb surface is the catalog's
//!   followup, not this lane's.
//! - **The read is the open-time snapshot** (the assignment's own
//!   seam, "at session open"): a `config.set-setting` mid-session
//!   lands at the NEXT open — the live re-read is a recorded
//!   followup.
//! - **Threading**: the geometry lane's own note — the engine is the
//!   synchronous single-writer (the host's `Engine::poll` call IS the
//!   session thread) and the CLI run modes are single-threaded run
//!   loops, so the open-time write and the accept-time reads share
//!   one thread; a host that dispatches on one thread and pumps on
//!   another would need the store hoisted into the consumer.
//! - **The lane store is per-session** (keyed by a [`Weak`] to the
//!   session's facts allocation): a closed session's state dies with
//!   its allocation, so the next media's frames are never served a
//!   leaked picture.
//!
//! # Never
//!
//! Allocation on the neutral path, panics, `unsafe`, silent clamps
//! of a control value.

use std::cell::RefCell;
use std::sync::{Arc, Weak};

use commands::catalog::types::SettingValue;
use media_types::frame::{FrameStorage, VideoFrame};
use media_types::packet::SharedBytes;
use video_engine::{AdjustError, AdjustParams};

use crate::demux_host::MediaFacts;
use crate::host::CliHost;

/// The keys' settings area (the seed's `video` screen).
const AREA: &str = "video";

/// The five picture keys as (full path for the refusal naming, bare
/// key for the host's settings seam) pairs — the mapping table's own
/// order (brightness, contrast, saturation, hue, gamma).
const KEYS: [(&'static str, &'static str); 5] = [
    ("video.brightness", "brightness"),
    ("video.contrast", "contrast"),
    ("video.saturation", "saturation"),
    ("video.hue", "hue"),
    ("video.gamma", "gamma"),
];

/// The lane's per-session truth: the engine-validated params the frame
/// path applies, plus the typed refusal when the five keys' mapped
/// vector could not take effect (identity is in effect then — the
/// refusal says why, it never lies about what was asked).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct AdjustState {
    /// The params in effect (identity when refused).
    pub params: AdjustParams,
    /// Why the mapped vector did not take effect, when it did not.
    pub refusal: Option<AdjustRefusal>,
}

/// Why a session's adjust answered identity despite non-neutral
/// intent — recorded, never silently clamped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum AdjustRefusal {
    /// The engine's validator refused the mapped vector. The one
    /// seed-in-range case: `video.gamma` at the seed's lower end `0`
    /// maps to γ `0.0`, below the engine's own `0.1` floor.
    Engine(AdjustError),
    /// A key the schema does not know (seed drift) — never an
    /// invented value for it (the lane's drift guard).
    UnknownKey(&'static str),
    /// A stored value of the wrong wire shape (the schema says int).
    Shape(&'static str),
}

/// The all-neutral state (no refusal).
fn neutral_state() -> AdjustState {
    AdjustState {
        params: AdjustParams::NEUTRAL,
        refusal: None,
    }
}

/// The store itself: the session key plus the state. Private to this
/// module — the halves speak through [`configure`] /
/// [`active_for`] / [`apply_to`].
struct ColorsLane {
    key: Weak<MediaFacts>,
    state: AdjustState,
}

thread_local! {
    /// The process's one colors-adjust lane (the module docs'
    /// threading note: the engine's single-writer poll IS the session
    /// thread and the CLI run modes are single-threaded run loops;
    /// per-test isolation rides the test's own thread).
    static LANE: RefCell<ColorsLane> = RefCell::new(ColorsLane {
        key: Weak::new(),
        state: neutral_state(),
    });
}

impl ColorsLane {
    /// Whether the store is keyed to THIS session's facts allocation —
    /// the identity both halves hold (the `Weak` upgrade is exact, so
    /// a freed-and-reused address never aliases a new session).
    fn keyed_to(&self, facts: &Arc<MediaFacts>) -> bool {
        self.key
            .upgrade()
            .is_some_and(|live| Arc::ptr_eq(&live, facts))
    }
}

/// Write the lane's state for THIS session (the open half — host.rs's
/// `open_session` is the one caller): a store keyed to another (or
/// no) session re-keys; the closed session's state dies with its
/// facts allocation, so the next open lands clean.
pub(crate) fn configure(facts: &Arc<MediaFacts>, state: AdjustState) {
    LANE.with(|lane| {
        let mut lane = lane.borrow_mut();
        if !lane.keyed_to(facts) {
            lane.key = Arc::downgrade(facts);
        }
        lane.state = state;
    });
}

/// The params in effect for THIS session (the accept half's read):
/// the stored state when the store is keyed to this session's facts,
/// identity otherwise.
pub(crate) fn active_for(facts: &Arc<MediaFacts>) -> AdjustParams {
    LANE.with(|lane| {
        let lane = lane.borrow();
        if lane.keyed_to(facts) {
            lane.state.params
        } else {
            AdjustParams::NEUTRAL
        }
    })
}

/// The session's recorded refusal, when there is one (the honest
/// query a future verb or diagnostics consumer takes; `None` for an
/// unkeyed or cleanly-mapped session).
pub(crate) fn refusal_for(facts: &Arc<MediaFacts>) -> Option<AdjustRefusal> {
    LANE.with(|lane| {
        let lane = lane.borrow();
        if lane.keyed_to(facts) {
            lane.state.refusal
        } else {
            None
        }
    })
}

/// Fold the five per-key reads into the lane state — the pure seam
/// under the host method (the module tests drive it directly). Each
/// read is the host seam's value-or-default; `None` is the read's
/// own refusal (the key unknown to the schema — seed drift). The
/// four percent fields map ×1/100; hue is degrees verbatim;
/// [`AdjustParams::new`] is the one validator.
fn fold_reads(reads: [Option<SettingValue>; 5]) -> AdjustState {
    let mut mapped = [0.0f32; 5];
    for (slot, read) in reads.into_iter().enumerate() {
        let &(full, bare) = &KEYS[slot];
        let Some(value) = read else {
            return refused(AdjustRefusal::UnknownKey(full));
        };
        let SettingValue::Number(number) = value else {
            return refused(AdjustRefusal::Shape(full));
        };
        mapped[slot] = if bare == "hue" {
            number as f32
        } else {
            (number / 100.0) as f32
        };
    }
    match AdjustParams::new(mapped[0], mapped[1], mapped[2], mapped[3], mapped[4]) {
        Ok(params) => AdjustState {
            params,
            refusal: None,
        },
        Err(error) => refused(AdjustRefusal::Engine(error)),
    }
}

/// The identity state naming why.
fn refused(refusal: AdjustRefusal) -> AdjustState {
    AdjustState {
        params: AdjustParams::NEUTRAL,
        refusal: Some(refusal),
    }
}

impl CliHost {
    /// Read the five `video.*` picture keys through the host's own
    /// settings seam (stored value or schema default — the screenshot
    /// lane's precedent) and fold them into the engine-validated
    /// [`AdjustParams`] this session's frame path will apply. The
    /// open-time snapshot: a mid-session `config.set-setting` lands
    /// at the next open (the module docs' delimit).
    pub(crate) fn adjust_state_from_settings(&self) -> AdjustState {
        let mut reads: [Option<SettingValue>; 5] = std::array::from_fn(|_| None);
        for (slot, &(_, bare)) in KEYS.iter().enumerate() {
            reads[slot] = self
                .setting_get(AREA, bare)
                .ok()
                .and_then(|result| match result {
                    commands::CommandResult::SettingResult { value, .. } => Some(value),
                    _ => None,
                });
        }
        fold_reads(reads)
    }
}

/// Apply the session's adjust to one converted RGBA-family frame —
/// the accept seam's one call (`pipeline_host::accept_video`,
/// between the I420→RGBA conversion and the subtitle compositing).
/// The neutral vector short-circuits BEFORE any row work:
/// byte-identical passthrough, no allocation. A non-neutral vector
/// materializes uniquely-owned rows when the storage is shared (an
/// RGBA-native accept is a clone of the engine's own copy) and
/// relabels a BGRA-native frame to RGBA for the channel math — the
/// compositing lane's own two precedents; the renderer takes either
/// label back. A storage length no whole RGBA frame could have (the
/// engine's typed length refusal) degrades to the passthrough — the
/// present path's own size-match refusal owns that corruption, never
/// the accept path.
pub(crate) fn apply_to(frame: &mut VideoFrame, facts: &Arc<MediaFacts>) {
    let params = active_for(facts);
    if params.is_neutral() {
        return;
    }
    // The rows must be uniquely owned for in-place adjustment (the
    // compositing lane's materialization precedent).
    let unique = match &mut frame.data {
        FrameStorage::Cpu(bytes) => bytes.get_mut().is_some(),
        // No CPU rows on this host — nothing to adjust.
        FrameStorage::OpaqueHandle(_) => return,
    };
    if !unique {
        let owned = match &frame.data {
            FrameStorage::Cpu(bytes) => SharedBytes::from_vec(bytes.as_slice().to_vec()),
            FrameStorage::OpaqueHandle(_) => return,
        };
        frame.data = FrameStorage::Cpu(owned);
    }
    // BGRA-native: the adjust math is RGBA-ordered — relabel once
    // (the compositing lane's own move).
    if frame.format == media_types::PixelFormat::Bgra8 {
        if let FrameStorage::Cpu(bytes) = &mut frame.data
            && let Some(rows) = bytes.get_mut()
        {
            for pixel in rows.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
        frame.format = media_types::PixelFormat::Rgba8;
    }
    if let FrameStorage::Cpu(bytes) = &mut frame.data
        && let Some(rows) = bytes.get_mut()
    {
        // Degrade, never fail: an odd length is decode corruption the
        // present path's own typed refusal owns.
        let _ = params.apply_rgba8(rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use commands::catalog::command::CommandResult;
    use media_types::GenerationId;
    use media_types::Stamp;
    use media_types::frame::{ColorDescription, PixelFormat};
    use testkit::Must;

    /// One numeric read (the host seam's value-or-default shape).
    fn number(value: f64) -> Option<SettingValue> {
        Some(SettingValue::Number(value))
    }

    /// The seed's own five defaults (all neutral).
    fn defaults() -> [Option<SettingValue>; 5] {
        [
            number(100.0),
            number(100.0),
            number(100.0),
            number(0.0),
            number(100.0),
        ]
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

    /// A minimal 2×1 frame carrying the given payload (every
    /// assertion reads exact pixels back).
    fn frame_of(format: PixelFormat, bytes: Vec<u8>) -> VideoFrame {
        VideoFrame {
            format,
            size: (2, 1),
            data: FrameStorage::Cpu(SharedBytes::from_vec(bytes)),
            pts: Stamp::Missing,
            color: ColorDescription {
                primaries: media_types::frame::ColorPrimaries::Bt601,
                transfer: media_types::frame::TransferCharacteristics::Srgb,
                matrix: media_types::frame::ColorMatrix::Bt601,
                range: media_types::frame::ColorRange::Full,
            },
            interlaced: false,
            generation: GenerationId::FIRST,
        }
    }

    #[test]
    fn the_seeds_defaults_fold_to_the_engine_neutral() {
        let state = fold_reads(defaults());
        assert_eq!(state.params, AdjustParams::NEUTRAL);
        assert_eq!(state.refusal, None);
    }

    #[test]
    fn an_unset_host_answers_the_schema_defaults_as_neutral() {
        let host = CliHost::new();
        let state = host.adjust_state_from_settings();
        assert_eq!(state.params, AdjustParams::NEUTRAL);
        assert_eq!(state.refusal, None, "the five seed defaults are neutral");
    }

    #[test]
    fn percent_fields_map_by_one_hundredth_and_hue_verbatim() {
        let state = fold_reads([
            number(150.0),
            number(50.0),
            number(300.0),
            number(-45.0),
            number(250.0),
        ]);
        assert_eq!(
            state.params,
            AdjustParams::new(1.5, 0.5, 3.0, -45.0, 2.5).must()
        );
        assert_eq!(state.refusal, None);
    }

    #[test]
    fn the_seed_boundaries_map_to_the_engine_boundaries() {
        let state = fold_reads([
            number(200.0),
            number(200.0),
            number(300.0),
            number(180.0),
            number(1000.0),
        ]);
        assert_eq!(
            state.params,
            AdjustParams::new(2.0, 2.0, 3.0, 180.0, 10.0).must()
        );
    }

    #[test]
    fn gamma_at_the_seeds_floor_refuses_the_vector_as_identity() {
        // The one seed-in-range, engine-out-of-range value: 0..1000's
        // lower end maps to γ 0.0, below the engine's 0.1 floor.
        let state = fold_reads([
            number(100.0),
            number(100.0),
            number(100.0),
            number(0.0),
            number(0.0),
        ]);
        assert_eq!(
            state.params,
            AdjustParams::NEUTRAL,
            "the refused vector answers identity"
        );
        assert_eq!(
            state.refusal,
            Some(AdjustRefusal::Engine(AdjustError::OutOfRange {
                field: "gamma"
            }))
        );
    }

    #[test]
    fn a_wrong_shape_value_refuses_with_the_keys_name() {
        let mut reads = defaults();
        reads[0] = Some(SettingValue::Bool(true));
        let state = fold_reads(reads);
        assert_eq!(state.params, AdjustParams::NEUTRAL);
        assert_eq!(
            state.refusal,
            Some(AdjustRefusal::Shape("video.brightness"))
        );
    }

    #[test]
    fn an_unknown_key_is_never_an_invented_value() {
        let mut reads = defaults();
        reads[4] = None; // the read refused — the seed-drift guard
        let state = fold_reads(reads);
        assert_eq!(state.params, AdjustParams::NEUTRAL);
        assert_eq!(
            state.refusal,
            Some(AdjustRefusal::UnknownKey("video.gamma"))
        );
    }

    #[test]
    fn the_five_keys_are_the_seed_keys_byte_identically() {
        // The drift-tie (the fx10_a06_settings_keys class): the schema
        // must still know each key — a renamed or dropped seed key
        // answers UnknownKey at open, never an invented value.
        for &(full, bare) in KEYS.iter() {
            let host = CliHost::new();
            let answered = matches!(
                host.setting_get(AREA, bare),
                Ok(CommandResult::SettingResult { .. })
            );
            assert!(answered, "the seed must still know {full}");
        }
    }

    #[test]
    fn the_store_is_keyed_per_session_and_rekeys_clean() {
        let first = empty_facts();
        let second = empty_facts();
        let bright = fold_reads([
            number(200.0),
            number(100.0),
            number(100.0),
            number(0.0),
            number(100.0),
        ]);
        configure(&first, bright);
        assert_eq!(active_for(&first), bright.params);
        // A different session reads NEUTRAL — never the first
        // session's picture.
        assert_eq!(active_for(&second), AdjustParams::NEUTRAL);
        // The second session's open re-keys; the first's state dies
        // with it.
        configure(&second, fold_reads(defaults()));
        assert_eq!(active_for(&second), AdjustParams::NEUTRAL);
        assert_eq!(refusal_for(&second), None);
        // A keyed refusal travels with its own session only.
        let refused_vector = fold_reads([
            number(100.0),
            number(100.0),
            number(100.0),
            number(0.0),
            number(0.0),
        ]);
        configure(&first, refused_vector);
        assert_eq!(
            refusal_for(&first),
            Some(AdjustRefusal::Engine(AdjustError::OutOfRange {
                field: "gamma"
            }))
        );
        assert_eq!(refusal_for(&second), None);
    }

    #[test]
    fn neutral_params_leave_the_frame_untouched() {
        let facts = empty_facts();
        configure(&facts, fold_reads(defaults()));
        let mut frame = frame_of(PixelFormat::Rgba8, vec![10, 20, 30, 255, 200, 100, 50, 255]);
        let before = frame.clone();
        apply_to(&mut frame, &facts);
        assert_eq!(frame, before, "neutral = byte-identical passthrough");
    }

    #[test]
    fn brightness_two_scales_the_pixels_and_keeps_alpha() {
        let facts = empty_facts();
        configure(
            &facts,
            fold_reads([
                number(200.0),
                number(100.0),
                number(100.0),
                number(0.0),
                number(100.0),
            ]),
        );
        let mut frame = frame_of(PixelFormat::Rgba8, vec![10, 20, 30, 255, 200, 100, 50, 255]);
        apply_to(&mut frame, &facts);
        // ×2 with the clamp at 255; alpha never adjusted.
        let expected = frame_of(
            PixelFormat::Rgba8,
            vec![20, 40, 60, 255, 255, 200, 100, 255],
        );
        assert_eq!(frame, expected);
    }

    #[test]
    fn saturation_zero_greyscales_in_place() {
        let facts = empty_facts();
        configure(
            &facts,
            fold_reads([
                number(100.0),
                number(100.0),
                number(0.0),
                number(0.0),
                number(100.0),
            ]),
        );
        let mut frame = frame_of(PixelFormat::Rgba8, vec![240, 20, 20, 199]);
        apply_to(&mut frame, &facts);
        // The engine crate's own oracle, now reached from a settings
        // write: a saturated red desaturates to its Rec.601 luma and
        // the alpha survives (adjust.rs's test pair).
        let luma: f32 = 0.299 * (240.0 / 255.0) + 0.587 * (20.0 / 255.0) + 0.114 * (20.0 / 255.0);
        let gray = (luma * 255.0).round() as u8;
        let expected = frame_of(PixelFormat::Rgba8, vec![gray, gray, gray, 199]);
        assert_eq!(frame, expected);
    }

    #[test]
    fn a_shared_storage_is_materialized_and_the_engine_copy_stays_intact() {
        let facts = empty_facts();
        configure(
            &facts,
            fold_reads([
                number(200.0),
                number(100.0),
                number(100.0),
                number(0.0),
                number(100.0),
            ]),
        );
        let original = frame_of(PixelFormat::Rgba8, vec![10, 20, 30, 255]);
        // An RGBA-native accept is a clone of the engine's own copy —
        // shared rows.
        let mut shared = original.clone();
        apply_to(&mut shared, &facts);
        let expected = frame_of(PixelFormat::Rgba8, vec![20, 40, 60, 255]);
        assert_eq!(shared, expected, "the shared rows were adjusted");
        assert_eq!(
            original,
            frame_of(PixelFormat::Rgba8, vec![10, 20, 30, 255]),
            "the engine's own copy is untouched"
        );
    }

    #[test]
    fn a_bgra_frame_relabels_to_rgba_and_adjusts() {
        let facts = empty_facts();
        configure(
            &facts,
            fold_reads([
                number(100.0),
                number(100.0),
                number(0.0),
                number(0.0),
                number(100.0),
            ]),
        );
        // BGRA bytes [30, 20, 10, 255] are the RGBA pixel (10, 20, 30).
        let mut frame = frame_of(PixelFormat::Bgra8, vec![30, 20, 10, 255]);
        apply_to(&mut frame, &facts);
        assert_eq!(
            frame.format,
            PixelFormat::Rgba8,
            "the relabel the compositing lane owns"
        );
        let luma: f32 = 0.299 * (10.0 / 255.0) + 0.587 * (20.0 / 255.0) + 0.114 * (30.0 / 255.0);
        let gray = (luma * 255.0).round() as u8;
        let expected = frame_of(PixelFormat::Rgba8, vec![gray, gray, gray, 255]);
        assert_eq!(frame, expected);
    }
}
