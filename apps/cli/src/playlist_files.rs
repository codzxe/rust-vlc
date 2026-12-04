//! Playlist FILE loading (FX10-A09; FIX-PLAN §5 F3.3 + §0 fact 4) — the
//! consumer the `playlists` crate has lacked since cards 4.D1 / 5.O1a /
//! 5.O1b / 5.O3: REALITY-SCORE rows 077/078/079/082 record the m3u /
//! pls / xspf parsers, the CUE reader and the probe as UNREACHABLE
//! (real, tested, zero shipped consumers), and `lumen open playlist.m3u`
//! dies in the media probe — `open_source`'s probe step
//! (`demux_host.rs:442-448`) answers no-demuxer for text, so the queue
//! can never populate from a file. This module is that loader: bounded
//! read → probe classification → per-format parse → the entries as
//! catalog enqueue items, with every refusal typed. FX14-A02 (row 082
//! `plfmt-cue`, re-landed) retires the module's own last refusal: the
//! CUE arm below is now the cue parser's shipped consumer — one
//! enqueue row per track window (the "CUE music-file lane" section).
//!
//! # The load contract (the FX10-A03 interlock)
//!
//! 1. **Bounded I/O** — at most [`PROBE_PREFIX_BYTES`] (probe.rs's
//!    recommended 4 KiB window) is read for classification; only a
//!    classified playlist reads its remainder (the whole file must be
//!    parsed — a 10 000-entry M3U dwarfs the probe window).
//! 2. **Classification** — [`probe_path`]: media magic wins over the
//!    extension, and playlists need extension AND content agreement.
//!    `Media` and `Unknown` both answer the **fallback signal** below —
//!    neither is a playlist.
//! 3. **Parse** — per format through the crate's own byte doors:
//!    `parse_bytes` (M3U), `parse_pls_bytes`, `parse_xspf_bytes`,
//!    `parse_cue_bytes` (the CUE window mapping below) — the
//!    `parse`/`parse_pls`/`parse_xspf` exports behind the crate's own
//!    UTF-8 guard, so a non-UTF-8 file fails with the CRATE's typed
//!    error, never this layer's guess.
//! 4. **Entry → item** — the crate keeps locations VERBATIM (types.rs
//!    `Entry`: "Never resolved against a base here — that is the
//!    caller's policy"); the policy is this layer's, per the sibling
//!    rule: a URL-shaped location (`scheme://…`, the same classifier
//!    the argv open path uses in `parse.rs`'s `open_command`, so
//!    `http(s)`/`file` and every other scheme stay URL specs — the open
//!    path routes `file` to the filesystem and refuses unsupported
//!    schemes typed) becomes [`SourceSpec::Url`]; every other location
//!    becomes [`SourceSpec::File`] with RELATIVE paths resolved against
//!    the playlist's OWN parent directory — std `Path::join`, never
//!    `resolve_uri` (the RFC 3986 URL half, wrong for filesystem
//!    paths). Titles ride along verbatim.
//! 5. **Bounds** — a playlist with more than [`MAX_PLAYLIST_ENTRIES`]
//!    entries is refused typed (the walk-cap class of probe.rs's
//!    `DEFAULT_MAX_ENTRIES`); the same bound applies to a CUE sheet's
//!    track-window count.
//!
//! # The CUE music-file lane (FX14-A02, row 082 `plfmt-cue`)
//!
//! The typed refusal this module shipped since FX10-A09 ("cue sheets
//! are the music-file lane (Phase-4)") is RETIRED — a classified
//! `.cue` parses through the crate's own byte door
//! (`playlists::parse_cue_bytes`) and maps ONE ENQUEUE ROW PER TRACK
//! WINDOW — the parser's INDEX-01 window set
//! (`CueSheet::track_windows`, one per surviving track), in sheet
//! order:
//!
//! * the row's source is the window's OWN `FILE` (per-window: a
//!   multi-FILE sheet maps each window to its own file), through the
//!   same location policy as the other formats — URL-shaped names
//!   stay [`SourceSpec::Url`] verbatim, everything else joins the
//!   sheet's own parent directory (the CDRWIN convention: FILE names
//!   are relative to the sheet);
//! * the row's title is the track's own `TITLE` verbatim, else the
//!   sheet's own track number as `Track NN` (the number is verbatim
//!   data, not invented metadata — a title-less window still reads as
//!   a numbered track in the queue);
//! * the entry bound applies to the window count.
//!
//! Honest delimits, recorded here and in the queue module:
//!
//! * **The start position is RECORDED, not sought.** Each window's
//!   INDEX-01 start offset rides [`CueWindowItem::start_ns`] through
//!   [`load_cue_windows`] and the queue model's window seam
//!   (`queue.rs`: `QueueItem::start_ns` +
//!   `QueueModel::enqueue_window`) — the queue item CARRIES it; but
//!   the host lane's open path starts playback at FILE START today
//!   (it hands the open no start time), so no code seeks to the
//!   offset. The seek-on-play half is the recorded follow-up.
//! * **The live lane's wire row carries source + title only.** The
//!   §2.9 `PlaylistEnqueueItem` (the wire shape `playlist.load` and
//!   the open lane's playlist-first branch enqueue through) has no
//!   start field, so the live queue's window items carry `start_ns:
//!   None` — the carriage is real on the model, and the wire/host
//!   bridge that lands it in the live queue is the second recorded
//!   follow-up (host.rs is sibling-owned this wave; the wire row is
//!   pinned by its own constructors).
//! * **Pregap/gapless handoff stays the parser's own.** The consumer
//!   maps windows to rows; the pregap arithmetic, the zero-gap joins
//!   and the 13 typed warnings are `cue.rs`'s semantics — this layer
//!   never re-derives them (a window row records the INDEX-01 offset,
//!   never the pregap's earlier edge).
//!
//! # The remote body door (FX14-A05, rows 100/101)
//!
//! [`load_remote_playlist_body`] is the network half's parse door
//! (the file door's twin): the network lane (`crate::net_playlist`)
//! fetches the body over the streaming crate's transport and hands
//! the BYTES here — the URL's own filename carries the extension
//! (query and fragment stripped first), the probe's extension +
//! content agreement classifies exactly as it does for a file
//! (media magic wins — a remote MEDIA url answers the same
//! not-a-playlist fallback signal the open lane falls back on), and
//! the four format arms parse the whole body. Every RELATIVE
//! location resolves against the playlist's URL through the crate's
//! RFC 3986 resolver ([`playlists::resolve_uri`] — the discipline
//! `crates/streaming/src/remote_playlist.rs` documents for remote
//! playlists: absolute references and Windows paths pass through
//! untouched, `../` and `./` join the URL's own directory), so a
//! remote playlist's queue rows are absolute URLs, never filesystem
//! joins. The refusals are the loader's own taxonomy verbatim —
//! including the crate parse failure's `format`/`kind` detail rows.
//!
//! # The error taxonomy (§2.13 — typed, never silent)
//!
//! | case | stage | code | details |
//! |---|---|---|---|
//! | not a playlist (`Unknown` or `Media`) | probe | unsupported | `classification` |
//! | crate parse failure (m3u/pls/xspf/cue) | probe | corrupt | `format`, `kind` |
//! | entries or CUE track windows over the bound | playlist | resource-limit | `limit` |
//! | unreadable file | input | inaccessible | `classification=unreadable` |
//! | a window request for a non-cue playlist | playlist | unsupported | `format=cue` |
//!
//! The **fallback signal** — the not-a-playlist answer — is exactly the
//! pair `stage = probe` + `code = unsupported`: the media probe miss's
//! own shape (the `exit.rs` / `containers` refusal posture). FX10-A03's
//! open lane treats that pair — and, since FX10-R8, the unreadable-file
//! row too (a file that cannot be READ cannot be classified at all: it
//! is classification-INDETERMINATE) — as the signal to continue down
//! the normal media path, never a user-facing failure on that lane (the
//! media path's own access step answers for an unreadable file, with
//! V8's redacted path). Every other row of the table is a real,
//! surfaced refusal. `playlist.load` surfaces BOTH classes to the user
//! (the honest "this file is not a playlist" / "cannot read the
//! playlist file" answers for an explicit load request).

