//! FX14-A04 — the geometry/delay lane's regression suite
//! (REALITY-SCORE rows 126/127/128 `vfeat-*` + row 107
//! `playback-av-sync`'s delay half, REALITY-RESCORE §4 row 150's
//! "no host, no engine" SHALLOW class): the five catalog verbs —
//! `video.set-aspect-ratio`, `video.set-crop`, `video.set-zoom`,
//! `video.set-delay`, `audio.set-delay` — all parsed cleanly through
//! the catalog while the shipped host answered every one with the
//! catch-all's `unsupported-for-host` refusal (dispatch.rs:297 of
//! the pre-lane tree). The lane under test lives in
//! `lumen_cli::geometry_lane` (the module tests there pin the store
//! keying, the crop/zoom pixel math, the display-extent arithmetic,
//! the exact ms→instants conversions and the typed validations);
//! these are the EXECUTION-half pins over the real host (the
//! fx14_a03 in-process pattern): every verb through
//! [`lumen_dispatch`], the real open path, the real accept seams,
//! and `video.take-screenshot`'s PNG decoded pixel-by-pixel — the
//! extent and the pixels the renderer actually presented.
//!
//! # The fixture truths and the ordering contract these tests hold
//!
//! - `mp4_mjpeg_pcm.mp4` (320×240, 60 all-keyframe MJPEG frames over
//!   2.000 s, PCM audio): every frame carries the eight
//!   100%-amplitude color bars (y 0..24), the two-digit counter
//!   (y 56..168 over the flat [32,32,32] background) and the
//!   ten-step gray ramp (y 216..240) — so whichever frame the
//!   bounded screenshot captures, the bars strip and the flat
//!   background carry the pixel assertions.
//! - The verbs are dispatched AFTER `session.open` but BEFORE any
//!   full pump (the open is synchronous; `settle` is pipeline-only
//!   and never presents, but it DOES decode — frames accepted ahead
//!   of the verb would carry neutral geometry and mix the scheduler
//!   window). `open_raw` below opens without settling, so the verb
//!   lands before the first accept and every frame the seam sees
//!   carries the lane's settings. The delay test's zero-presents
//!   pin depends on exactly this ordering.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command as StdCommand, Stdio};

use commands::catalog::types::{AspectRatioSpec, CropSpec, OpenOptions, SourceSpec};
use commands::envelope::RequestId;
use commands::{Command, CommandOutcome, CommandResult, WireRequest};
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

/// The prescribed geometry fixture: MJPEG + PCM, 320×240, 2.000 s, 60
/// all-keyframe frames — every frame carries the color bars, the
/// counter and the gray ramp.
fn mp4_mjpeg_pcm() -> String {
    fixture("generated/valid/mp4_mjpeg_pcm.mp4")
}

/// The stereo PCM fixture (the machine-mode chain's audio-bearing
/// media — the delay verbs are session-scoped settings, served on
/// any open session).
fn wav_fixture() -> String {
    fixture("generated/valid/wav_pcm_s16le_44k1_st.wav")
}

/// A temp dir that removes itself (the fx1_a09 suite's convention).
struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("lumen-fx14-a04-{tag}-{}", std::process::id()));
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

/// Open + settle one source (the fx14_a03 in-process helper — for the
/// tests whose assertions are verb payloads only).
fn open(host: &mut CliHost, path: &str) {
    let outcome = dispatch(
        host,
        Command::SessionOpen {
            source: SourceSpec::File {
                path: path.into(),
            },
            options: OpenOptions::default(),
        },
    );
    assert!(outcome.is_ok(), "open failed: {outcome:?}");
    host.settle();
}

