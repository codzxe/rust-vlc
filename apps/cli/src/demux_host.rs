//! The open path and the demuxer host wrapper (card 2.D2; generalized
//! by 6.OPW-PREP per `docs/plans/open-path-wiring.md` §4.3): file URI
//! → `input` access → `media-probe` → **the container-host registry**
//! (`crate::containers` — one wired family per entry), plus the
//! generic seek/start-time skip wrapper and the track-facts pre-pass
//! shape that feeds the decoder provider and `media.get-info`.
//!
//! # The open path (doc 03 §4.2 — probe between access and demux)
//!
//! 1. `SourceSpec::File` → canonical absolute path → the one shared
//!    platform-aware `file:` URI constructor
//!    (`SourceUri::from_file_path`); a `file:` URL source resolves
//!    through `input` and runs the same canonical tail; an `http(s)`
//!    URL opens through the streaming crate's ranged resource (the
//!    6.A access-plugin composition — `RangedResource` serves the
//!    same [`plugin_api::access::SourceStream`] contract `input`
//!    serves, so the probe and the container registry are shared
//!    verbatim); every other scheme is the honest host-capability
//!    refusal naming the blocked streaming lane.
//! 2. `FileAccess::open` / `RangedResource::open` → seekable stream.
//! 3. `probe_stream` (2.A2) over the builtin signature registry — the
//!    bounded, non-consuming window read. A miss is the honest typed
//!    `unsupported` (stage `probe`); a hit is handed to
//!    [`crate::containers::open`], the single registry: a wired
//!    family constructs its demuxer + runs its facts pre-pass, an
//!    unwired one lands in the registry's typed refusal (the
//!    D-018-era message shape, format named).
//! 4. Per-container host (e.g. [`crate::containers::avi`]): the
//!    demuxer `new` + a **host pre-pass `start()`** — the CLI is the
//!    composition root, so it reads the demuxed track list and the
//!    container's codec-facts accessors BEFORE the demuxer moves into
//!    the engine. The engine's own `start()` call then returns the
//!    cached tracks (the demuxer's idempotent re-start).
//! 5. `--start-time`: the demuxer's `seek` is a **pure query** by
//!    contract (it does not move the read position — the engine owns
//!    acting on it) and [`SelectDemuxer`] drops packets that
//!    predate the target as the (linear, bounded-by-file) rewalk
//!    proceeds. In-session position jumps are the engine's native
//!    seek flow (card 3.A1, wired by W1-06): the wrapper forwards
//!    [`Demuxer::reanchor`] — the trait's compute-then-commit
//!    positioning hook — and clears the skip watermark at the
//!    landing (the seek's own landing is the new truth; the
//!    open-time filter would otherwise starve a backward seek below
//!    the start time).
//!
//! # EngineError → CommandError
//!
//! [`wire_error`] is the single bridge (doc 05 §2.13): stage and code
//! through `playback-engine`'s own published mappings
//! (`wire_stage`/`wire_error_code`), message through the command
//! layer's redaction-safe constructor.

use std::path::{Path, PathBuf};

use commands::{CommandError, ErrorCode, Stage};
use media_types::ids::SourceUri;
use media_types::packet::SharedBytes;
use media_types::time::{Stamp, TimeBase, TimeSpan, Timestamp};
use media_types::{EngineError, MediaKind, Track, TrackId};
use playback_engine::{QueuePlan, wire_error_code, wire_stage};
use plugin_api::{Access, DemuxEvent, Demuxer, SeekSupport, access::SourceStream};

/// The product's queue packet caps — the `[limits]` figures
/// product.toml ships (`queue_packets_audio = 1024`,
/// `queue_packets_video = 512`, product.toml:199-200). The CLI loads
/// no product-config yet (that join is the rebrand-propagation card's,
/// see `host.rs`'s `default_value` `[PROPOSAL]`), so these constants
/// mirror the shipped values and the open path consumes the product
/// posture **today**; when the product-config load lands it replaces
/// this pair 1:1 (`limits.queue_packets_audio/video`). `[PROPOSAL]`
pub const PRODUCT_QUEUE_PACKETS_AUDIO: u64 = 1024;
/// The video half of the same mirror.
pub const PRODUCT_QUEUE_PACKETS_VIDEO: u64 = 512;

/// The host-side queue-plan join (card 3.B3, design A4): map the
/// product limits' per-kind packet caps onto the engine's
/// [`QueuePlan`]. A value the schema would reject surfaces here as a
/// typed `CommandError` — the open failure, never a clamp and never a
/// silent default.
///
/// # Errors
/// [`CommandError`] (stage `Session`, code `InvalidArgument`) carrying
/// the engine's [`playback_engine::QueuePlanError`] message when a
/// packet cap is outside the schema range.
pub fn queue_plan_from_product_limits(
    audio_packets: u64,
    video_packets: u64,
) -> Result<QueuePlan, CommandError> {
    QueuePlan::from_product_limits(audio_packets, video_packets).map_err(|err| {
        CommandError::new(
            Stage::Session,
            ErrorCode::InvalidArgument,
            format!("queue plan rejected: {err}"),
        )
        .with_detail("stage", "open.queues")
    })
}

/// Bridge one engine error into the command layer's redaction-safe
/// form (the single conversion point; stages/codes via
/// playback-engine's published wire mappings).
///
/// The message: the engine's own display (stage tag stripped — the
/// command layer re-tags), with the error's chain root appended when
/// one rides along (host-minted errors carry their one-sentence
/// explanation there; I/O errors carry the OS sentence).
#[must_use]
pub fn wire_error(error: &EngineError) -> CommandError {
    let full = error.to_string();
    let stage_prefix = format!("[{}] ", error.stage);
    let base = full.strip_prefix(&stage_prefix).unwrap_or(full.as_str());
    // The chain root (host-minted errors carry their one-sentence
    // explanation there; I/O errors carry the OS sentence).
    let message = match error.source.as_ref() {
        Some(root) => format!("{base}: {root}"),
        None => base.to_string(),
    };
    CommandError::new(
        wire_stage(error.stage),
        wire_error_code(&error.kind),
        message,
    )
    .with_detail("code", error.context.code.as_str())
}

/// The access-layer refusal with the source named by its redacted
/// form (V8: the basename survives, the machine path does not —
/// MP §12; the input crate's errors are deliberately path-free, so
/// the HOST layer — the one that knows the URI — attaches the name).
fn access_refusal(error: &EngineError, uri: &SourceUri) -> CommandError {
    let base = wire_error(error);
    let name = uri.redacted();
    if base.message.contains(&name) {
        return base;
    }
    CommandError::new(base.stage, base.code, format!("{}: {name}", base.message))
        .with_detail("code", error.context.code.as_str())
}