use std::io::Read;
use std::path::Path;

use commands::catalog::types::{PlaylistEnqueueItem, SourceSpec};
use commands::{CommandError, ErrorCode, Stage};
use playlists::probe::{PROBE_PREFIX_BYTES, PlaylistFormat, ProbedKind, probe, probe_path};

/// The entry bound (probe.rs's `DEFAULT_MAX_ENTRIES` walk-cap class,
/// the same bounded-enumeration discipline applied to one playlist's
/// entries): a longer list is refused typed, never truncated silently.
const MAX_PLAYLIST_ENTRIES: usize = 10_000;

/// Load one playlist file as catalog enqueue items — the loader the
/// FX10-A03 host lane calls (`playlist.load`, and the open lane's
/// playlist-first branch on a `File` source).
///
/// The flow is the module docs' contract: open + bounded prefix read →
/// [`probe_path`] classification → per-format parse through the
/// playlists crate's own byte doors → entries as
/// [`commands::catalog::types::PlaylistEnqueueItem`] rows (URL-shaped
/// locations verbatim as [`SourceSpec::Url`], everything else
/// [`SourceSpec::File`] with relative paths resolved against the
/// playlist's own parent directory, titles verbatim).
///
/// # Errors
/// Typed [`CommandError`]s per the module's taxonomy table: the
/// **fallback signal** (`probe`/`unsupported`, `classification` in
/// details) for a file that is not a playlist — the pair FX10-A03's
/// open lane matches to fall back to the normal media path; the CUE
/// window mapping (the module docs' "CUE music-file lane" section —
/// one row per track window, the same refusal classes as the other
/// three formats); the crate parse failure (`probe`/`corrupt`, the
/// crate's own message plus `format`/`kind` details); the entry-cap
/// refusal (`playlist`/`resource-limit`, windows counted with
/// entries); and `input`/`inaccessible` with the
/// `classification=unreadable` detail row for a file that cannot be
/// read — the structured mark FX10-R8's open-lane guard shares,
/// treating that class as the SAME fallback as the signal
/// (classification-indeterminate), while an explicit `playlist.load`
/// still surfaces it to the user.
pub(crate) fn load_playlist_file(
    path: &std::path::Path,
) -> Result<Vec<commands::catalog::types::PlaylistEnqueueItem>, commands::CommandError> {
    let mut file = std::fs::File::open(path).map_err(|err| io_refusal(&err))?;
    // 1. Bounded read for classification: at most the probe's
    //    recommended window (4 KiB); the remainder is read only for a
    //    classified playlist.
    let prefix = read_probe_prefix(&mut file)?;
    // 2. Classification (extension + content agreement; media magic
    //    wins; playlists need BOTH — probe.rs's policy).
    match probe_path(path, &prefix) {
        ProbedKind::Playlist(format) => parse_classified(format, path, prefix, &mut file),
        ProbedKind::Media => Err(not_a_playlist(
            "the file probed as media (binary container magic wins over the extension)",
            "media",
        )),
        ProbedKind::Unknown => Err(not_a_playlist(
            "the file did not classify as one",
            "not-a-playlist",
        )),
    }
}

/// The classified half: parse the whole file per its format and reduce
/// the entries to enqueue items. The `prefix` in hand is reused as the
/// parse buffer's head (the file offset already sits at its end), so
/// the bounded probe read is never repeated.
fn parse_classified(
    format: PlaylistFormat,
    path: &Path,
    mut prefix: Vec<u8>,
    file: &mut std::fs::File,
) -> Result<Vec<commands::catalog::types::PlaylistEnqueueItem>, commands::CommandError> {
    // The whole file is the parse input (the probe window only decided
    // classification): the remainder rides behind the prefix in hand.
    file.read_to_end(&mut prefix)
        .map_err(|err| io_refusal(&err))?;
    // The sibling rule: the playlist's own parent is the join base.
    let parent = path.parent().unwrap_or(Path::new(""));
    parsed_rows(format, &prefix, LoadBase::Directory(parent))
}

