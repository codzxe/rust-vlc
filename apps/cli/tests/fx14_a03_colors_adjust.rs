//! FX14-A03 — the colors-adjust settings consumer, verified
//! end-to-end over the REAL host (the fx10_a05 in-process pattern:
//! every verb through [`lumen_dispatch`], the real open path, the
//! real renderer readback): the five `video.*` picture keys —
//! `video.brightness`/`-contrast`/`-saturation`/`-gamma`/`-hue` —
//! written through `config.set-setting` BEFORE `session.open`, then
//! `video.take-screenshot`'s PNG decoded pixel-by-pixel (the
//! byte-stable stored-deflate encoder the renderer owns — the decode
//! below walks its own stored blocks, no dependency). The lane under
//! test lives in `lumen_cli::adjust_lane` (the module tests there pin
//! the mapping and the store); these are the frame-path pins: the
//! REALITY-RESCORE §4 row 129 verdict ("no settings consumer") held
//! that no shipped surface drove the engine's `AdjustParams` — these
//! tests fail exactly there.
//!
//! # The fixture truths these tests hold (the drift notes)
//!
//! - `mp4_mjpeg_pcm.mp4` (320×240, 60 all-keyframe MJPEG frames over
//!   2.000 s) renders the generator's own pattern per frame: the eight
//!   100%-amplitude color bars (y 0..24), the two-digit counter
//!   (y 56..168, the flat [32,32,32] background around it) and the
//!   ten-step gray ramp (y 216..240) — so whichever frame the bounded
//!   screenshot captures, the bars strip and the flat background carry
//!   the assertions.
//! - The neutral pin is the lane's own short-circuit: a session with
//!   the five keys EXPLICITLY at their neutral settings answers the
//!   byte-identical PNG a session with none set does (the defaults ARE
//!   the same neutral, and the apply short-circuits before any float
//!   conversion). It is not a pre-lane binary comparison — that
//!   oracle cannot exist in one tree, and the lane's report says so.

use std::path::{Path, PathBuf};

use commands::catalog::types::{OpenOptions, SettingValue, SourceSpec};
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

/// The prescribed fixture: MJPEG + PCM, 320×240, 2.000 s, 60
/// all-keyframe frames — every frame carries the color bars, the
/// counter and the gray ramp.
fn mp4_mjpeg_pcm() -> String {
    fixture("generated/valid/mp4_mjpeg_pcm.mp4")
}

/// A temp dir that removes itself (the fx1_a09 suite's convention).
struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("lumen-fx14-a03-{tag}-{}", std::process::id()));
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

/// Write one `video.*` picture setting through the real settings seam
/// (validated by the schema — the value must be in the seed's range).
fn set(host: &mut CliHost, key: &str, value: f64) {
    let outcome = dispatch(
        host,
        Command::ConfigSetSetting {
            area: "video".to_string(),
            key: key.to_string(),
            value: SettingValue::Number(value),
        },
    );
    assert!(
        outcome.is_ok(),
        "setting video.{key} must be served: {outcome:?}"
    );
}

/// Open + settle one source (the in-process harness convention).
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

/// Take one screenshot onto `path` (the class-A verb over the
/// renderer's own readback — the bounded frame tap these tests use).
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

/// Decode the renderer's own PNG flavor back into RGBA rows: the
/// byte-stable encoder writes stored (uncompressed) deflate blocks
/// with filter-0 rows, so the walk is exact — the zlib 2-byte header,
/// then 5-byte stored-block headers, then each row's one filter byte
/// ahead of `width * 4` payload bytes (screenshot.rs's own shape).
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

/// Mean luma (the (r+g+b)/3 average) over a pixel rectangle.
fn mean_luma(pixels: &[u8], width: usize, x: u32, y: u32, w: u32, h: u32) -> f64 {
    let mut sum = 0u64;
    let count = u64::from(w) * u64::from(h);
    for row in y..y + h {
        for col in x..x + w {
            let base = (row as usize * width + col as usize) * 4;
            sum +=
                u64::from(pixels[base]) + u64::from(pixels[base + 1]) + u64::from(pixels[base + 2]);
        }
    }
    sum as f64 / (3.0 * count as f64)
}

/// The largest per-pixel channel spread (max−min of R,G,B) over a
/// rectangle — 0 means every pixel is grey.
fn max_spread(pixels: &[u8], width: usize, x: u32, y: u32, w: u32, h: u32) -> u8 {
    let mut spread = 0u8;
    for row in y..y + h {
        for col in x..x + w {
            let base = (row as usize * width + col as usize) * 4;
            let (r, g, b) = (pixels[base], pixels[base + 1], pixels[base + 2]);
            let hi = r.max(g).max(b);
            let lo = r.min(g).min(b);
            spread = spread.max(hi - lo);
        }
    }
    spread
}