/// Per-track facts the CLI harvested at the pre-pass — everything the
/// decoder provider, the sinks and `media.get-info` need that the L0
/// [`Track`] deliberately does not carry (codec parameters).
#[derive(Debug, Clone)]
pub struct TrackFact {
    /// The track's id (the AVI stream ordinal).
    pub id: TrackId,
    /// What the track carries.
    pub kind: MediaKind,
    /// The registry codec descriptor (`mjpeg`, `pcm_s16le`, …).
    pub codec: String,
    /// The track's timestamp base (one tick = num/den seconds).
    pub base: TimeBase,
    /// Declared span end in ticks (`None` when unknown).
    pub span_end_ticks: Option<i64>,
    /// PCM channels + rate, when the track is PCM.
    pub pcm: Option<(u32, u32)>,
    /// Out-of-band codec initialization bytes (the esds ASC, the
    /// ALAC magic cookie, the Vorbis three-header chain, the
    /// ADPCM WAVEFORMATEX body) when the container separates them
    /// from the stream — `None` for AVI (its `strf` pair above is
    /// the PCM truth; MJPEG is self-describing per frame). The host
    /// provider seeds the decoder config from this (the engine
    /// mints `extra_data: None`); the exact blob is each container
    /// harvest's own truth.
    pub extra_data: Option<SharedBytes>,
    /// Video frame duration in ns (from the track base), when known.
    pub frame_ns: Option<u64>,
    /// Coded dimensions (video), when the container declares them.
    pub dimensions: Option<(u32, u32)>,
}

impl TrackFact {
    /// The track's declared extent in microseconds (`None` unknown).
    #[must_use]
    pub fn span_end_us(&self) -> Option<i64> {
        let ticks = self.span_end_ticks?;
        let stamp = Timestamp::new(ticks, self.base);
        let nanos = stamp.convert(&media_clock::NANO_BASE).ok()?;
        Some(nanos.ticks / 1000)
    }

    /// The output geometry (channels + rate in Hz) for ANY
    /// audio-kind track the harvest can name — the generic
    /// audio-limb truth (card 6.OPW-ogg's seam fix: the open path
    /// previously built the limb only from `pcm`, leaving every
    /// non-PCM audio session limb-less on the wall clock).
    ///
    /// PCM tracks answer the `pcm` pair verbatim. Non-PCM tracks
    /// answer from the `extra_data` blob's own leading
    /// identification header — the Vorbis chain through the codec
    /// crate's own published parser
    /// ([`parse_identification`](codecs::audio::vorbis::parse_identification),
    /// no local grammar copy), OpusHead per RFC 7845 (channel
    /// count at byte 9; the decoder output rate is ALWAYS 48 kHz —
    /// the demuxer's own granule-clock precedent). `None` for
    /// video tracks, for audio without a geometry-bearing blob
    /// (ADTS: the config rides in-band and the demuxer exposes no
    /// blob — that family stays honestly limb-less until its
    /// harvest grows one), or for a blob that does not parse: the
    /// session then opens limb-less, never a guess.
    #[must_use]
    pub fn audio_geometry(&self) -> Option<(u32, u32)> {
        if self.kind != MediaKind::Audio {
            return None;
        }
        if let Some(pair) = self.pcm {
            return Some(pair);
        }
        let data = self.extra_data.as_ref()?.as_slice();
        if let Ok(ident) = codecs::audio::vorbis::parse_identification(data) {
            return Some((u32::from(ident.channels), ident.sample_rate));
        }
        if data.starts_with(b"OpusHead") && data.len() >= 19 {
            // RFC 7845 §5.1: channels at byte 9 of the 19-byte
            // fixed identification header; the output rate is
            // always 48 kHz (§4.2).
            return Some((u32::from(data[9]), 48_000));
        }
        None
    }
}

/// The harvested media description (the `media.get-info` backbone).
#[derive(Debug, Clone)]
pub struct MediaFacts {
    /// The demuxed track list (unfiltered — selection truth is the
    /// engine's wired-limb answer).
    pub tracks: Vec<Track>,
    /// Per-track facts, parallel to `tracks`.
    pub facts: Vec<TrackFact>,
    /// The probe's format id (`avi`).
    pub container: String,
    /// The harvested chapter markers in wire form (§2.10
    /// `media.get-chapters` rows — FX10-A02: the MP4 `tref/chap`/
    /// `chpl` markers and the MKV edition targets flow here; every
    /// chapter-less family opens with the honest empty list).
    pub chapters: Vec<commands::catalog::types::Chapter>,
}

impl MediaFacts {
    /// The media duration in µs: the greatest declared track extent
    /// (`None` when no track declares one).
    #[must_use]
    pub fn duration_us(&self) -> Option<i64> {
        self.facts.iter().filter_map(TrackFact::span_end_us).max()
    }

    /// The fact row for one track id.
    #[must_use]
    pub fn fact_for(&self, id: TrackId) -> Option<&TrackFact> {
        self.facts.iter().find(|fact| fact.id == id)
    }
}

/// The open options every container host receives (today's
/// `open_source` arguments, resolved): the start time, the track
/// selection flags, and the source URI the [`OpenedMedia`] owes the
/// engine's `SessionConfig` (the container modules never see the
/// `SourceSpec` — the resolved URI is host truth).
#[derive(Debug, Clone)]
pub struct OpenOptions {
    /// The resolved source URI (the engine's `SessionConfig.source`).
    pub uri: SourceUri,
    /// `--start-time` (µs), when given.
    pub start_time_us: Option<i64>,
    /// `--no-video`.
    pub no_video: bool,
    /// `--no-audio`.
    pub no_audio: bool,
}

/// What [`open_source`] produced: the wrapped demuxer ready for the
/// engine's [`SessionConfig`](playback_engine::SessionConfig), plus
/// the harvested facts.
pub struct OpenedMedia {
    /// The container demuxer behind the skip/selection wrapper
    /// (the engine consumes it as `dyn Demuxer` — the box is the
    /// seam's whole point: no container type crosses into the
    /// engine).
    pub demuxer: Box<dyn Demuxer>,
    /// The harvested facts.
    pub facts: MediaFacts,
    /// The position the session anchors at (ns; `start_time` or 0).
    pub start_position_ns: i64,
    /// The resolved source URI (the engine's `SessionConfig.source`).
    pub uri: SourceUri,
}