/// Where a playlist's RELATIVE locations resolve against (the module
/// docs' two carriers): the FILE door joins the playlist's own parent
/// directory (the sibling rule), the REMOTE door joins the playlist's
/// URL through the crate's RFC 3986 resolver (the "remote body door"
/// section's rule — never a filesystem join against a URL).
#[derive(Debug, Clone, Copy)]
enum LoadBase<'a> {
    /// The playlist file's own parent directory (std `Path::join`).
    Directory(&'a Path),
    /// The remote playlist's URL (the network lane's spelling).
    RemoteUrl(&'a str),
}

/// The classified parse core BOTH loader doors share (the module
/// docs' steps 3–5 over the whole body in hand): the four format
/// arms parse `bytes`, the entry bound applies, and every entry maps
/// to an enqueue row through `base` — the file door's directory join
/// or the remote door's URL resolution.
fn parsed_rows(
    format: PlaylistFormat,
    bytes: &[u8],
    base: LoadBase<'_>,
) -> Result<Vec<commands::catalog::types::PlaylistEnqueueItem>, commands::CommandError> {
    let playlist = match format {
        PlaylistFormat::M3u => match playlists::parse_bytes(bytes) {
            Ok(parsed) => parsed.playlist,
            Err(err) => return Err(parse_refusal("m3u", m3u_failure_kind(&err), &err)),
        },
        PlaylistFormat::Pls => match playlists::parse_pls_bytes(bytes) {
            Ok(parsed) => parsed.playlist,
            Err(err) => return Err(parse_refusal("pls", pls_failure_kind(&err), &err)),
        },
        PlaylistFormat::Xspf => match playlists::parse_xspf_bytes(bytes) {
            Ok(parsed) => parsed.playlist,
            Err(err) => return Err(parse_refusal("xspf", xspf_failure_kind(&err), &err)),
        },
        // FX14-A02 (row 082 plfmt-cue): the CUE music-file lane — one
        // enqueue row per INDEX-01 track window (the module docs'
        // mapping and honest delimits; the retired refusal's slot).
        PlaylistFormat::Cue => return cue_rows(bytes, base),
    };
    if playlist.entries.len() > MAX_PLAYLIST_ENTRIES {
        return Err(CommandError::new(
            Stage::Playlist,
            ErrorCode::ResourceLimit,
            format!(
                "playlist has {} entries, over the {} entry bound",
                playlist.entries.len(),
                MAX_PLAYLIST_ENTRIES
            ),
        )
        .with_detail("limit", MAX_PLAYLIST_ENTRIES.to_string()));
    }
    Ok(playlist
        .entries
        .into_iter()
        .map(|entry| PlaylistEnqueueItem {
            source: resolved_source(&entry.location, base),
            title: entry.title,
        })
        .collect())
}

/// One entry's location → enqueue source: URL-shaped locations stay
/// URL specs verbatim; everything else is a file spec with the
/// sibling-file rule applied (`Path::join` replaces the base for an
/// absolute location, appends for a relative one — no normalization:
/// the location's bytes stay the user's truth, and the access layer
/// is the one that walks `..` components).
fn enqueue_source(location: &str, parent: &Path) -> SourceSpec {
    if url_shaped(location) {
        SourceSpec::Url {
            url: location.to_string(),
        }
    } else {
        SourceSpec::File {
            path: parent.join(location),
        }
    }
}

/// One entry's location → enqueue source under the load's base: the
/// FILE base keeps the sibling-file rule ([`enqueue_source`])
/// verbatim; the REMOTE base resolves through the crate's RFC 3986
/// join first — absolute references and Windows paths pass through
/// the resolver untouched — and the resolved location keeps the
/// loader's own honesty: URL-shaped results stay URL specs, anything
/// else (a Windows path the resolver passed through) is a plain
/// file spec of the bytes the playlist itself spelled.
fn resolved_source(location: &str, base: LoadBase<'_>) -> SourceSpec {
    match base {
        LoadBase::Directory(parent) => enqueue_source(location, parent),
        LoadBase::RemoteUrl(url) => {
            let resolved = playlists::resolve_uri(url, location);
            if url_shaped(&resolved) {
                SourceSpec::Url { url: resolved }
            } else {
                SourceSpec::File {
                    path: Path::new(&resolved).to_path_buf(),
                }
            }
        }
    }
}

/// Whether a location is URL-shaped (`scheme://…`) — the same
/// classifier the argv open path applies (`parse.rs`'s
/// `open_command`): `http(s)` and `file` stay URL specs (the open
/// path routes `file` through `input::resolve_file` and refuses
/// unsupported schemes typed), and any other scheme stays one too —
/// a path join against `rtsp://…` would be a lie, the honest refusal
/// is the open lane's.
fn url_shaped(location: &str) -> bool {
    location.split_once("://").is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.')
    })
}

/// The fallback signal: the loader's answer for a file that is NOT a
/// playlist — `stage = probe`, `code = unsupported` (the media probe
/// miss's own shape), with the classification named in `details` so
/// FX10-A03's open lane can match the pair and continue down the
/// normal media path.
fn not_a_playlist(reason: &'static str, classification: &'static str) -> CommandError {
    CommandError::new(
        Stage::Probe,
        ErrorCode::Unsupported,
        format!("not a playlist: {reason}"),
    )
    .with_detail("classification", classification)
}