/// The neutral pin: a session with the five keys EXPLICITLY at their
/// neutral settings (brightness/contrast/saturation/gamma 100, hue 0)
/// answers the byte-identical screenshot a session with NO keys set
/// does — the lane's own short-circuit (no float conversion, no row
/// materialization; the defaults ARE the same neutral).
#[test]
fn fx14_a03_neutral_settings_answer_the_byte_identical_screenshot() {
    let dir = TempDir::new("neutral");
    let mut plain = CliHost::new();
    open(&mut plain, &mp4_mjpeg_pcm());
    let plain_shot = dir.path("plain.png");
    take_screenshot(&mut plain, &plain_shot);

    let mut explicit = CliHost::new();
    set(&mut explicit, "brightness", 100.0);
    set(&mut explicit, "contrast", 100.0);
    set(&mut explicit, "saturation", 100.0);
    set(&mut explicit, "hue", 0.0);
    set(&mut explicit, "gamma", 100.0);
    open(&mut explicit, &mp4_mjpeg_pcm());
    let explicit_shot = dir.path("explicit.png");
    take_screenshot(&mut explicit, &explicit_shot);

    let plain_bytes = std::fs::read(&plain_shot).must();
    let explicit_bytes = std::fs::read(&explicit_shot).must();
    assert_eq!(
        plain_bytes, explicit_bytes,
        "explicit-neutral == unset (the byte-stable encoder, the same deterministic frame)"
    );
    // The sanity under the comparison: both are real frames at the
    // fixture's coded extent.
    let (width, height, _) = decode_png_rgba(&plain_bytes);
    assert_eq!((width, height), (320, 240), "the fixture's coded extent");
}

/// The measurable pixel delta: `video.brightness` 150 (engine ×1.5)
/// lifts the whole frame's mean luma and the flat [32,32,32]
/// background patch left of the counter band together — the decoded
/// pixels moved, not a re-encode artifact.
#[test]
fn fx14_a03_brightness_up_raises_the_frames_mean_luma() {
    let dir = TempDir::new("brightness");
    let mut neutral = CliHost::new();
    open(&mut neutral, &mp4_mjpeg_pcm());
    let neutral_shot = dir.path("neutral.png");
    take_screenshot(&mut neutral, &neutral_shot);

    let mut bright = CliHost::new();
    set(&mut bright, "brightness", 150.0);
    open(&mut bright, &mp4_mjpeg_pcm());
    let bright_shot = dir.path("bright.png");
    take_screenshot(&mut bright, &bright_shot);

    let neutral_png = std::fs::read(&neutral_shot).must();
    let bright_png = std::fs::read(&bright_shot).must();
    let (width, height, neutral_px) = decode_png_rgba(&neutral_png);
    let (width2, height2, bright_px) = decode_png_rgba(&bright_png);
    assert_eq!((width, height), (width2, height2));

    let neutral_mean = mean_luma(&neutral_px, width as usize, 0, 0, width, height);
    let bright_mean = mean_luma(&bright_px, width as usize, 0, 0, width, height);
    assert!(
        bright_mean > neutral_mean + 8.0,
        "brightness 150 (×1.5) must lift the mean luma: neutral {neutral_mean:.2} vs bright {bright_mean:.2}"
    );
    // The flat background patch (x 0..32, y 200..212 — the generator's
    // [32,32,32] fill left of the counter band): ×1.5 predicts ≈ 48.
    let bg_neutral = mean_luma(&neutral_px, width as usize, 0, 200, 32, 12);
    let bg_bright = mean_luma(&bright_px, width as usize, 0, 200, 32, 12);
    assert!(
        bg_bright > bg_neutral + 10.0,
        "the flat background patch must lift ~32 → ~48: {bg_neutral:.2} vs {bg_bright:.2}"
    );
}

/// `video.saturation` 0 (grayscale): every decoded pixel answers
/// R==G==B exactly — the engine folds each channel to the pixel's own
/// Rec.601 luma, one rounded value into three identical bytes — while
/// the SAME session shape with the key unset still carries the bars
/// strip's ≥100 channel spread: the self-contrast that catches a
/// missing consumer.
#[test]
fn fx14_a03_saturation_zero_greyscales_every_pixel() {
    let dir = TempDir::new("saturation");
    let mut neutral = CliHost::new();
    open(&mut neutral, &mp4_mjpeg_pcm());
    let neutral_shot = dir.path("neutral.png");
    take_screenshot(&mut neutral, &neutral_shot);

    let mut gray = CliHost::new();
    set(&mut gray, "saturation", 0.0);
    open(&mut gray, &mp4_mjpeg_pcm());
    let gray_shot = dir.path("gray.png");
    take_screenshot(&mut gray, &gray_shot);

    let neutral_png = std::fs::read(&neutral_shot).must();
    let gray_png = std::fs::read(&gray_shot).must();
    let (width, height, neutral_px) = decode_png_rgba(&neutral_png);
    let (width2, height2, gray_px) = decode_png_rgba(&gray_png);
    assert_eq!((width, height), (width2, height2));

    // The neutral frame's bars strip carries the amplitude.
    assert!(
        max_spread(&neutral_px, width as usize, 0, 0, width, 24) >= 100,
        "the neutral bars strip must carry ≥100 channel spread"
    );
    // The adjusted frame is grey everywhere (the saturation fold's
    // exact-equal bytes).
    assert_eq!(
        max_spread(&gray_px, width as usize, 0, 0, width, height),
        0,
        "saturation 0 must fold every pixel to R==G==B"
    );
}