/// Open WITHOUT settling (the ordering contract the module docs'
/// second drift note records): the open is synchronous — the facts
/// exist at its return — while the engine decodes only on pumps, so
/// a verb dispatched here lands BEFORE the first frame accept and
/// every frame the accept seam sees carries the lane's settings (a
/// settle would decode neutral frames first and mix the scheduler
/// window between the two geometries).
fn open_raw(host: &mut CliHost, path: &str) {
    let outcome = dispatch(
        host,
        Command::SessionOpen {
            source: SourceSpec::File {
                path: path.into(),
            },
            options: OpenOptions::default(),
        },
    );
    assert!(outcome.is_ok(), "open failed: {outcome:?}");
}

/// Take one screenshot onto `path` (the class-A verb over the
/// renderer's own readback — the bounded frame tap these tests use;
/// its own pumps present the fixture's first frames).
fn take_screenshot(host: &mut CliHost, path: &Path) {
    let outcome = dispatch(
        host,
        Command::VideoTakeScreenshot {
            path: Some(path.to_path_buf()),
        },
    );
    assert!(
        outcome.is_ok(),
        "take-screenshot must be served: {outcome:?}"
    );
    assert!(path.exists(), "the PNG landed: {}", path.display());
}

/// Decode the renderer's own PNG flavor back into RGBA rows (the
/// fx14_a03 walker: the byte-stable stored-deflate encoder writes
/// filter-0 rows, so the walk is exact).
fn decode_png_rgba(png: &[u8]) -> (u32, u32, Vec<u8>) {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    assert!(png.len() > 8 && png[..8] == SIGNATURE, "the PNG signature");
    assert_eq!(&png[12..16], b"IHDR", "IHDR first");
    let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    // Walk the chunks for the IDAT.
    let mut idat: Vec<u8> = Vec::new();
    let mut at = 8;
    while at + 12 <= png.len() {
        let len = u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]) as usize;
        let kind = &png[at + 4..at + 8];
        if kind == b"IDAT" {
            idat.extend_from_slice(&png[at + 8..at + 8 + len]);
        }
        at += 12 + len;
        if kind == b"IEND" {
            break;
        }
    }
    assert!(!idat.is_empty(), "the encoder always writes an IDAT");
    // zlib: the 2-byte header, then stored blocks (5-byte head each).
    let mut raw: Vec<u8> = Vec::with_capacity(idat.len());
    let mut block = 2;
    while block + 5 <= idat.len() {
        let final_block = idat[block] & 1 == 1;
        let len = u16::from_le_bytes([idat[block + 1], idat[block + 2]]) as usize;
        assert!(block + 5 + len <= idat.len(), "a whole stored block");
        raw.extend_from_slice(&idat[block + 5..block + 5 + len]);
        block += 5 + len;
        if final_block {
            break;
        }
    }
    // Filter-0 rows: one byte ahead of each width*4 payload.
    let stride = width as usize * 4;
    assert_eq!(
        raw.len(),
        (stride + 1) * height as usize,
        "filter-0 scanlines exactly"
    );
    let mut pixels: Vec<u8> = Vec::with_capacity(stride * height as usize);
    for row in 0..height as usize {
        let base = row * (stride + 1);
        assert_eq!(raw[base], 0, "filter 0");
        pixels.extend_from_slice(&raw[base + 1..base + 1 + stride]);
    }
    (width, height, pixels)
}

/// One pixel's RGB channels at `(x, y)` of a decoded screenshot.
fn px(pixels: &[u8], width: usize, x: u32, y: u32) -> [u8; 3] {
    let base = (y as usize * width + x as usize) * 4;
    [pixels[base], pixels[base + 1], pixels[base + 2]]
}