/// The bounded classification read (both loader doors share it): at
/// most [`PROBE_PREFIX_BYTES`] — the probe's recommended 4 KiB
/// window — with interrupted reads retried and every other I/O
/// failure answered as the `input`/`inaccessible` refusal. The
/// caller reads the file's remainder only after classification says
/// playlist.
fn read_probe_prefix(file: &mut std::fs::File) -> Result<Vec<u8>, commands::CommandError> {
    let mut prefix = vec![0u8; PROBE_PREFIX_BYTES];
    let mut filled = 0usize;
    while filled < prefix.len() {
        match file.read(&mut prefix[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(io_refusal(&err)),
        }
    }
    prefix.truncate(filled);
    Ok(prefix)
}

/// The CUE arm's row set — the window mapping's plain half (the
/// `PlaylistEnqueueItem` rows the live lane enqueues; [`cue_windows`]
/// owns the mapping and its refusals).
fn cue_rows(
    bytes: &[u8],
    base: LoadBase<'_>,
) -> Result<Vec<commands::catalog::types::PlaylistEnqueueItem>, commands::CommandError> {
    Ok(cue_windows(bytes, base)?
        .into_iter()
        .map(|window| window.item)
        .collect())
}

/// One CUE track window as the loader maps it (FX14-A02): the plain
/// enqueue row PLUS the window's INDEX-01 start offset, nanoseconds
/// — the half the queue model records (`queue.rs`:
/// `QueueItem::start_ns` + `QueueModel::enqueue_window`) and the
/// §2.9 wire row cannot carry (the module docs' honest delimit).
#[derive(Debug, Clone, PartialEq)]
pub struct CueWindowItem {
    /// The enqueue row: the window's own FILE (the loader's location
    /// policy applied) with the track's title.
    pub item: commands::catalog::types::PlaylistEnqueueItem,
    /// The window's INDEX-01 offset into that file, nanoseconds —
    /// RECORDED, never sought (see the module docs).
    pub start_ns: u64,
}

/// The CUE window mapping — the core both doors share: the shipped
/// cue arm of the loader ([`parsed_rows`] through [`cue_rows`]) and
/// the outside-in [`load_cue_windows`] door. One row per INDEX-01
/// track window, in sheet order; every refusal typed per the
/// module's taxonomy.
fn cue_windows(
    bytes: &[u8],
    base: LoadBase<'_>,
) -> Result<Vec<CueWindowItem>, commands::CommandError> {
    let sheet = match playlists::parse_cue_bytes(bytes) {
        Ok(sheet) => sheet,
        Err(err) => return Err(parse_refusal("cue", cue_failure_kind(&err), &err)),
    };
    let mut windows = Vec::new();
    // `windows[i].track == i` by construction (cue.rs); zip pairs
    // without indexing, so the pairing cannot panic.
    for (window, track) in sheet.windows.iter().zip(sheet.tracks.iter()) {
        let Some(file) = sheet.file_of(window.file) else {
            // Unreachable by construction (a window addresses a parsed
            // FILE context); the guard keeps the mapping total.
            continue;
        };
        windows.push(CueWindowItem {
            item: PlaylistEnqueueItem {
                // The per-window FILE through the load's resolution base
                // (the sibling join for a sheet, the URL resolver for a
                // fetched body — the same rule every format's rows take).
                source: resolved_source(&file.name, base),
                title: track.title.clone().or_else(|| {
                    // The sheet's own track number — verbatim data, not
                    // invented metadata: a title-less window still
                    // reads as a numbered track in the queue.
                    Some(format!("Track {:02}", track.number))
                }),
            },
            start_ns: window.start_ns,
        });
    }
    if windows.len() > MAX_PLAYLIST_ENTRIES {
        return Err(CommandError::new(
            Stage::Playlist,
            ErrorCode::ResourceLimit,
            format!(
                "cue sheet has {} track windows, over the {} entry bound",
                windows.len(),
                MAX_PLAYLIST_ENTRIES
            ),
        )
        .with_detail("limit", MAX_PLAYLIST_ENTRIES.to_string()));
    }
    Ok(windows)
}

/// The CUE music-file door, outside-in (FX14-A02): the same load
/// contract as [`load_playlist_file`] — bounded classification read,
/// only a classified `.cue` reads its remainder — answering the
/// sheet's track windows WITH their start offsets
/// ([`CueWindowItem`]) instead of the plain rows, so the window
/// mapping is consumable without the binary. A non-cue file refuses
/// typed (the module's taxonomy; this door asks for windows, so
/// every refusal surfaces here — never the open lane's fallback).
///
/// # Errors
/// The crate parse failure (`probe`/`corrupt`), the window-count
/// cap (`playlist`/`resource-limit`), a playlist of another format
/// (`playlist`/`unsupported`, `format=cue`), the not-a-playlist
/// signal (`probe`/`unsupported`) and the read failures
/// (`input`/`inaccessible`) — all typed, all surfaced.
pub fn load_cue_windows(path: &Path) -> Result<Vec<CueWindowItem>, commands::CommandError> {
    let mut file = std::fs::File::open(path).map_err(|err| io_refusal(&err))?;
    let prefix = read_probe_prefix(&mut file)?;
    match probe_path(path, &prefix) {
        ProbedKind::Playlist(PlaylistFormat::Cue) => {
            let mut bytes = prefix;
            file.read_to_end(&mut bytes)
                .map_err(|err| io_refusal(&err))?;
            // The sibling rule: the sheet's own parent is the join base.
            let parent = path.parent().unwrap_or(Path::new(""));
            cue_windows(&bytes, LoadBase::Directory(parent))
        }
        // A playlist of another format: the honest typed refusal —
        // this door asks for track windows, not an m3u's rows.
        ProbedKind::Playlist(other) => Err(CommandError::new(
            Stage::Playlist,
            ErrorCode::Unsupported,
            format!("not a cue sheet: the file probed as the {other:?} playlist format"),
        )
        .with_detail("format", "cue")),
        ProbedKind::Media => Err(not_a_playlist(
            "the file probed as media (binary container magic wins over the extension)",
            "media",
        )),
        ProbedKind::Unknown => Err(not_a_playlist(
            "the file did not classify as one",
            "not-a-playlist",
        )),
    }
}

/// Load one remote playlist BODY (FX14-A05, rows 100/101 — the module
/// docs' "remote body door" section): the network lane
/// (`crate::net_playlist`) fetches the bytes over the streaming
/// crate's transport and hands them here with the playlist's URL —
/// the same load contract as [`load_playlist_file`] over fetched
/// bytes: the URL's own filename carries the extension, the probe's
/// extension + content agreement classifies, the four format arms
/// parse the whole body, and every location resolves against the URL
/// through [`playlists::resolve_uri`] (the [`LoadBase::RemoteUrl`]
/// rule — relative entries become absolute URLs, never filesystem
/// joins).
///
/// # Errors
/// The loader's own typed refusals, unchanged (the module's taxonomy):
/// the **fallback signal** for a body that is not a playlist (the
/// open lane's URL branch falls back to the ranged media open on the
/// same pair the file lane does), the crate parse failure
/// (`probe`/`corrupt`, `format`/`kind` details), the entry-cap
/// refusal, and the CUE window mapping's refusals.
pub fn load_remote_playlist_body(
    body: &[u8],
    url: &str,
) -> Result<Vec<commands::catalog::types::PlaylistEnqueueItem>, commands::CommandError> {
    // The bounded classification window — the same 4 KiB prefix the
    // file door reads (the whole body is already in hand and bounded
    // by the transport's response budget; the probe only needs the
    // leading lines).
    let window = &body[..body.len().min(PROBE_PREFIX_BYTES)];
    match probe(remote_extension(url), window) {
        ProbedKind::Playlist(format) => parsed_rows(format, body, LoadBase::RemoteUrl(url)),
        ProbedKind::Media => Err(not_a_playlist(
            "the fetched body probed as media (binary container magic wins over the URL's extension)",
            "media",
        )),
        ProbedKind::Unknown => Err(not_a_playlist(
            "the fetched body did not classify as one",
            "not-a-playlist",
        )),
    }
}

/// The URL's playlist-format extension, from its LAST path segment
/// (query and fragment stripped first — they would ride the extension
/// string): `http://h/list.m3u?x=1` → `m3u`. `None` when the URL
/// names no extension — the probe answers the honest not-a-playlist
/// signal for a body it cannot classify.
fn remote_extension(url: &str) -> Option<&str> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    Path::new(path).extension().and_then(|ext| ext.to_str())
}

/// The crate parse failure mapped onto the command layer (the
/// `wire_error` family's shape — stage + code + the source's own
/// display + a machine-readable detail): the playlists crate's
/// Displays are kind-and-line only (MP §12), so the message stays
/// redaction-safe by construction.
fn parse_refusal(format: &str, kind: &'static str, err: &dyn std::fmt::Display) -> CommandError {
    CommandError::new(
        Stage::Probe,
        ErrorCode::Corrupt,
        format!("playlist parse failed: {err}"),
    )
    .with_detail("format", format)
    .with_detail("kind", kind)
}