/// Canonicalize a user path and build its `file:` URI through the one
/// shared, platform-aware constructor
/// ([`SourceUri::from_file_path`](media_types::SourceUri::from_file_path)
/// — wave 30's Windows open fix). This file's former hand-rolled
/// percent-encoder (`encode_path`) is retired here; its byte-exact
/// vectors moved to media-types and pin the constructor there (w30.1).
///
/// # Errors
/// `inaccessible` when the path does not exist / cannot be resolved
/// (the canonicalize failure is the truth — `input`'s own resolver
/// would hit the same wall later); the canonical tail below owns the
/// rest.
fn file_uri(path: &Path) -> Result<SourceUri, CommandError> {
    let canonical: PathBuf = std::fs::canonicalize(path).map_err(|err| {
        CommandError::new(
            Stage::Input,
            ErrorCode::Inaccessible,
            format!("cannot resolve {}: {err}", path.display()),
        )
    })?;
    file_uri_from_canonical(&canonical)
}

/// The canonical tail every local open lane shares (audit B §4 D.3):
/// the `is_file` host pre-check, the non-UTF-8 refusal, then the
/// shared constructor. Split out so the `file:` URL arm of
/// [`open_source`] — which reaches a canonical path through
/// `input::resolve_file` instead of `std::fs::canonicalize` — runs
/// the exact same checks and mints the exact same canonical URI:
/// `open C:\x.mp4`, `open file:///C:/x.mp4` and
/// `open file://localhost/C:/x.mp4` are one behavior.
///
/// # Errors
/// `inaccessible` when the canonical path is not a regular file (a
/// directory is an input-truth refusal, not an unsupported-format
/// one — 66 EX_NOINPUT, the unsupported-path suite's contract);
/// `unsupported` for non-UTF-8 paths and the constructor's typed
/// refusals (UNC network paths are not local-file sources).
fn file_uri_from_canonical(canonical: &Path) -> Result<SourceUri, CommandError> {
    if !canonical.is_file() {
        return Err(CommandError::new(
            Stage::Input,
            ErrorCode::Inaccessible,
            format!("not a regular file: {}", canonical.display()),
        ));
    }
    let text = canonical.to_str().ok_or_else(|| {
        CommandError::new(
            Stage::Input,
            ErrorCode::Unsupported,
            "the path is not valid UTF-8",
        )
    })?;
    SourceUri::from_file_path(text).map_err(|err| {
        // The constructor's refusals (`uri.file.unc-path`, the
        // defensive `uri.file.invalid`) are engine-typed; bridge
        // through the single EngineError→CommandError seam (stage
        // Open → Input, Unsupported kind → Unsupported code) and
        // name the offending path the way `access_refusal` names its
        // URI (redaction-safe at construction).
        let base = wire_error(&err);
        CommandError::new(
            base.stage,
            base.code,
            format!("{}: {}", base.message, canonical.display()),
        )
        .with_detail("code", err.context.code.as_str())
    })
}

/// The whole open path (probe → demuxer pre-pass → wrapper), producing
/// an [`OpenedMedia`]. The production half: the real hardened ureq
/// transport (`SchemeRegistry::new()` — rustls TLS always on, bounded
/// redirects, the 6.A1b/6.A1c client) serves every `http(s)` source.
///
/// # Errors
/// Typed [`CommandError`]s at the honest stages: `input` (access),
/// `probe` (no/unknown signature), `demux` (header parse, seek range).
pub fn open_source(
    source: &commands::catalog::types::SourceSpec,
    start_time_us: Option<i64>,
    no_video: bool,
    no_audio: bool,
) -> Result<OpenedMedia, CommandError> {
    open_source_with(source, start_time_us, no_video, no_audio, None)
}

/// [`open_source`] with an injectable HTTP transport: `None` rides the
/// production ureq client; `Some(mock)` is the in-process test seam
/// (the streaming crate's mockhttp server + client — a REAL socket on
/// loopback, so the ranged resource, the probe and the container
/// registry all run their true code; only the TLS-capable transport is
/// substituted, which a plain-`http` loopback URL cannot tell apart).
#[allow(clippy::too_many_arguments)]
fn open_source_with(
    source: &commands::catalog::types::SourceSpec,
    start_time_us: Option<i64>,
    no_video: bool,
    no_audio: bool,
    fetch: Option<std::sync::Arc<dyn streaming::fetch::HttpFetch>>,
) -> Result<OpenedMedia, CommandError> {
    // The open lanes produce BOTH the session's source URI and the
    // seekable stream — the file lanes pair the canonical `file:` URI
    // with `input`'s FileAccess, the http lane pairs the ranged
    // resource's own (post-redirect) URI with itself. Everything
    // downstream (probe, container registry, facts pre-pass) is
    // shared verbatim: one pipeline, three access spellings.
    let (uri, stream) = match source {
        commands::catalog::types::SourceSpec::File { path } => {
            let uri = file_uri(path)?;
            let stream = input::FileAccess::new()
                .open(&uri)
                .map_err(|err| access_refusal(&err, &uri))?;
            (uri, stream)
        }
        commands::catalog::types::SourceSpec::Url { url } => {
            // The routing fix (audit B §4 D.3): a `file:` URL is a
            // local-file source spelled as a URI — resolve it through
            // the same `input` seam the access stack uses, then run
            // the shared canonical tail so the session carries the
            // constructor's canonical URI, not the URL spelling. An
            // `http(s)` URL opens through the streaming crate (w31.3:
            // the Phase-6 gap closes for progressive/ranged HTTP).
            // Every other scheme keeps the honest host-capability
            // refusal naming its blocked lane (exit 69).
            let parsed = SourceUri::parse(url).map_err(|err| {
                CommandError::new(
                    Stage::Input,
                    ErrorCode::InvalidArgument,
                    format!("the URL source is not a valid URI: {err}"),
                )
                .with_detail("scheme", url.split(':').next().unwrap_or("?"))
            })?;
            match parsed.scheme().as_str() {
                "file" => {
                    let path = input::resolve_file(&parsed)
                        .map_err(|err| access_refusal(&err, &parsed))?;
                    let uri = file_uri_from_canonical(&path)?;
                    let stream = input::FileAccess::new()
                        .open(&uri)
                        .map_err(|err| access_refusal(&err, &uri))?;
                    (uri, stream)
                }
                "http" | "https" => open_http_source(url, fetch)?,
                scheme => {
                    return Err(CommandError::new(
                        Stage::Input,
                        ErrorCode::UnsupportedForHost,
                        format!(
                            "the {scheme} streaming lane is not implemented \
                             (blocked v1 — docs/feature-matrix.toml): {url}"
                        ),
                    )
                    .with_detail("scheme", scheme));
                }
            }
        }
    };
    // 2. Probe (the 2.A2 bounded window; non-consuming).
    let mut stream = stream;
    let registry = media_probe::ProbeRegistry::with_builtins();
    let config = media_probe::ProbeConfig::default();
    let report = media_probe::probe_stream(&registry, &mut *stream, &config)
        .map_err(|err| wire_error(&err))?;
    let container = report.format.as_str().to_string();
    // 3. The container-host registry (§4.4): the single dispatch — a
    //    wired family constructs + pre-passes + wraps its demuxer;
    //    anything else is the honest typed refusal (format named).
    let opts = OpenOptions {
        uri,
        start_time_us,
        no_video,
        no_audio,
    };
    crate::containers::open(&container, stream, &opts)
}