/// THE read-back family (the row's first bullet): every one of the
/// five verbs answers the catalog's own applied payload — the lane's
/// stored setting, what IS now in effect — through the REAL dispatch
/// entry (never the `unsupported-for-host` refusal the audit
/// recorded, never the request echoed).
#[test]
fn fx14_a04_the_five_verbs_answer_their_applied_payloads() {
    let mut host = CliHost::new();
    open(&mut host, &mp4_mjpeg_pcm());
    match dispatch(
        &mut host,
        Command::VideoSetAspectRatio {
            ratio: AspectRatioSpec::Ratio { w: 16, h: 9 },
        },
    ) {
        Ok(CommandOutcome::Completed(CommandResult::AppliedAspectRatio { ratio })) => {
            assert_eq!(ratio, AspectRatioSpec::Ratio { w: 16, h: 9 });
        }
        other => unreachable!("set-aspect-ratio must complete: {other:?}"),
    }
    let crop = CropSpec::Rect {
        x: 0,
        y: 0,
        w: 160,
        h: 120,
    };
    match dispatch(&mut host, Command::VideoSetCrop { crop }) {
        Ok(CommandOutcome::Completed(CommandResult::AppliedCrop { crop: applied })) => {
            assert_eq!(applied, crop);
        }
        other => unreachable!("set-crop must complete: {other:?}"),
    }
    match dispatch(&mut host, Command::VideoSetZoom { factor: 2.0 }) {
        Ok(CommandOutcome::Completed(CommandResult::AppliedZoom { factor })) => {
            assert_eq!(factor, 2.0);
        }
        other => unreachable!("set-zoom must complete: {other:?}"),
    }
    match dispatch(&mut host, Command::VideoSetDelay { delay_ms: 250 }) {
        Ok(CommandOutcome::Completed(CommandResult::AppliedDelayMs { delay_ms })) => {
            assert_eq!(delay_ms, 250);
        }
        other => unreachable!("video set-delay must complete: {other:?}"),
    }
    match dispatch(&mut host, Command::AudioSetDelay { delay_ms: -250 }) {
        Ok(CommandOutcome::Completed(CommandResult::AppliedDelayMs { delay_ms })) => {
            assert_eq!(delay_ms, -250);
        }
        other => unreachable!("audio set-delay must complete: {other:?}"),
    }
}

/// The validations refuse typed, never clamped: zoom outside
/// `0.25..=4.0` (NaN compares outside every range), delays beyond
/// ±60 000 ms, a zero-extent crop rectangle and a zero-component
/// ratio all answer `invalid-argument` at the video-output stage
/// (the audio delay's own stage for `audio.set-delay`).
#[test]
fn fx14_a04_out_of_range_and_degenerate_values_refuse_typed() {
    let mut host = CliHost::new();
    open(&mut host, &mp4_mjpeg_pcm());
    for factor in [0.24, 4.01, f32::NAN] {
        match dispatch(&mut host, Command::VideoSetZoom { factor }) {
            Err(error) => {
                assert_eq!(
                    error.code,
                    commands::ErrorCode::InvalidArgument,
                    "zoom {factor}: {error}"
                );
                assert_eq!(error.stage, commands::Stage::VideoOutput, "{error}");
            }
            Ok(_) => unreachable!("zoom {factor} must refuse"),
        }
    }
    for delay_ms in [60_001, -60_001] {
        match dispatch(&mut host, Command::VideoSetDelay { delay_ms }) {
            Err(error) => {
                assert_eq!(
                    error.code,
                    commands::ErrorCode::InvalidArgument,
                    "video delay {delay_ms}: {error}"
                );
                assert_eq!(error.stage, commands::Stage::VideoOutput, "{error}");
            }
            Ok(_) => unreachable!("video delay {delay_ms} must refuse"),
        }
        match dispatch(&mut host, Command::AudioSetDelay { delay_ms }) {
            Err(error) => {
                assert_eq!(
                    error.code,
                    commands::ErrorCode::InvalidArgument,
                    "audio delay {delay_ms}: {error}"
                );
                assert_eq!(error.stage, commands::Stage::AudioOutput, "{error}");
            }
            Ok(_) => unreachable!("audio delay {delay_ms} must refuse"),
        }
    }
    for crop in [
        CropSpec::Rect {
            x: 0,
            y: 0,
            w: 0,
            h: 120,
        },
        CropSpec::Ratio { w: 0, h: 9 },
    ] {
        match dispatch(&mut host, Command::VideoSetCrop { crop }) {
            Err(error) => {
                assert_eq!(
                    error.code,
                    commands::ErrorCode::InvalidArgument,
                    "crop {crop:?}: {error}"
                );
                assert_eq!(error.stage, commands::Stage::VideoOutput, "{error}");
            }
            Ok(_) => unreachable!("crop {crop:?} must refuse"),
        }
    }
    match dispatch(
        &mut host,
        Command::VideoSetAspectRatio {
            ratio: AspectRatioSpec::Ratio { w: 16, h: 0 },
        },
    ) {
        Err(error) => {
            assert_eq!(
                error.code,
                commands::ErrorCode::InvalidArgument,
                "ratio 16:0: {error}"
            );
            assert_eq!(error.stage, commands::Stage::VideoOutput, "{error}");
        }
        Ok(_) => unreachable!("a zero-component ratio must refuse"),
    }
}