/// The read-half I/O refusal: an unreadable file (missing, permission,
/// mid-read failure) is `input`/`inaccessible` — the same posture the
/// open path's access step takes. The `classification=unreadable`
/// detail row (FX10-R8) is the structured mark the open lane's guard
/// shares with this row: an unreadable file is classification-
/// indeterminate, so the OPEN lane falls back to the media path (whose
/// own access step answers with V8's redacted path), while an explicit
/// `playlist.load` still surfaces this refusal.
fn io_refusal(err: &std::io::Error) -> CommandError {
    CommandError::new(
        Stage::Input,
        ErrorCode::Inaccessible,
        format!("cannot read the playlist file: {err}"),
    )
    .with_detail("classification", "unreadable")
}

/// The M3U parser's own failure kinds, machine-readable.
fn m3u_failure_kind(err: &playlists::ParseError) -> &'static str {
    match err {
        playlists::ParseError::LineTooLong { .. } => "line-too-long",
        playlists::ParseError::InvalidUtf8 => "invalid-utf8",
    }
}

/// The CUE parser's own failure kinds, machine-readable (the parser
/// shares the M3U `ParseError` family — cue.rs's two fatal exits are
/// the D-1 line cap and the UTF-8 guard).
fn cue_failure_kind(err: &playlists::ParseError) -> &'static str {
    match err {
        playlists::ParseError::LineTooLong { .. } => "line-too-long",
        playlists::ParseError::InvalidUtf8 => "invalid-utf8",
    }
}

/// The PLS parser's own failure kinds, machine-readable.
fn pls_failure_kind(err: &playlists::PlsError) -> &'static str {
    match err {
        playlists::PlsError::LineTooLong { .. } => "line-too-long",
        playlists::PlsError::InvalidUtf8 => "invalid-utf8",
    }
}

