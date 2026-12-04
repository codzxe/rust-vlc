//! # lumen-cli — the command-line player (card 2.D2; doc 05 §5.3)
//!
//! The headless host: a composition root that drives the **real**
//! pipeline — access (`input`) → probe (`media-probe`) → demux
//! (`demux` via the 16-arm container dispatch: 15 demuxers + the
//! honest raw-flac refusal) → packet queues → decode (`codecs`,
//! through the provider's dispatch table — 14 codec families) →
//! audio (`audio-engine` → `audio-output`'s null device: no audio
//! hardware in this sandbox) → video (`video-engine` scheduler →
//! `renderer-wgpu`'s software compositor: no GPU in this sandbox) —
//! all orchestrated by the `playback-engine` state machine, and
//! reached **only through the one command layer** (ARCH-5): every
//! host surface (argv subcommands, the interactive REPL, the
//! `--control-stdio` machine mode) builds a
//! [`commands::CommandRequest`] and calls [`lumen_dispatch`] — the
//! single dispatch entry, the CLI's shape of doc 05 §5.1's
//! `lumen_dispatch`.
//!
//! # Module map
//!
//! - [`exit`]     — `CommandError` → process exit codes (a total,
//!   tested table) + stage-tagged honest printing.
//! - [`parse`]    — the argv/REPL grammar: subcommand → catalog
//!   `Command`, the seek-time grammar (`90s`, `+10s`, `-1m`, `50%`).
//! - [`help`]     — `--help`/`--version` text, generated from the
//!   embedded `settings-schema` (per the card) + the command catalog.
//! - [`demux_host`] — the open path: file URI → `FileAccess` →
//!   `probe_stream` → the container dispatch (`containers::open` —
//!   16 arms), plus the seek/start-time skip wrapper and the
//!   track-facts pre-pass the decoder provider needs.
//! - [`pipeline_host`] — the pipeline composition the engine drives:
//!   the `DecoderProvider` — the SINGLE decoder registry (the
//!   dispatch table's 16 arms / 14 codec families — mjpeg, flac,
//!   mp3/mp1, mp2, vorbis, opus, aac/aac-lc, alac, adpcm_*, av1,
//!   vp9, dnxhd, h264/avc1, pcm_*); `engine-info`, `decode-bench`
//!   and the `landed:` refusal string all derive from it
//!   (audit/final/CONTRADICTIONS.md C-002 — the four-registry story:
//!   the pre-fix binary answered 2 / "none" / 12 / 16), plus the
//!   `FrameConsumer` (audio → `AudioPipeline` → null sink; video →
//!   I420→RGBA host conversion → `PresentationScheduler` → the
//!   software `Renderer`).
//! - [`bench`]     — `decode-bench`: the ffmpeg speed-parity runner
//!   (W4-R2) — open path + demux + decode-to-null over the real
//!   crates, one machine-parseable BENCH line.
//! - [`containers`] — THE container-host registry (6.OPW-PREP): the
//!   post-probe format dispatch — one `containers/<fmt>.rs` per wired
//!   family (17 probe-id arms today: 16 real demuxer lanes plus the
//!   honest raw-flac refusal — the `asf` arm landed FX14-A01, closing
//!   C-009: the demux crate's stranded ASF walk is reachable through
//!   the open path; the `au` arm landed FX15-A02, row 011: the
//!   Sun/NeXT AU walk's consumer lane), the honest typed refusal for
//!   the rest.
//! - [`host`]     — the [`host::CliHost`]: owns the `Engine`, pumps it
//!   (the host's poll IS the session thread, 2.C2's invariant S1),
//!   correlates receipts to requests, records events and state
//!   history, and answers the class-S snapshot commands — plus the
//!   FX10-A03 playlist lane (the `queue` field, the 13 handlers, the
//!   playlist FILE open branch, and the Ended edge's auto-advance) and
//!   the A04/A05 interlock seams (`media_lane`, `record_wire_event`,
//!   `submit_selector_and_await`).
//! - [`adjust_lane`] — the colors-adjust settings consumer (FX14-A03,
//!   row `vfeat-colors-adjust`): the five `video.*` picture keys read
//!   once per open into the engine's `AdjustParams`, applied to the
//!   converted RGBA frames at the accept seam (identity until the
//!   keys say otherwise).
//! - [`geometry_lane`] — the geometry/delay verb lane (FX14-A04, rows
//!   `vfeat-aspect-ratio`/`vfeat-crop`/`vfeat-zoom-scale` +
//!   `playback-av-sync`'s delay half): the five `video.set-*`/
//!   `audio.set-delay` verbs over a per-session settings store, with
//!   the pure crop/zoom/extent/delay helpers the pipeline's accept
//!   seams apply (crop/zoom before the subtitle compositing, the PTS
//!   and ring shifts at the push seams; neutral is byte-identical).
//! - [`queue`]     — the playlist queue model (FX10-A01): the pure
//!   list semantics behind the 13 `playlist.*` verbs — ids, order,
//!   remove/move/clear, and the shuffle/repeat advancement truth the
//!   host lane and the Ended-edge auto-advance walk.
//! - [`media_lane`] — the chapter/bookmark verbs' host lane (FX10-A04):
//!   the `MediaLane` state (the engine's bookmark list — per-media
//!   lifetime reset at session close) and the five
//!   `media.*-chapter(s)`/`media.*-bookmark(s)` handlers.
//! - [`playback_lane`] — the frame-step/track-selection/screenshot
//!   verbs' host lane (FX10-A05): `playback.step-frame`, the
//!   `tracks.set-video/audio-track` switch flows, and
//!   `video.take-screenshot` over the host's seams.
//! - [`playlist_files`] — the playlist FILE loader (FX10-A09): probe →
//!   per-format parse → catalog enqueue items — the loader behind
//!   `playlist.load` and the open lane's playlist-first branch (the
//!   not-a-playlist typed error IS the open lane's fallback signal).
//! - [`net_playlist`] — the network playlist lane (FX14-A05, rows
//!   `network-auth`/`network-remote-playlists`): the fetch half
//!   behind `playlist.load http://…` and the open lane's URL branch —
//!   the streaming crate's transport (ureq client → the challenge-
//!   first auth wrapper → the bounded retry ladder) fetching the body
//!   the loader's remote body door parses (the four format arms, the
//!   URL-resolved locations).
//! - [`dispatch`] — [`dispatch::lumen_dispatch`]: the one entry; the
//!   served-command table and the honest typed refusals for the rest
//!   of the catalog.
//! - [`run`]      — the three modes: argv one-shot, the interactive
//!   REPL (doc 05 §5.3's controller mode), `--control-stdio` NDJSON
//!   machine mode.
//!
//! # Honest scope notes (recorded for the Lead)
//!
//! - **Seek** (doc 05 §2.4): in-session seek is
//!   **not implemented (reanchor pending)** — the engine's only seek entry calls the
//!   `Demuxer::reanchor` trait default, which refuses typed
//!   (`plugin.demux.reanchor.unsupported`); every in-session MP4
//!   seek fails there (executed: W20-A05 F-001,
//!   audit/final/CONTRADICTIONS.md C-003). WAV seek completes (the
//!   executed reference; W20-A05) — MP4/other containers without a
//!   `reanchor` implementation pending FIX-PLAN F1.3. The old
//!   host-side stop→close→open-at-target composition this note used
//!   to describe is gone; `--start-time` at open rides the skip
//!   watermark (the pure `seek()` query), which works (W20-A05:
//!   lands at 2.000000 s).
//! - **Pacing**: the engine advances only when the host pumps it
//!   (2.C2's synchronous single-writer model). The REPL/machine modes
//!   pump at command boundaries plus the explicit `advance` verb —
//!   fully deterministic, zero wall-clock sleeps. Continuous wall-time
//!   pumping joins with the session-thread card (3.B3).
//! - The app's own logic is std-only; its two external dependencies
//!   (`serde_json`, `toml`) are the command layer's and the settings
//!   validator's own wire formats — see `Cargo.toml`'s header for the
//!   ARCH-5 rationale.

pub mod adjust_lane;
pub mod bench;
pub mod containers;
pub mod demux_host;
pub mod dispatch;
pub mod exit;
pub mod geometry_lane;
pub mod help;
pub mod host;
pub mod media_lane;
pub mod net_playlist;
pub mod parse;
pub mod pipeline_host;
pub mod playback_lane;
pub mod playlist_files;
pub mod queue;
pub mod run;

/// The event-throttle seam's source trait, re-exported for the hosts
/// that inject a deterministic source (card 3.B4 — the first-vertical
/// evidence harness) without taking a media-clock dependency of
/// their own.
pub use media_clock::MonotonicSource;