/// The family's no-session refusal (the media verbs' shape): all
/// five verbs without a session answer the honest `not-ready`
/// (stage `session`) — never the capability refusal, never a panic.
#[test]
fn fx14_a04_geometry_verbs_without_a_session_refuse_not_ready() {
    let mut host = CliHost::new();
    let verbs = [
        Command::VideoSetAspectRatio {
            ratio: AspectRatioSpec::Default,
        },
        Command::VideoSetCrop {
            crop: CropSpec::None,
        },
        Command::VideoSetZoom { factor: 1.0 },
        Command::VideoSetDelay { delay_ms: 0 },
        Command::AudioSetDelay { delay_ms: 0 },
    ];
    for verb in verbs {
        match dispatch(&mut host, verb.clone()) {
            Err(error) => {
                assert_eq!(
                    error.code,
                    commands::ErrorCode::NotReady,
                    "{verb:?}: {error}"
                );
                assert_eq!(error.stage, commands::Stage::Session, "{verb:?}: {error}");
            }
            Ok(_) => unreachable!("{verb:?} without a session must refuse"),
        }
    }
}

/// The neutral lane's own pin: a session whose five verbs are
/// EXPLICITLY at their neutral values (Default aspect, no crop, zoom
/// 1.0, zero delays) answers the byte-identical screenshot a session
/// with no verbs at all does — the lane's passthrough short-circuit
/// (crop `None`, the identity zoom, the zero delay's untouched stamp
/// — one thread-local probe per frame, no row work).
#[test]
fn fx14_a04_neutral_geometry_answers_the_byte_identical_screenshot() {
    let dir = TempDir::new("neutral");
    let mut plain = CliHost::new();
    open_raw(&mut plain, &mp4_mjpeg_pcm());
    let plain_shot = dir.path("plain.png");
    take_screenshot(&mut plain, &plain_shot);

    let mut neutral = CliHost::new();
    open_raw(&mut neutral, &mp4_mjpeg_pcm());
    let verbs = [
        Command::VideoSetAspectRatio {
            ratio: AspectRatioSpec::Default,
        },
        Command::VideoSetCrop {
            crop: CropSpec::None,
        },
        Command::VideoSetZoom { factor: 1.0 },
        Command::VideoSetDelay { delay_ms: 0 },
        Command::AudioSetDelay { delay_ms: 0 },
    ];
    for verb in verbs {
        let name = format!("{verb:?}");
        assert!(dispatch(&mut neutral, verb).is_ok(), "{name} must serve");
    }
    let neutral_shot = dir.path("neutral.png");
    take_screenshot(&mut neutral, &neutral_shot);

    let plain_bytes = std::fs::read(&plain_shot).must();
    let neutral_bytes = std::fs::read(&neutral_shot).must();
    assert_eq!(
        plain_bytes, neutral_bytes,
        "explicit-neutral == no verbs (the byte-stable encoder, the same deterministic frame)"
    );
    // The sanity under the comparison: both are real frames at the
    // fixture's coded extent.
    let (width, height, _) = decode_png_rgba(&plain_bytes);
    assert_eq!((width, height), (320, 240), "the fixture's coded extent");
}