/// The XSPF parser's own failure kinds, machine-readable.
fn xspf_failure_kind(err: &playlists::XspfError) -> &'static str {
    match err {
        playlists::XspfError::LineTooLong { .. } => "line-too-long",
        playlists::XspfError::InvalidUtf8 => "invalid-utf8",
        playlists::XspfError::TooDeep { .. } => "too-deep",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::path::PathBuf;

    use testkit::Must;

    /// A temp dir that removes itself (the fx9 suites' convention).
    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> TempDir {
            let dir =
                std::env::temp_dir().join(format!("lumen-fx10-a09-{tag}-{}", std::process::id())); // lumen-allow-literal: cfg(test) scratch filename — test-only, never a shipped surface
            std::fs::create_dir_all(&dir).must();
            TempDir(dir)
        }
        fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, bytes).must();
            path
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A plain M3U (no `#EXTM3U` header): bare location lines load in
    /// order — the absolute path stays verbatim, the http(s)/`file`
    /// lines stay URL specs, and the relative line (whitespace-trimmed
    /// by the crate) resolves against the playlist's own directory.
    #[test]
    fn fx10_a09_plain_m3u_loads_bare_locations_in_order() {
        let dir = TempDir::new("plain-m3u");
        let body = concat!(
            "/abs/media/one.mp4\n",
            "http://127.0.0.1/live\n",
            "file:///abs/media/two.flac\n",
            "  sibling track.wav  \n",
        );
        let playlist = dir.write("plain.m3u", body.as_bytes());
        let items = match load_playlist_file(&playlist) {
            Ok(items) => items,
            Err(err) => unreachable!("{err}"),
        };
        assert_eq!(items.len(), 4);
        assert_eq!(
            items[0].source,
            SourceSpec::File {
                path: PathBuf::from("/abs/media/one.mp4")
            }
        );
        assert_eq!(
            items[1].source,
            SourceSpec::Url {
                url: "http://127.0.0.1/live".to_string()
            }
        );
        assert_eq!(
            items[2].source,
            SourceSpec::Url {
                url: "file:///abs/media/two.flac".to_string()
            }
        );
        assert_eq!(
            items[3].source,
            SourceSpec::File {
                path: dir.0.join("sibling track.wav")
            }
        );
        assert!(items.iter().all(|item| item.title.is_none()));
    }

    /// An extended M3U: `#EXTINF` titles ride the items (the text
    /// after the first comma), the URL lines stay URL specs, and the
    /// title-less trailing entry stays title-less.
    #[test]
    fn fx10_a09_extended_m3u_harvests_titles_and_uses_urls() {
        let dir = TempDir::new("extended-m3u");
        let body = concat!(
            "#EXTM3U\n",
            "#EXTINF:123,Artist - Title One\n",
            "http://127.0.0.1/a.mp3\n",
            "#EXTINF:-1,Live Two\n",
            "https://localhost/b\n",
            "plain sibling.wav\n",
        );
        let playlist = dir.write("extended.m3u", body.as_bytes());
        let items = match load_playlist_file(&playlist) {
            Ok(items) => items,
            Err(err) => unreachable!("{err}"),
        };
        assert_eq!(items.len(), 3);
        assert_eq!(
            items[0].source,
            SourceSpec::Url {
                url: "http://127.0.0.1/a.mp3".to_string()
            }
        );
        assert_eq!(items[0].title.as_deref(), Some("Artist - Title One"));
        assert_eq!(
            items[1].source,
            SourceSpec::Url {
                url: "https://localhost/b".to_string()
            }
        );
        assert_eq!(items[1].title.as_deref(), Some("Live Two"));
        assert_eq!(
            items[2].source,
            SourceSpec::File {
                path: dir.0.join("plain sibling.wav")
            }
        );
        assert_eq!(items[2].title, None);
    }

    /// A PLS file: the `FileN`/`TitleN` pairs load as ordered items —
    /// the URL entry stays a URL spec, the relative entry resolves
    /// against the playlist's own directory, and titles ride verbatim.
    #[test]
    fn fx10_a09_pls_loads_file_title_pairs_in_index_order() {
        let dir = TempDir::new("pls");
        let body = concat!(
            "[playlist]\n",
            "File1=http://127.0.0.1/stream1\n",
            "Title1=Stream One\n",
            "Length1=120\n",
            "File2=nested/track.mp3\n",
            "Title2=Track Two\n",
            "NumberOfEntries=2\n",
            "Version=2\n",
        );
        let playlist = dir.write("stations.pls", body.as_bytes());
        let items = match load_playlist_file(&playlist) {
            Ok(items) => items,
            Err(err) => unreachable!("{err}"),
        };
        assert_eq!(items.len(), 2);
        assert_eq!(
            items[0].source,
            SourceSpec::Url {
                url: "http://127.0.0.1/stream1".to_string()
            }
        );
        assert_eq!(items[0].title.as_deref(), Some("Stream One"));
        assert_eq!(
            items[1].source,
            SourceSpec::File {
                path: dir.0.join("nested").join("track.mp3")
            }
        );
        assert_eq!(items[1].title.as_deref(), Some("Track Two"));
    }

    /// An XSPF playlist: `<location>`/`<title>` load as items — the
    /// https track stays a URL spec, and the relative track's location
    /// resolves against the playlist's own directory (a track without
    /// a `<title>` stays title-less).
    #[test]
    fn fx10_a09_xspf_loads_locations_and_titles() {
        let dir = TempDir::new("xspf");
        let body = concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<playlist version=\"1\">\n",
            "  <trackList>\n",
            "    <track>\n",
            "      <location>https://127.0.0.1/x</location>\n",
            "      <title>Stream X</title>\n",
            "    </track>\n",
            "    <track>\n",
            "      <location>relative track.wav</location>\n",
            "    </track>\n",
            "  </trackList>\n",
            "</playlist>\n",
        );
        let playlist = dir.write("share.xspf", body.as_bytes());
        let items = match load_playlist_file(&playlist) {
            Ok(items) => items,
            Err(err) => unreachable!("{err}"),
        };
        assert_eq!(items.len(), 2);
        assert_eq!(
            items[0].source,
            SourceSpec::Url {
                url: "https://127.0.0.1/x".to_string()
            }
        );
        assert_eq!(items[0].title.as_deref(), Some("Stream X"));
        assert_eq!(
            items[1].source,
            SourceSpec::File {
                path: dir.0.join("relative track.wav")
            }
        );
        assert_eq!(items[1].title, None);
    }

    /// The sibling-file rule pinned on its own: a NESTED relative entry
    /// resolves against the playlist's own parent directory — and the
    /// `../` entry resolves by std `Path::join` semantics (components
    /// kept verbatim, no normalization: the access layer walks them;
    /// `resolve_uri` is the RFC 3986 URL half, not for paths).
    #[test]
    fn fx10_a09_relative_entries_resolve_against_the_playlists_own_dir() {
        let root = TempDir::new("relative");
        std::fs::create_dir_all(root.0.join("lists")).must();
        let body = concat!("#EXTM3U\n", "nested/track.mp3\n", "../media/track.wav\n");
        std::fs::write(root.0.join("lists").join("playlist.m3u"), body).must();
        let items = match load_playlist_file(&root.0.join("lists").join("playlist.m3u")) {
            Ok(items) => items,
            Err(err) => unreachable!("{err}"),
        };
        assert_eq!(items.len(), 2);
        assert_eq!(
            items[0].source,
            SourceSpec::File {
                path: root.0.join("lists").join("nested").join("track.mp3")
            }
        );
        assert_eq!(
            items[1].source,
            SourceSpec::File {
                path: root
                    .0
                    .join("lists")
                    .join("..")
                    .join("media")
                    .join("track.wav")
            }
        );
    }

    /// The CUE music-file lane (FX14-A02, row 082): a classified sheet
    /// loads ONE ROW PER TRACK WINDOW — two windows in the first FILE
    /// (the sibling rule joins both against the sheet's own dir), the
    /// third in its OWN file (the per-window file mapping), titles
    /// verbatim with the title-less third derived from the sheet's own
    /// track number, and `load_cue_windows` carrying each window's
    /// INDEX-01 start offset (the recorded-not-sought half). The
    /// FX10-A09 typed refusal is RETIRED — this is its slot.
    #[test]
    fn fx14_a02_cue_sheet_loads_one_row_per_track_window() {
        let dir = TempDir::new("cue-windows");
        let body = concat!(
            "REM GENRE Ambient\n",
            "PERFORMER \"The Artist\"\n",
            "FILE \"album one.wav\" WAVE\n",
            "  TRACK 01 AUDIO\n",
            "    TITLE \"Alpha\"\n",
            "    INDEX 01 00:00:00\n",
            "  TRACK 02 AUDIO\n",
            "    TITLE \"Beta\"\n",
            "    INDEX 01 00:01:00\n",
            "FILE \"album two.flac\" FLAC\n",
            "  TRACK 03 AUDIO\n",
            "    INDEX 01 00:00:00\n",
        );
        let cue = dir.write("album.cue", body.as_bytes());
        let items = match load_playlist_file(&cue) {
            Ok(items) => items,
            Err(err) => unreachable!("{err}"),
        };
        assert_eq!(items.len(), 3, "one row per track window:\n{items:?}");
        assert_eq!(
            items[0].source,
            SourceSpec::File {
                path: dir.0.join("album one.wav")
            }
        );
        assert_eq!(items[0].title.as_deref(), Some("Alpha"));
        assert_eq!(
            items[1].source,
            SourceSpec::File {
                path: dir.0.join("album one.wav")
            }
        );
        assert_eq!(items[1].title.as_deref(), Some("Beta"));
        // The title-less window: the sheet's own track number, not
        // invented metadata.
        assert_eq!(
            items[2].source,
            SourceSpec::File {
                path: dir.0.join("album two.flac")
            }
        );
        assert_eq!(items[2].title.as_deref(), Some("Track 03"));
        // The window half: the same mapping with the INDEX-01 offsets
        // (00:00:00 → 0, 00:01:00 → 1 s; the third file restarts at 0).
        let windows = match load_cue_windows(&cue) {
            Ok(windows) => windows,
            Err(err) => unreachable!("{err}"),
        };
        assert_eq!(windows.len(), 3);
        assert_eq!(
            windows.iter().map(|w| w.start_ns).collect::<Vec<_>>(),
            vec![0, 1_000_000_000, 0]
        );
        assert_eq!(windows[0].item.title.as_deref(), Some("Alpha"));
        assert_eq!(
            windows[2].item.source,
            SourceSpec::File {
                path: dir.0.join("album two.flac")
            }
        );
    }

    /// The pregap delimit: track 2's in-file pregap (INDEX 00..01) is
    /// the parser's own arithmetic and stays OUT of the window's start
    /// — the row records the INDEX-01 offset (cue.rs's rule), never the
    /// pregap's earlier edge.
    #[test]
    fn fx14_a02_cue_pregap_stays_out_of_the_window_start() {
        let dir = TempDir::new("cue-pregap");
        let body = concat!(
            "FILE \"album.wav\" WAVE\n",
            "  TRACK 01 AUDIO\n",
            "    TITLE \"Alpha\"\n",
            "    INDEX 01 00:00:00\n",
            "  TRACK 02 AUDIO\n",
            "    INDEX 00 00:00:50\n",
            "    INDEX 01 00:01:00\n",
            "  TRACK 03 AUDIO\n",
            "    TITLE \"Gamma\"\n",
            "    INDEX 01 00:02:25\n",
        );
        let cue = dir.write("album.cue", body.as_bytes());
        let windows = match load_cue_windows(&cue) {
            Ok(windows) => windows,
            Err(err) => unreachable!("{err}"),
        };
        assert_eq!(windows.len(), 3);
        // The 50-frame pregap (≈666.7 ms) sits BEFORE track 2's INDEX 01;
        // the window's start is the INDEX-01 offset (1 s), not 1 s minus
        // the pregap.
        assert_eq!(
            windows.iter().map(|w| w.start_ns).collect::<Vec<_>>(),
            vec![0, 1_000_000_000, 2_333_333_333]
        );
    }

    /// The bound applies to the WINDOW count: a sheet with more track
    /// windows than the 10 000-entry cap refuses typed — never a
    /// silent truncation (the same walk-cap class as the entries).
    #[test]
    fn fx14_a02_over_bound_cue_sheet_refuses_typed() {
        let dir = TempDir::new("cue-over-bound");
        let mut body = String::from("FILE \"album.wav\" WAVE\n");
        for index in 0..=MAX_PLAYLIST_ENTRIES {
            // Track numbers cycle inside the parser's 1..=99 range;
            // the window count is what the bound reads.
            body.push_str(&format!(
                "  TRACK {:02} AUDIO\n    INDEX 01 00:00:00\n",
                (index % 99) + 1
            ));
        }
        let huge = dir.write("huge.cue", body.as_bytes());
        match load_playlist_file(&huge) {
            Err(err) => {
                assert_eq!(err.stage, Stage::Playlist, "{err}");
                assert_eq!(err.code, ErrorCode::ResourceLimit, "{err}");
                assert!(
                    err.message
                        .contains("track windows, over the 10000 entry bound"),
                    "{err}"
                );
                assert_eq!(err.details.get("limit").map(String::as_str), Some("10000"));
            }
            Ok(_) => unreachable!("an over-bound cue sheet must refuse"),
        }
    }

    /// The CUE parse-failure mapping: a sheet truncated mid-character
    /// confirms by probe, then fails the playlists crate's OWN typed
    /// error (`InvalidUtf8`) — `probe`/`corrupt` with `format=cue` and
    /// the machine `kind` row, the same mapping the other three
    /// formats' failures take.
    #[test]
    fn fx14_a02_truncated_cue_maps_the_crate_parse_failure_typed() {
        let dir = TempDir::new("cue-truncated");
        let mut bytes: Vec<u8> = concat!(
            "FILE \"album.wav\" WAVE\n",
            "  TRACK 01 AUDIO\n",
            "    TITLE \"Alpha",
        )
        .as_bytes()
        .to_vec();
        // the multi-byte character's lead byte, cut from its tail
        bytes.push(0xE4);
        let truncated = dir.write("truncated.cue", &bytes);
        match load_playlist_file(&truncated) {
            Err(err) => {
                assert_eq!(err.stage, Stage::Probe, "{err}");
                assert_eq!(err.code, ErrorCode::Corrupt, "{err}");
                assert!(err.message.starts_with("playlist parse failed"), "{err}");
                assert!(err.message.contains("not valid UTF-8"), "{err}");
                assert_eq!(err.details.get("format").map(String::as_str), Some("cue"));
                assert_eq!(
                    err.details.get("kind").map(String::as_str),
                    Some("invalid-utf8")
                );
            }
            Ok(_) => unreachable!("a truncated cue sheet must refuse"),
        }
    }

    /// The not-a-playlist answer IS the fallback signal: `probe` +
    /// `unsupported` with the classification in details — exactly the
    /// pair FX10-A03's open lane treats as "continue down the normal
    /// media path", never a user-facing failure there.
    #[test]
    fn fx10_a09_not_a_playlist_answers_the_fallback_signal() {
        let dir = TempDir::new("not-a-playlist");
        let prose = dir.write("notes.txt", b"just some prose\nnot a playlist\n");
        match load_playlist_file(&prose) {
            Err(err) => {
                assert_eq!(err.stage, Stage::Probe, "{err}");
                assert_eq!(err.code, ErrorCode::Unsupported, "{err}");
                assert!(err.message.starts_with("not a playlist"), "{err}");
                assert_eq!(
                    err.details.get("classification").map(String::as_str),
                    Some("not-a-playlist")
                );
            }
            Ok(_) => unreachable!("prose must not load as a playlist"),
        }
    }

    /// Media magic wins over the extension (probe.rs's policy): a RIFF
    /// file NAMED `.m3u` classifies as media and answers the same
    /// fallback-signal pair — the media path is its right destination.
    #[test]
    fn fx10_a09_media_magic_named_m3u_answers_the_fallback_signal() {
        let dir = TempDir::new("media-magic");
        let bytes = b"RIFF\x00\x00\x00\x00WAVEfmt junk";
        let trick = dir.write("trick.m3u", bytes);
        match load_playlist_file(&trick) {
            Err(err) => {
                assert_eq!(err.stage, Stage::Probe, "{err}");
                assert_eq!(err.code, ErrorCode::Unsupported, "{err}");
                assert!(err.message.contains("probed as media"), "{err}");
                assert_eq!(
                    err.details.get("classification").map(String::as_str),
                    Some("media")
                );
            }
            Ok(_) => unreachable!("media bytes must not load as a playlist"),
        }
    }

    /// The parse-failure mapping: an XSPF truncated mid-character (the
    /// dangling UTF-8 lead byte) confirms by probe, then fails the
    /// playlists crate's OWN typed error (`InvalidUtf8`) — mapped to
    /// `probe`/`corrupt` with the crate's message and the machine
    /// `format`/`kind` details.
    #[test]
    fn fx10_a09_truncated_xspf_maps_the_crate_parse_failure_typed() {
        let dir = TempDir::new("truncated-xspf");
        let mut bytes: Vec<u8> = concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<playlist version=\"1\">\n",
            "  <trackList>\n",
            "    <track><location>file:///x.wav</location><title>Ti",
        )
        .as_bytes()
        .to_vec();
        bytes.push(0xE4); // the multi-byte character's lead byte, cut from its tail
        let truncated = dir.write("truncated.xspf", &bytes);
        match load_playlist_file(&truncated) {
            Err(err) => {
                assert_eq!(err.stage, Stage::Probe, "{err}");
                assert_eq!(err.code, ErrorCode::Corrupt, "{err}");
                assert!(err.message.starts_with("playlist parse failed"), "{err}");
                assert!(err.message.contains("not valid UTF-8"), "{err}");
                assert_eq!(err.details.get("format").map(String::as_str), Some("xspf"));
                assert_eq!(
                    err.details.get("kind").map(String::as_str),
                    Some("invalid-utf8")
                );
            }
            Ok(_) => unreachable!("a truncated XSPF must refuse"),
        }
    }

    /// The bound: a playlist over the 10 000-entry cap (the walk-cap
    /// class) is refused typed — `playlist`/`resource-limit`, never a
    /// silent truncation.
    #[test]
    fn fx10_a09_over_bound_playlist_refuses_typed() {
        let dir = TempDir::new("over-bound");
        let mut body = String::from("#EXTM3U\n");
        for index in 0..=MAX_PLAYLIST_ENTRIES {
            body.push_str(&format!("entry-{index}.wav\n"));
        }
        let huge = dir.write("huge.m3u", body.as_bytes());
        match load_playlist_file(&huge) {
            Err(err) => {
                assert_eq!(err.stage, Stage::Playlist, "{err}");
                assert_eq!(err.code, ErrorCode::ResourceLimit, "{err}");
                assert!(err.message.contains("over the 10000 entry bound"), "{err}");
                assert_eq!(err.details.get("limit").map(String::as_str), Some("10000"));
            }
            Ok(_) => unreachable!("an over-bound playlist must refuse"),
        }
    }

    /// The I/O half: an unreadable file (absent here) fails typed at
    /// `input`/`inaccessible` — the honest refusal, never a panic.
    #[test]
    fn fx10_a09_unreadable_file_fails_typed() {
        let absent = std::env::temp_dir()
            // lumen-allow-literal: cfg(test) scratch filename — test-only, never a shipped surface
            .join("lumen-fx10-a09-absent.m3u");
        match load_playlist_file(&absent) {
            Err(err) => {
                assert_eq!(err.stage, Stage::Input, "{err}");
                assert_eq!(err.code, ErrorCode::Inaccessible, "{err}");
                assert!(
                    err.message.starts_with("cannot read the playlist file"),
                    "{err}"
                );
            }
            Ok(_) => unreachable!("an absent file must refuse"),
        }
    }

    /// The remote body door (FX14-A05): a fetched m3u's locations
    /// resolve against the playlist's URL — the RELATIVE entry joins
    /// the URL's own directory (the RFC 3986 half), the nested
    /// relative joins it too, the absolute http entry stays verbatim,
    /// the `file://` entry stays a URL spec, and a Windows-path
    /// entry passes through the resolver untouched as the honest local
    /// file spec (never a mangled fake URL).
    #[test]
    fn fx14_a05_remote_body_resolves_locations_against_the_url() {
        let body = concat!(
            "#EXTM3U\n",
            "#EXTINF:120,Alpha One\n",
            "track.wav\n",
            "#EXTINF:-1,Live Two\n",
            "nested/inner.mp3\n",
            "http://127.0.0.1/live\n",
            "file:///abs/two.flac\n",
            "C:\\music\\side.wav\n",
        );
        let base = "http://127.0.0.1:8123/dir/list.m3u"; // lumen-allow-literal: URL-resolution test vector — data under test
        let items = match load_remote_playlist_body(body.as_bytes(), base) {
            Ok(items) => items,
            Err(err) => unreachable!("{err}"),
        };
        assert_eq!(items.len(), 5, "one row per location line:\n{items:?}");
        assert_eq!(
            items[0].source,
            SourceSpec::Url {
                url: "http://127.0.0.1:8123/dir/track.wav".to_string()
            }
        );
        assert_eq!(items[0].title.as_deref(), Some("Alpha One"));
        assert_eq!(
            items[1].source,
            SourceSpec::Url {
                url: "http://127.0.0.1:8123/dir/nested/inner.mp3".to_string()
            }
        );
        assert_eq!(
            items[2].source,
            SourceSpec::Url {
                url: "http://127.0.0.1/live".to_string()
            }
        );
        assert_eq!(
            items[3].source,
            SourceSpec::Url {
                url: "file:///abs/two.flac".to_string()
            }
        );
        assert_eq!(
            items[4].source,
            SourceSpec::File {
                path: PathBuf::from("C:\\music\\side.wav")
            },
            "the Windows-path passthrough is the honest local spec"
        );
        assert_eq!(items[4].title, None);
    }

    /// The remote body door's parse-failure mapping is the LOADER's
    /// own: a fetched body truncated mid-character (the dangling
    /// UTF-8 lead byte) classifies by the URL's `.m3u` extension +
    /// content, then fails the crate's own typed error — `probe`/
    /// `corrupt` with `format=m3u` and the machine `kind` row, the
    /// same mapping a file takes.
    #[test]
    fn fx14_a05_remote_body_maps_the_crate_parse_failure_typed() {
        let mut bytes: Vec<u8> = concat!("#EXTM3U\n#EXTINF:120,Ti").as_bytes().to_vec();
        // the multi-byte character's lead byte, cut from its tail
        bytes.push(0xE4);
        match load_remote_playlist_body(&bytes, "http://127.0.0.1:8123/broken.m3u") {
            Err(err) => {
                assert_eq!(err.stage, Stage::Probe, "{err}");
                assert_eq!(err.code, ErrorCode::Corrupt, "{err}");
                assert!(err.message.starts_with("playlist parse failed"), "{err}");
                assert!(err.message.contains("not valid UTF-8"), "{err}");
                assert_eq!(err.details.get("format").map(String::as_str), Some("m3u"));
                assert_eq!(
                    err.details.get("kind").map(String::as_str),
                    Some("invalid-utf8")
                );
            }
            Ok(_) => unreachable!("a truncated remote body must refuse"),
        }
    }

    /// The remote body door's media answer is the fallback signal:
    /// RIFF bytes served at a `.m3u` URL classify as MEDIA (content
    /// wins over the extension) and answer the `probe`/`unsupported`
    /// pair the open lane's URL branch falls back on — a remote MEDIA
    /// url never mis-loads as a playlist.
    #[test]
    fn fx14_a05_remote_media_body_answers_the_fallback_signal() {
        let riff: &[u8] = b"RIFF\x00\x00\x00\x00WAVEfmt junk";
        match load_remote_playlist_body(riff, "http://127.0.0.1:8123/track.m3u") {
            Err(err) => {
                assert_eq!(err.stage, Stage::Probe, "{err}");
                assert_eq!(err.code, ErrorCode::Unsupported, "{err}");
                assert!(err.message.contains("probed as media"), "{err}");
                assert_eq!(
                    err.details.get("classification").map(String::as_str),
                    Some("media")
                );
            }
            Ok(_) => unreachable!("media bytes must not load as a playlist"),
        }
    }
}