/// The `http(s)` open lane (w31.3): the streaming crate's
/// [`RangedResource`](streaming::ranged::RangedResource) — ranged
/// windows with the linear-scan no-range fallback — serving the same
/// [`plugin_api::access::SourceStream`] contract the file lane's
/// `FileAccess` serves, so the probe and the container registry run
/// verbatim. The session's URI is the resource's own (post-redirect
/// identity: what actually serves the bytes, not the spelled URL).
///
/// # Errors
/// Typed [`CommandError`]s: `InvalidArgument` for a URL the fetch port
/// refuses to parse; the ranged resource's own `EngineError`s through
/// the shared [`wire_error`] seam (network unreachable, budget,
/// redirect policy — all stage-`Open` truths).
fn open_http_source(
    url: &str,
    fetch: Option<std::sync::Arc<dyn streaming::fetch::HttpFetch>>,
) -> Result<(SourceUri, Box<dyn plugin_api::access::SourceStream>), CommandError> {
    // Parse through the fetch port's own URL grammar first (pure — a
    // structurally invalid reference never opens a socket).
    streaming::fetch::Url::parse(url).map_err(|err| {
        CommandError::new(
            Stage::Input,
            ErrorCode::InvalidArgument,
            format!("the http(s) URL was refused by the fetch port: {err}"),
        )
        .with_detail("scheme", url.split(':').next().unwrap_or("?"))
    })?;
    let config = streaming::ranged::RangedConfig::default();
    let resource = match fetch {
        Some(fetch) => streaming::ranged::RangedResource::open(fetch, url, config),
        None => streaming::schemes::SchemeRegistry::new().open_http(
            &streaming::fetch::Url::parse(url)
                .unwrap_or_else(|err| unreachable!("the URL parsed one call ago: {err}")),
            config,
        ),
    }
    .map_err(|err| wire_error(&err))?;
    let uri = resource.uri().clone();
    Ok((uri, Box::new(resource)))
}

/// A demuxer behind the CLI's open options: track selection
/// (`--no-video`/`--no-audio`) and the start-position skip filter.
/// Generic over the inner demuxer (§4.3.1 — the skip/selection/filter
/// logic was never AVI-specific; the wrapper is the shared half of
/// every per-container wiring unit, and the engine consumes the
/// result as `dyn Demuxer`).
///
/// `start()` answers the track list minus disabled kinds (the engine
/// wires limbs only for what it sees — an all-disabled media lands in
/// the engine's honest `NoDecodableTrack` failure). Packets of
/// disabled tracks still flow from the inner demuxer; the engine
/// drops them at the unwired-track boundary, exactly as it does for
/// subtitle/data tracks. Packets that predate [`Self::skip_until_ns`]
/// (converted per-track through the harvested bases) are dropped here
/// — they are the pre-landing rewalk the seek query described.
pub struct SelectDemuxer<D: Demuxer> {
    inner: D,
    skip_until_ns: Option<i64>,
    bases: Vec<(TrackId, TimeBase)>,
    disable_video: bool,
    disable_audio: bool,
}

impl<D: Demuxer> SelectDemuxer<D> {
    /// Wrap a started demuxer with the harvested track bases, the
    /// open-time skip watermark (ns; `None` when no `--start-time`)
    /// and the selection flags.
    pub(crate) fn new(
        inner: D,
        skip_until_ns: Option<i64>,
        bases: Vec<(TrackId, TimeBase)>,
        disable_video: bool,
        disable_audio: bool,
    ) -> SelectDemuxer<D> {
        SelectDemuxer {
            inner,
            skip_until_ns,
            bases,
            disable_video,
            disable_audio,
        }
    }

    /// Whether the packet's presentation stamp predates the skip
    /// watermark. Unjudgeable stamps (missing pts, unknown base,
    /// unconvertible) are passed through — never dropped on a guess.
    fn before_skip(&self, packet: &media_types::Packet) -> bool {
        let Some(skip_ns) = self.skip_until_ns else {
            return false;
        };
        let Stamp::Present(pts) = packet.pts else {
            return false;
        };
        if !self.bases.iter().any(|(id, _)| *id == packet.track) {
            return false;
        }
        match pts.convert(&media_clock::NANO_BASE) {
            Ok(ns) => ns.ticks < skip_ns,
            Err(_) => false,
        }
    }
}

impl<D: Demuxer> Demuxer for SelectDemuxer<D> {
    fn start(&mut self) -> Result<Vec<Track>, EngineError> {
        let tracks = self.inner.start()?;
        Ok(tracks
            .into_iter()
            .filter(|track| match track.kind {
                MediaKind::Video => !self.disable_video,
                MediaKind::Audio => !self.disable_audio,
                _ => false,
            })
            .collect())
    }

    fn next_event(&mut self) -> Result<DemuxEvent, EngineError> {
        loop {
            match self.inner.next_event()? {
                DemuxEvent::Packet(packet) => {
                    if self.before_skip(&packet) {
                        continue;
                    }
                    return Ok(DemuxEvent::Packet(packet));
                }
                other => return Ok(other),
            }
        }
    }

    fn seek(&mut self, target: TimeSpan) -> Result<TimeSpan, EngineError> {
        self.inner.seek(target)
    }

    fn seekability(&self) -> SeekSupport {
        // The engine's seek-flow step 1 asks the demuxer (doc 03 §6):
        // the wrapper adds no capability the inner demuxer does not
        // have (e.g. AVI's idx1 → `Fast { indexed }`, no index → the
        // bounded slow scan, broken → the honest `None`). The trait
        // default would answer `None` and refuse every native seek
        // typed — forwarded, not invented.
        self.inner.seekability()
    }