/// THE crop execution pin: a 160×120 rect crop shapes the presented
/// surface to the cropped extent (the renderer's upload extent is
/// the cropped one) and the content IS the source region — the
/// cropped screenshot's pixels are the neutral full-frame
/// screenshot's pixels at the same source coordinates (both capture
/// the same deterministic frame through the 1:1 Fit placement).
#[test]
fn fx14_a04_crop_shapes_the_presented_extent_and_content() {
    let dir = TempDir::new("crop");
    let mut plain = CliHost::new();
    open_raw(&mut plain, &mp4_mjpeg_pcm());
    let plain_shot = dir.path("plain.png");
    take_screenshot(&mut plain, &plain_shot);

    let mut cropped = CliHost::new();
    open_raw(&mut cropped, &mp4_mjpeg_pcm());
    match dispatch(
        &mut cropped,
        Command::VideoSetCrop {
            crop: CropSpec::Rect {
                x: 0,
                y: 0,
                w: 160,
                h: 120,
            },
        },
    ) {
        Ok(CommandOutcome::Completed(CommandResult::AppliedCrop { .. })) => {}
        other => unreachable!("set-crop must complete: {other:?}"),
    }
    let crop_shot = dir.path("cropped.png");
    take_screenshot(&mut cropped, &crop_shot);

    let plain_png = std::fs::read(&plain_shot).must();
    let crop_png = std::fs::read(&crop_shot).must();
    let (plain_w, plain_h, plain_px) = decode_png_rgba(&plain_png);
    let (crop_w, crop_h, crop_px) = decode_png_rgba(&crop_png);
    assert_eq!(
        (crop_w, crop_h),
        (160, 120),
        "the presented extent IS the cropped extent"
    );
    assert_eq!((plain_w, plain_h), (320, 240), "the neutral frame's extent");
    // The content is the source region: the cropped view's pixel
    // (100, 5) is the plain view's pixel (100, 5) — the cyan bar's
    // mid-strip row both sides (the same decoded source pixel).
    assert_eq!(
        px(&crop_px, crop_w as usize, 100, 5),
        px(&plain_px, plain_w as usize, 100, 5),
        "the cropped content matches the source region"
    );
}

/// THE zoom execution pin: a 2.0 factor doubles the presented extent
/// (the display extent tracks the scaled frame) and every destination
/// pixel is the nearest source pixel — the zoomed surface's (10, 10)
/// IS the neutral surface's (5, 5) (the standard nearest map
/// `(dst * src) / dst`), while a pixel one bar over differs as in
/// the source (the map is positional, not a blur).
#[test]
fn fx14_a04_zoom_rescales_the_presented_extent_and_pixels() {
    let dir = TempDir::new("zoom");
    let mut plain = CliHost::new();
    open_raw(&mut plain, &mp4_mjpeg_pcm());
    let plain_shot = dir.path("plain.png");
    take_screenshot(&mut plain, &plain_shot);

    let mut zoomed = CliHost::new();
    open_raw(&mut zoomed, &mp4_mjpeg_pcm());
    match dispatch(&mut zoomed, Command::VideoSetZoom { factor: 2.0 }) {
        Ok(CommandOutcome::Completed(CommandResult::AppliedZoom { .. })) => {}
        other => unreachable!("set-zoom must complete: {other:?}"),
    }
    let zoom_shot = dir.path("zoomed.png");
    take_screenshot(&mut zoomed, &zoom_shot);

    let plain_png = std::fs::read(&plain_shot).must();
    let zoom_png = std::fs::read(&zoom_shot).must();
    let (plain_w, plain_h, plain_px) = decode_png_rgba(&plain_png);
    let (zoom_w, zoom_h, zoom_px) = decode_png_rgba(&zoom_png);
    assert_eq!(
        (zoom_w, zoom_h),
        (640, 480),
        "2× of the fixture's 320×240 coded extent"
    );
    assert_eq!((plain_w, plain_h), (320, 240));
    // Nearest-neighbor spot pins: dst (10, 10) samples src (5, 5) —
    // the white bar's interior both sides.
    assert_eq!(
        px(&zoom_px, zoom_w as usize, 10, 10),
        px(&plain_px, plain_w as usize, 5, 5),
        "dst (10,10) ← src (5,5)"
    );
    assert_eq!(
        px(&zoom_px, zoom_w as usize, 11, 11),
        px(&plain_px, plain_w as usize, 5, 5),
        "dst (11,11) ← src (5,5) — the same source pixel's 2×2 block"
    );
    // dst (100, 10) samples src (50, 5) — the yellow bar's interior;
    // the white and yellow source pixels differ (the map is
    // positional: the destination moved, so the sampled source moved).
    let white = px(&plain_px, plain_w as usize, 5, 5);
    let yellow = px(&plain_px, plain_w as usize, 50, 5);
    assert_eq!(
        px(&zoom_px, zoom_w as usize, 100, 10),
        yellow,
        "dst (100,10) ← src (50,5)"
    );
    assert_ne!(white, yellow, "the fixture's adjacent bars differ");
}

/// THE aspect-ratio execution pin: a 16:9 override on a 4:3 fixture
/// derives the height-preserving display extent — the presented
/// surface is 427×240 (round(240 × 16 / 9)) — with the 320×240 frame
/// pillarboxed into it by the renderer's own Fit placement: the side
/// bars are the renderer's opaque black background and the video's
/// flat [32,32,32] mid band survives between them.
#[test]
fn fx14_a04_aspect_ratio_override_is_height_preserving_with_pillarbox() {
    let dir = TempDir::new("aspect");
    let mut host = CliHost::new();
    open_raw(&mut host, &mp4_mjpeg_pcm());
    match dispatch(
        &mut host,
        Command::VideoSetAspectRatio {
            ratio: AspectRatioSpec::Ratio { w: 16, h: 9 },
        },
    ) {
        Ok(CommandOutcome::Completed(CommandResult::AppliedAspectRatio { .. })) => {}
        other => unreachable!("set-aspect-ratio must complete: {other:?}"),
    }
    let shot = dir.path("aspect.png");
    take_screenshot(&mut host, &shot);

    let png = std::fs::read(&shot).must();
    let (width, height, pixels) = decode_png_rgba(&png);
    assert_eq!(
        (width, height),
        (427, 240),
        "round(240 × 16 / 9) = 427, height preserved"
    );
    // The pillarbox bars (the renderer's own opaque black background)
    // at the surface's left and right edges, on the flat mid band's
    // row (y 200..212 — between the counter band and the ramp).
    for x in [0_u32, 426] {
        assert_eq!(
            px(&pixels, width as usize, x, 205),
            [0, 0, 0],
            "the pillarbox bar at x {x}"
        );
    }
    // The video's own flat [32,32,32] band between the bars (display
    // x 213 → source x 160, the band's interior; JPEG-stable ±2).
    let mid = px(&pixels, width as usize, 213, 205);
    for channel in mid {
        assert!(
            (24..=48).contains(&channel),
            "the flat [32,32,32] band survives between the bars: {mid:?}"
        );
    }
}