    fn reanchor(&mut self, target: TimeSpan) -> Result<TimeSpan, EngineError> {
        // Doc 03 §6 step 4 through the wrapper: the inner demuxer's
        // compute-then-commit `reanchor` (contract D4 — a failure
        // leaves it at its pre-seek position). The open-time skip
        // watermark dies here: the landing is the new position
        // truth, and a `--start-time` filter left standing would
        // drop every packet of a backward seek below the start time
        // (the pre-roll would starve and the media would end at the
        // landing — honest-looking, wrong).
        let landed = self.inner.reanchor(target)?;
        self.skip_until_ns = None;
        Ok(landed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(relative: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures")
            .join(relative)
    }

    /// The parent fixture opens end-to-end through the real access →
    /// probe → demuxer path, with the recorded track facts.
    #[test]
    fn parent_fixture_opens_with_expected_facts() {
        let opened = match open_source(
            &commands::catalog::types::SourceSpec::File {
                path: fixture("generated/valid/avi_mjpeg_pcm.avi"),
            },
            None,
            false,
            false,
        ) {
            Ok(opened) => opened,
            Err(err) => unreachable!("{err}"),
        };
        assert_eq!(opened.facts.container, "avi");
        assert_eq!(opened.facts.tracks.len(), 2);
        assert_eq!(opened.facts.duration_us(), Some(2_000_000));
        let video = opened
            .facts
            .facts
            .iter()
            .find(|f| f.kind == MediaKind::Video);
        let audio = opened
            .facts
            .facts
            .iter()
            .find(|f| f.kind == MediaKind::Audio);
        match (video, audio) {
            (Some(v), Some(a)) => {
                assert_eq!(v.codec, "mjpeg");
                // 30 fps → one frame every 33_333_333..33_333_334 ns.
                assert!(
                    matches!(v.frame_ns, Some(33_333_333..=33_333_334)),
                    "{:?}",
                    v.frame_ns
                );
                assert_eq!(a.codec, "pcm_s16le");
                assert_eq!(a.pcm, Some((2, 44100)));
            }
            other => unreachable!("expected video+audio facts: {other:?}"),
        }
        assert_eq!(opened.start_position_ns, 0);
    }

    /// A start-time past the duration clamps (doc 05 §2.4), and the
    /// seek query validates the target against the real index. The
    /// skip watermark is asserted behaviorally (through the trait
    /// object — the wrapper is a `dyn Demuxer` from here on): every
    /// packet that survives the wrapper lands at/after the clamped
    /// target, and a target clamped to the duration admits no packet
    /// before the end.
    #[test]
    fn start_time_clamps_to_duration() {
        let mut opened = match open_source(
            &commands::catalog::types::SourceSpec::File {
                path: fixture("generated/valid/avi_mjpeg_pcm.avi"),
            },
            Some(9_999_999),
            false,
            false,
        ) {
            Ok(opened) => opened,
            Err(err) => unreachable!("{err}"),
        };
        assert_eq!(opened.start_position_ns, 2_000_000_000);
        let _tracks = opened
            .demuxer
            .start()
            .unwrap_or_else(|e| unreachable!("{e}"));
        let mut packets = 0u32;
        loop {
            match opened.demuxer.next_event() {
                Ok(DemuxEvent::Packet(packet)) => {
                    packets += 1;
                    if let Stamp::Present(pts) = packet.pts {
                        let ns = pts
                            .convert(&media_clock::NANO_BASE)
                            .unwrap_or_else(|e| unreachable!("{e:?}"));
                        assert!(
                            ns.ticks >= 2_000_000_000,
                            "packet before the clamped start survived: {}",
                            ns.ticks
                        );
                    }
                }
                Ok(DemuxEvent::EndOfStream) => break,
                Ok(_) => {}
                Err(err) => unreachable!("{err}"),
            }
        }
        // The whole media predates a target clamped to its end.
        assert_eq!(packets, 0);
    }

    /// The wrapper's generalization is real, not cosmetic (§4.3.1):
    /// `SelectDemuxer` instantiates over a NON-AVI demuxer — the WAV
    /// demuxer over the shared WAV fixture — without touching the
    /// registry (wiring `wav` is the 6.OPW-wav unit's file, not this
    /// card's). The kind filter and the skip watermark behave exactly
    /// as over AVI: bases come from the started demuxer's own tracks.
    #[test]
    fn select_demuxer_is_generic_over_a_non_avi_demuxer() {
        let bytes: std::sync::Arc<[u8]> =
            std::fs::read(fixture("generated/valid/wav_pcm_s16le_44k1_st.wav"))
                .unwrap_or_else(|e| unreachable!("fixture unreadable: {e}"))
                .into();
        let started = |skip: Option<i64>| -> (SelectDemuxer<demux::wav::WavDemuxer>, usize) {
            let stream = demux::avi::test_support::mem_stream(bytes.clone())
                .unwrap_or_else(|e| unreachable!("{e}"));
            let mut demuxer =
                demux::wav::WavDemuxer::new(stream).unwrap_or_else(|e| unreachable!("{e}"));
            let tracks = demuxer.start().unwrap_or_else(|e| unreachable!("{e}"));
            let count = tracks.len();
            let bases = tracks
                .iter()
                .map(|track| (track.id, track.timing.base))
                .collect();
            (
                SelectDemuxer::new(demuxer, skip, bases, false, false),
                count,
            )
        };
        // The selection filter: --no-video keeps a video-less media's
        // audio track (filtering is by kind, not by codec).
        let (mut wrapper, track_count) = started(None);
        assert_eq!(track_count, 1, "the fixture is one audio track");
        let visible = wrapper.start().unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(visible.len(), 1);
        // The skip watermark: a target past the whole media drops every
        // packet — the wrapper answers the end of stream without
        // emitting one.
        let (mut skipping, _) = started(Some(i64::MAX / 2));
        let _ = skipping.start().unwrap_or_else(|e| unreachable!("{e}"));
        let mut packets = 0u32;
        loop {
            match skipping.next_event() {
                Ok(DemuxEvent::Packet(_)) => packets += 1,
                Ok(DemuxEvent::EndOfStream) => break,
                Ok(_) => {}
                Err(err) => unreachable!("{err}"),
            }
        }
        assert_eq!(packets, 0, "every WAV packet predates the watermark");
    }

    /// Pure garbage: the probe's honest typed unknown (stage probe,
    /// code unsupported), not a demux-stage crash.
    #[test]
    fn garbage_file_is_a_probe_stage_refusal() {
        let garbage = std::env::temp_dir().join("lumen-cli-garbage.bin"); // lumen-allow-literal: cfg(test) scratch filename — test-only, never a shipped surface
        std::fs::write(&garbage, [0x37u8, 0x13, 0x00, 0x42, 0xff, 0xee].repeat(64)).ok();
        match open_source(
            &commands::catalog::types::SourceSpec::File {
                path: garbage.clone(),
            },
            None,
            false,
            false,
        ) {
            Err(err) => {
                assert_eq!(err.stage, Stage::Probe, "{err}");
                assert_eq!(err.code, ErrorCode::Unsupported, "{err}");
            }
            Ok(_) => unreachable!("garbage must not open"),
        }
        std::fs::remove_file(&garbage).ok();
    }

    /// A magic-broken class-B derivative (flip16 breaks RIFF[2]):
    /// probe-stage refusal naming the sniffed bytes.
    #[test]
    fn magic_broken_derivative_is_refused_at_probe() {
        match open_source(
            &commands::catalog::types::SourceSpec::File {
                path: fixture("generated/malformed/avi_mjpeg_pcm__flip16.avi"),
            },
            None,
            false,
            false,
        ) {
            Err(err) => {
                assert_eq!(err.stage, Stage::Probe, "{err}");
                assert_eq!(err.code, ErrorCode::Unsupported, "{err}");
                assert!(err.message.contains("sniffed"), "{err}");
            }
            Ok(_) => unreachable!("a magic-broken file must not open"),
        }
    }

    /// A missing file: the input-stage inaccessible truth.
    #[test]
    fn missing_file_is_inaccessible() {
        match open_source(
            &commands::catalog::types::SourceSpec::File {
                path: fixture("generated/valid/no-such-file.avi"),
            },
            None,
            false,
            false,
        ) {
            Err(err) => {
                assert_eq!(err.stage, Stage::Input, "{err}");
                assert_eq!(err.code, ErrorCode::Inaccessible, "{err}");
            }
            Ok(_) => unreachable!("a missing file must not open"),
        }
    }

    /// URL sources with a blocked scheme (rtsp and friends): the
    /// honest host-capability refusal naming the blocked lane (w31.3:
    /// `http(s)` now opens through the streaming crate, so the
    /// refusal is scheme-specific truth, not a blanket Phase-6 gap).
    #[test]
    fn blocked_scheme_urls_refuse_naming_the_lane() {
        match open_source(
            &commands::catalog::types::SourceSpec::Url {
                url: "rtsp://camera.local/stream/1".to_string(), // lumen-allow-literal: test-double URL on a reserved/example host — never a shipped endpoint
            },
            None,
            false,
            false,
        ) {
            Err(err) => {
                assert_eq!(err.code, ErrorCode::UnsupportedForHost, "{err}");
                assert_eq!(err.stage, Stage::Input, "{err}");
                assert!(err.message.contains("rtsp"), "{err}");
                assert!(
                    err.message.contains("not implemented"),
                    "the refusal names the blocked lane: {err}"
                );
                assert!(!err.message.contains("Phase 6"), "{err}");
            }
            Ok(_) => unreachable!("a blocked scheme must not open"),
        }
    }

    /// The `http(s)` open lane (w31.3) through the REAL open path: the
    /// streaming crate's mockhttp server (a real loopback socket)
    /// serves a WAV fixture body with `Range` support; the ranged
    /// resource opens it, the probe identifies the container, and the
    /// registry constructs the demuxer — the SAME downstream pipeline
    /// the file lane runs, proven by the audio track's facts. The
    /// session URI is the resource's own http identity.
    #[test]
    fn http_url_opens_through_the_ranged_resource() {
        use std::sync::Arc;
        let body = std::fs::read(fixture("generated/valid/wav_pcm_s16le_44k1_st.wav"))
            .unwrap_or_else(|e| unreachable!("fixture unreadable: {e}"));
        let server =
            streaming::mockhttp::MockServer::spawn(streaming::mockhttp::MockConfig::body(body))
                .unwrap_or_else(|e| unreachable!("mock server: {e}"));
        let url = server.url("media.wav");
        let opened = open_source_with(
            &commands::catalog::types::SourceSpec::Url { url: url.clone() },
            None,
            false,
            false,
            Some(Arc::new(server.client())),
        )
        .unwrap_or_else(|e| unreachable!("an http WAV must open: {e}"));
        assert_eq!(
            opened.uri.raw(),
            &url,
            "the session carries the resource's own (post-redirect) URI"
        );
        assert_eq!(opened.facts.container.as_str(), "wav");
        assert!(
            opened
                .facts
                .tracks
                .iter()
                .any(|t| t.kind == media_types::MediaKind::Audio),
            "the WAV's audio track must be present: {:?}",
            opened.facts.tracks
        );
        // The request log proves the ranged path did real network
        // work over the socket: the open's bounded probe + header
        // reads ride range requests (payload streaming is playback's).
        assert!(
            !server.requests().is_empty(),
            "the open must have exercised the transport"
        );
        assert!(
            server
                .requests()
                .iter()
                .any(|request| request.header("Range").is_some()),
            "the open reads ride ranged requests"
        );
    }

    /// The `file:` URL open lane (audit B §4 D.3): a `file:` URL is a
    /// local-file source — the Url arm resolves it through `input` and
    /// runs the shared canonical tail, so it opens with the SAME facts
    /// as the path-spelled pin above (`parent_fixture_opens…`) and the
    /// session carries the constructor's canonical URI, not the URL
    /// spelling. Both accepted spellings prove it: the empty-authority
    /// form and the `localhost` form (RFC 8089 §E.3.1/C.1).
    #[test]
    fn file_url_sources_open_like_path_sources() {
        let canonical = std::fs::canonicalize(fixture("generated/valid/avi_mjpeg_pcm.avi"))
            .unwrap_or_else(|e| unreachable!("fixture unreadable: {e}"));
        let text = canonical
            .to_str()
            .unwrap_or_else(|| unreachable!("fixture path is UTF-8"));
        let expected = SourceUri::from_file_path(text).unwrap_or_else(|e| unreachable!("{e}"));
        for url in [
            expected.raw().to_string(),
            format!("file://localhost{text}"),
        ] {
            let opened = match open_source(
                &commands::catalog::types::SourceSpec::Url { url },
                None,
                false,
                false,
            ) {
                Ok(opened) => opened,
                Err(err) => unreachable!("{err}"),
            };
            assert_eq!(opened.facts.container, "avi");
            assert_eq!(opened.facts.tracks.len(), 2);
            assert_eq!(opened.facts.duration_us(), Some(2_000_000));
            // One behavior with the File arm: the canonical URI is the
            // shared constructor's mint for the resolved path.
            assert_eq!(opened.uri, expected);
        }
    }

    // The retired `encode_path`'s byte-exact vectors
    // (`path_encoder_escapes_the_delimiters`, deleted by the wave-30
    // routing fix) moved to media-types in w30.1 and now pin the
    // shared constructor there (`from_file_path_is_byte_exact_for_posix`).

    /// The queue-plan join (card 3.B3): the shipped product figures
    /// build a plan; schema-range violations surface as typed
    /// `CommandError`s naming the axis — reject, never clamp.
    #[test]
    fn queue_plan_join_maps_product_limits_or_refuses_typed() {
        let plan = queue_plan_from_product_limits(
            PRODUCT_QUEUE_PACKETS_AUDIO,
            PRODUCT_QUEUE_PACKETS_VIDEO,
        )
        .unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(
            plan.audio.max_packets.get(),
            PRODUCT_QUEUE_PACKETS_AUDIO as usize
        );
        assert_eq!(
            plan.video.max_packets.get(),
            PRODUCT_QUEUE_PACKETS_VIDEO as usize
        );

        let err = match queue_plan_from_product_limits(63, 512) {
            Ok(_) => unreachable!("below the floor must refuse"),
            Err(err) => err,
        };
        assert_eq!(err.code, ErrorCode::InvalidArgument);
        assert!(err.message.contains("audio"), "{err}");
        assert!(err.message.contains("floor"), "{err}");

        let err = match queue_plan_from_product_limits(1024, 4097) {
            Ok(_) => unreachable!("above the ceiling must refuse"),
            Err(err) => err,
        };
        assert!(err.message.contains("video"), "{err}");
        assert!(err.message.contains("ceiling"), "{err}");
    }

    // -- FX5-A07: the engine seek lane's host half ---------------------
    //
    // The engine's only in-session seek entry is `Demuxer::reanchor`
    // (playback-engine pipeline.rs:1499 → this wrapper at :606 → the
    // inner demuxer). The audit executed every MP4 seek as
    // `TimingSeekFailed … plugin.demux.reanchor.unsupported` with
    // `seekable: true` (wave-20 F-001): these tests pin that the
    // wrapper itself forwards BOTH halves verbatim — the capability
    // query and the acting call — so the failure above is provably
    // the inner demuxer's default refusal, never a swallowed seam.

    use std::sync::{Arc, Mutex};

    /// The lane fixture's tick base: one tick = one millisecond.
    fn lane_base() -> TimeBase {
        TimeBase::new(1, 1_000).unwrap_or_else(|e| unreachable!("{e}"))
    }

    /// One audio track in the lane fixture's base.
    fn lane_track() -> Track {
        Track {
            id: TrackId::new(0),
            stream: media_types::StreamId::new(0),
            kind: MediaKind::Audio,
            language: None,
            codec: media_types::ids::CodecDescriptor::new("lane-pcm")
                .unwrap_or_else(|e| unreachable!("{e}")),
            title: None,
            flags: media_types::TrackFlags::NONE,
            timing: media_types::TrackTiming {
                span: TimeSpan {
                    start: Stamp::Present(Timestamp::new(0, lane_base())),
                    end: Stamp::Present(Timestamp::new(500, lane_base())),
                },
                base: lane_base(),
                gaps: Vec::new(),
            },
        }
    }

    /// One lane packet at `pts_ms` (the track's own base).
    fn lane_packet(pts_ms: i64) -> media_types::Packet {
        media_types::Packet {
            track: TrackId::new(0),
            pts: Stamp::Present(Timestamp::new(pts_ms, lane_base())),
            dts: Stamp::Missing,
            duration: Some(media_types::Duration::Known(media_types::Nanoseconds(
                1_000_000,
            ))),
            data: SharedBytes::from_static(&[0x1au8; 32]),
            keyframe: true,
            discontinuity: false,
            generation: media_types::GenerationId::FIRST,
        }
    }

    /// A present stamp's ticks (the lane's single base).
    fn lane_ticks(stamp: &Stamp) -> i64 {
        match stamp {
            Stamp::Present(ts) => ts.ticks,
            Stamp::Missing => unreachable!("lane stamps are present"),
        }
    }

    /// A scripted inner demuxer whose `reanchor` is instrumented: it
    /// records the exact target the wrapper handed it (into `seen`) and
    /// lands at the packet ≤ the target, compute-then-commit (D4).
    struct AnchoredInner {
        packets: Vec<media_types::Packet>,
        cursor: usize,
        seen: Arc<Mutex<Option<i64>>>,
    }

    impl AnchoredInner {
        /// 11 packets at 50 ms strides (0..=500 ms) plus the shared
        /// target-recording cell the test keeps a clone of.
        fn new() -> (AnchoredInner, Arc<Mutex<Option<i64>>>) {
            let packets = (0..=10)
                .map(|step| lane_packet(i64::from(step) * 50))
                .collect();
            let seen = Arc::new(Mutex::new(None));
            (
                AnchoredInner {
                    packets,
                    cursor: 0,
                    seen: Arc::clone(&seen),
                },
                seen,
            )
        }
    }

    impl Demuxer for AnchoredInner {
        fn start(&mut self) -> Result<Vec<Track>, EngineError> {
            Ok(vec![lane_track()])
        }
        fn next_event(&mut self) -> Result<DemuxEvent, EngineError> {
            match self.packets.get(self.cursor) {
                Some(packet) => {
                    let packet = packet.clone();
                    self.cursor += 1;
                    Ok(DemuxEvent::Packet(packet))
                }
                None => Ok(DemuxEvent::EndOfStream),
            }
        }
        fn seek(&mut self, _target: TimeSpan) -> Result<TimeSpan, EngineError> {
            // The pure query never moves anything (doc 03 §6: the
            // acting half is `reanchor`).
            Ok(TimeSpan::UNKNOWN)
        }
        fn seekability(&self) -> SeekSupport {
            SeekSupport::Fast { indexed: true }
        }
        fn reanchor(&mut self, target: TimeSpan) -> Result<TimeSpan, EngineError> {
            let Stamp::Present(ts) = target.start else {
                unreachable!("lane tests target present stamps");
            };
            // The seam's whole question: the wrapper handed the inner
            // the engine's target verbatim — recorded, not guessed.
            *self
                .seen
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(ts.ticks);
            // The keyframe-safe packet ≤ the target (all keyframes).
            let landing = self
                .packets
                .iter()
                .rposition(|packet| lane_ticks(&packet.pts) <= ts.ticks)
                .unwrap_or(0);
            self.cursor = landing;
            Ok(TimeSpan {
                start: self.packets[landing].pts,
                end: Stamp::Missing,
            })
        }
    }

    /// The pre-FX5-A01 `Mp4Demuxer` shape exactly: the capability
    /// claims `Fast` while the trait-default `reanchor` refuses typed
    /// (plugin-api demux.rs:113-120) — the pair the audit executed as
    /// wave-20 F-001. Deliberately NO `reanchor` override.
    struct UnanchoredInner {
        packets: Vec<media_types::Packet>,
        cursor: usize,
    }

    impl UnanchoredInner {
        fn new() -> UnanchoredInner {
            UnanchoredInner {
                packets: (0..=10)
                    .map(|step| lane_packet(i64::from(step) * 50))
                    .collect(),
                cursor: 0,
            }
        }
    }

    impl Demuxer for UnanchoredInner {
        fn start(&mut self) -> Result<Vec<Track>, EngineError> {
            Ok(vec![lane_track()])
        }
        fn next_event(&mut self) -> Result<DemuxEvent, EngineError> {
            match self.packets.get(self.cursor) {
                Some(packet) => {
                    let packet = packet.clone();
                    self.cursor += 1;
                    Ok(DemuxEvent::Packet(packet))
                }
                None => Ok(DemuxEvent::EndOfStream),
            }
        }
        fn seek(&mut self, _target: TimeSpan) -> Result<TimeSpan, EngineError> {
            Ok(TimeSpan::UNKNOWN)
        }
        fn seekability(&self) -> SeekSupport {
            // The claimed capability the engine's step-1 consult reads.
            SeekSupport::Fast { indexed: true }
        }
    }

    /// The wrapper forwards `reanchor` verbatim — the engine's only
    /// acting seek entry — and a SUCCESSFUL landing clears the
    /// open-time skip watermark (demux_host.rs:616): a backward seek
    /// below a live `--start-time` watermark must not starve on the
    /// pre-roll the watermark would still drop.
    #[test]
    fn fx5_a07_wrapper_forwards_reanchor_and_clears_the_skip_watermark() {
        let (inner, seen) = AnchoredInner::new();
        let mut wrapper = SelectDemuxer::new(
            inner,
            Some(350_000_000),
            vec![(TrackId::new(0), lane_base())],
            false,
            false,
        );
        // Control: the watermark is live — the wrapper's `next_event`
        // drops every packet below 350 ms (the first survivor is the
        // watermark's own stride).
        match wrapper.next_event() {
            Ok(DemuxEvent::Packet(packet)) => {
                assert_eq!(lane_ticks(&packet.pts), 350);
            }
            other => unreachable!("a packet at the watermark must survive: {other:?}"),
        }
        // A backward reanchor BELOW the watermark: the wrapper must
        // hand the inner demuxer the engine's target verbatim.
        let target = TimeSpan {
            start: Stamp::Present(Timestamp::new(250, lane_base())),
            end: Stamp::Missing,
        };
        let landed = match wrapper.reanchor(target) {
            Ok(span) => span,
            Err(err) => unreachable!("the anchored inner must land: {err}"),
        };
        let seen_ticks = *seen.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(
            seen_ticks,
            Some(250),
            "the target reached the inner verbatim"
        );
        assert_eq!(
            lane_ticks(&landed.start),
            250,
            "the inner's own keyframe-safe landing (the packet ≤ the target)"
        );
        // The watermark died with the landing: the 250 ms packet —
        // BELOW the old 350 ms watermark — now flows, and the rest of
        // the media plays out to the end from the landing.
        match wrapper.next_event() {
            Ok(DemuxEvent::Packet(packet)) => {
                assert_eq!(lane_ticks(&packet.pts), 250, "the landing packet flows");
            }
            other => unreachable!("the landing packet must flow: {other:?}"),
        }
        let mut packets = 0u32;
        loop {
            match wrapper.next_event() {
                Ok(DemuxEvent::Packet(_)) => packets += 1,
                Ok(DemuxEvent::EndOfStream) => break,
                Ok(_) => {}
                Err(err) => unreachable!("{err}"),
            }
        }
        assert_eq!(packets, 5, "the five strides after the consumed landing");
    }

    /// An inner demuxer that only CLAIMS seekability (the pre-FX5-A01
    /// `Mp4Demuxer` shape) gets its typed default refusal propagated
    /// through the wrapper — never swallowed into a success — and the
    /// failed seek leaves the wrapper exactly where it stood (D4: the
    /// open-time watermark survives, so playback keeps filtering at the
    /// old position).
    #[test]
    fn fx5_a07_unsupported_inner_reanchor_propagates_typed_and_keeps_the_watermark() {
        let inner = UnanchoredInner::new();
        let mut wrapper = SelectDemuxer::new(
            inner,
            Some(350_000_000),
            vec![(TrackId::new(0), lane_base())],
            false,
            false,
        );
        // The capability half forwards too — the engine's step-1
        // consult (`pipeline.seekability`) reads the inner truth: the
        // "seekable: true" of the executed F-001, not the wrapper's
        // invention (and not a swallowed `None`).
        assert_eq!(
            wrapper.seekability(),
            SeekSupport::Fast { indexed: true },
            "the inner's declared capability forwards through the wrapper"
        );
        let target = TimeSpan {
            start: Stamp::Present(Timestamp::new(250, lane_base())),
            end: Stamp::Missing,
        };
        let err = match wrapper.reanchor(target) {
            Ok(_) => unreachable!("the default refusal must propagate, never a fake success"),
            Err(err) => err,
        };
        assert_eq!(err.stage, media_types::PipelineStage::Demux);
        assert!(matches!(
            err.kind,
            media_types::ErrorKind::Unsupported { .. }
        ));
        assert_eq!(err.context.code, "plugin.demux.reanchor.unsupported");
        // D4 at the wrapper seam: the failed reanchor cleared nothing —
        // the first surviving packet is still the watermark's own
        // stride (a cleared watermark would have answered 0 ms).
        match wrapper.next_event() {
            Ok(DemuxEvent::Packet(packet)) => {
                assert_eq!(
                    lane_ticks(&packet.pts),
                    350,
                    "the watermark survives the refusal"
                );
            }
            other => unreachable!("the old filter must keep answering: {other:?}"),
        }
    }
}