/// THE video-delay clock-seam pin (the measured half): +60 000 ms of
/// video delay — the verb's maximum — lands BEFORE any pump, so
/// every frame the accept seam sees carries a PTS sixty seconds past
/// the media's own two: the session plays out to its honest end with
/// ZERO video presents (the scheduler never fabricates a present for
/// a frame the clock cannot reach), while the same fixture with no
/// delay presents its frames. The negative twin answers the same
/// zero — the early frames are the late policy's own drops, never a
/// fabricated present.
#[test]
fn fx14_a04_video_delay_moves_the_real_presented_schedule() {
    // The control: the fixture presents its frames.
    let mut control = CliHost::new();
    open_raw(&mut control, &mp4_mjpeg_pcm());
    let _ = control.pump_until_state(commands::PlaybackState::Ended, 4_000);
    let control_presented = control
        .headless_accounting()
        .map_or(0, |stats| stats.video_presented);
    assert!(
        control_presented > 0,
        "the undelayed fixture must present its frames"
    );

    // The delayed lane: the verb lands before the first pump, so the
    // whole stream shifts past the media's life.
    let mut delayed = CliHost::new();
    open_raw(&mut delayed, &mp4_mjpeg_pcm());
    match dispatch(&mut delayed, Command::VideoSetDelay { delay_ms: 60_000 }) {
        Ok(CommandOutcome::Completed(CommandResult::AppliedDelayMs { delay_ms })) => {
            assert_eq!(delay_ms, 60_000);
        }
        other => unreachable!("video set-delay must complete: {other:?}"),
    }
    let _ = delayed.pump_until_state(commands::PlaybackState::Ended, 4_000);
    assert_eq!(
        delayed
            .headless_accounting()
            .map_or(0, |stats| stats.video_presented),
        0,
        "+60 s of video delay presents nothing inside a 2.000 s media"
    );

    // The negative twin: −60 000 ms puts every PTS before the clock's
    // anchor — the scheduler's own late/unschedulable discipline owns
    // them, still never a fabricated present.
    let mut early = CliHost::new();
    open_raw(&mut early, &mp4_mjpeg_pcm());
    match dispatch(&mut early, Command::VideoSetDelay { delay_ms: -60_000 }) {
        Ok(CommandOutcome::Completed(CommandResult::AppliedDelayMs { delay_ms })) => {
            assert_eq!(delay_ms, -60_000);
        }
        other => unreachable!("video set-delay must complete: {other:?}"),
    }
    let _ = early.pump_until_state(commands::PlaybackState::Ended, 4_000);
    assert_eq!(
        early
            .headless_accounting()
            .map_or(0, |stats| stats.video_presented),
        0,
        "−60 s of video delay never fabricates a present"
    );
}

/// THE mid-stream aspect pin: the verb landing AFTER the video limb
/// exists (a live session mid-playback) resizes the standing surface
/// at the next accepts — the lane re-derives the display extent per
/// frame — so a second screenshot answers the override's extent with
/// the frame pillarboxed into it.
#[test]
fn fx14_a04_aspect_override_midstream_resizes_the_live_surface() {
    let dir = TempDir::new("aspect-mid");
    let mut host = CliHost::new();
    open_raw(&mut host, &mp4_mjpeg_pcm());
    // The first screenshot builds the limb at the fixture's own
    // 320×240 extent and presents the first frames.
    let first_shot = dir.path("first.png");
    take_screenshot(&mut host, &first_shot);
    let first_png = std::fs::read(&first_shot).must();
    let (first_w, first_h, _) = decode_png_rgba(&first_png);
    assert_eq!((first_w, first_h), (320, 240), "the pre-verb extent");
    // The verb lands mid-playback (the limb exists); the next accepts
    // re-derive the display extent and resize the surface.
    match dispatch(
        &mut host,
        Command::VideoSetAspectRatio {
            ratio: AspectRatioSpec::Ratio { w: 16, h: 9 },
        },
    ) {
        Ok(CommandOutcome::Completed(CommandResult::AppliedAspectRatio { .. })) => {}
        other => unreachable!("set-aspect-ratio must complete: {other:?}"),
    }
    host.advance(4);
    let second_shot = dir.path("second.png");
    take_screenshot(&mut host, &second_shot);
    let second_png = std::fs::read(&second_shot).must();
    let (second_w, second_h, pixels) = decode_png_rgba(&second_png);
    assert_eq!(
        (second_w, second_h),
        (427, 240),
        "the live surface moved to the override's height-preserving extent"
    );
    // The pillarbox bars at the surface's edges on the flat band's row.
    for x in [0_u32, 426] {
        assert_eq!(
            px(&pixels, second_w as usize, x, 205),
            [0, 0, 0],
            "the pillarbox bar at x {x}"
        );
    }
}

/// THE machine-mode chain through the real binary: one NDJSON line
/// per request across a scripted open plus ALL five verbs — each
/// answered with its applied payload (the lane's own read-back), and
/// the `unsupported-for-host` refusal string gone from the whole
/// transcript (stdout AND stderr) — the audit's row-107/126/127/128
/// posture, ended.
#[test]
fn fx14_a04_machine_mode_the_five_verbs_answer_payloads_never_refused() {
    let wav = wav_fixture();
    let script = format!(
        concat!(
            "{{\"requestId\": 1, \"cmd\": \"session.open\", \"args\": {{\"source\": {{\"kind\": \"file\", \"path\": \"{wav}\"}}}}}}\n",
            "{{\"requestId\": 2, \"cmd\": \"video.set-aspect-ratio\", \"args\": {{\"ratio\": {{\"kind\": \"ratio\", \"w\": 16, \"h\": 9}}}}}}\n",
            "{{\"requestId\": 3, \"cmd\": \"video.set-crop\", \"args\": {{\"crop\": {{\"kind\": \"rect\", \"x\": 0, \"y\": 0, \"w\": 160, \"h\": 120}}}}}}\n",
            "{{\"requestId\": 4, \"cmd\": \"video.set-zoom\", \"args\": {{\"factor\": 1.5}}}}\n",
            "{{\"requestId\": 5, \"cmd\": \"video.set-delay\", \"args\": {{\"delayMs\": 250}}}}\n",
            "{{\"requestId\": 6, \"cmd\": \"audio.set-delay\", \"args\": {{\"delayMs\": -250}}}}\n"
        ),
        wav = wav,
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
        6,
        "one NDJSON response per request (open + all five verbs):\n{out}{err}"
    );
    // One response per request id, exactly once each.
    for id in 1..=6_u32 {
        let needle = format!("\"requestId\":{id},");
        let occurrences = lines.iter().filter(|line| line.contains(&needle)).count();
        assert_eq!(occurrences, 1, "request {id}: {out}");
    }
    // The open is accepted (class A; the machine mode never settles).
    assert!(lines[0].contains("\"accepted\""), "{}", lines[0]);
    // The five verbs answer their applied payloads (the lane's own
    // read-back, never the request echoed).
    let response = lines[1];
    assert!(response.contains("\"applied-aspect-ratio\""), "{response}");
    assert!(response.contains("\"w\":16"), "{response}");
    assert!(response.contains("\"h\":9"), "{response}");
    let response = lines[2];
    assert!(response.contains("\"applied-crop\""), "{response}");
    assert!(response.contains("\"w\":160"), "{response}");
    assert!(response.contains("\"h\":120"), "{response}");
    let response = lines[3];
    assert!(response.contains("\"applied-zoom\""), "{response}");
    assert!(response.contains("\"factor\":1.5"), "{response}");
    let response = lines[4];
    assert!(response.contains("\"applied-delay-ms\""), "{response}");
    assert!(response.contains("\"delayMs\":250"), "{response}");
    let response = lines[5];
    assert!(response.contains("\"applied-delay-ms\""), "{response}");
    assert!(response.contains("\"delayMs\":-250"), "{response}");
    // The audit's refusal string is gone from the whole transcript.
    for line in lines {
        assert!(
            !line.contains("unsupported-for-host"),
            "the FX14 refusal must be gone: {line}"
        );
    }
    assert!(!err.contains("unsupported-for-host"), "{err}");
}
