//! Playlist FILE loading (FX10-A09; FIX-PLAN §5 F3.3 + §0 fact 4) — the
//! consumer the `playlists` crate has lacked since cards 4.D1 / 5.O1a /
//! 5.O1b / 5.O3: REALITY-SCORE rows 077/078/079/082 record the m3u /
//! pls / xspf parsers, the CUE reader and the probe as UNREACHABLE
//! (real, tested, zero shipped consumers), and `lumen open playlist.m3u`
//! dies in the media probe — `open_source`'s probe step
//! (`demux_host.rs:442-448`) answers no-demuxer for text, so the queue
//! can never populate from a file. This module is that loader: bounded
//! read → probe classification → per-format parse → the entries as
//! catalog enqueue items, with every refusal typed.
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
//!    `parse_bytes` (M3U), `parse_pls_bytes`, `parse_xspf_bytes` — the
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
//!    `DEFAULT_MAX_ENTRIES`).
//!
//! # The error taxonomy (§2.13 — typed, never silent)
//!
//! | case | stage | code | details |
//! |---|---|---|---|
//! | not a playlist (`Unknown` or `Media`) | probe | unsupported | `classification` |
//! | CUE sheet | playlist | unsupported | `format=cue` |
//! | crate parse failure | probe | corrupt | `format`, `kind` |
//! | entries over the bound | playlist | resource-limit | `limit` |
//! | unreadable file | input | inaccessible | `classification=unreadable` |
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
use playlists::probe::{probe_path, PlaylistFormat, ProbedKind, PROBE_PREFIX_BYTES};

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
/// open lane matches to fall back to the normal media path; the honest
/// CUE refusal (`playlist`/`unsupported`); the crate parse failure
/// (`probe`/`corrupt`, the crate's own message plus `format`/`kind`
/// details); the entry-cap refusal (`playlist`/`resource-limit`); and
/// `input`/`inaccessible` with the `classification=unreadable` detail
/// row for a file that cannot be read — the structured mark FX10-R8's
/// open-lane guard shares, treating that class as the SAME fallback as
/// the signal (classification-indeterminate), while an explicit
/// `playlist.load` still surfaces it to the user.
pub(crate) fn load_playlist_file(
    path: &std::path::Path,
) -> Result<Vec<commands::catalog::types::PlaylistEnqueueItem>, commands::CommandError> {
    let mut file = std::fs::File::open(path).map_err(|err| io_refusal(&err))?;
    // 1. Bounded read for classification: at most the probe's
    //    recommended window (4 KiB); the remainder is read only for a
    //    classified playlist.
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
    // CUE: the honest typed refusal — cue sheets are the music-file
    // lane (Phase-4), not this loader's scope. Nothing more is read.
    if format == PlaylistFormat::Cue {
        return Err(cue_refusal());
    }
    // The whole file is the parse input (the probe window only decided
    // classification): the remainder rides behind the prefix in hand.
    file.read_to_end(&mut prefix).map_err(|err| io_refusal(&err))?;
    let playlist = match format {
        PlaylistFormat::M3u => match playlists::parse_bytes(&prefix) {
            Ok(parsed) => parsed.playlist,
            Err(err) => return Err(parse_refusal("m3u", m3u_failure_kind(&err), &err)),
        },
        PlaylistFormat::Pls => match playlists::parse_pls_bytes(&prefix) {
            Ok(parsed) => parsed.playlist,
            Err(err) => return Err(parse_refusal("pls", pls_failure_kind(&err), &err)),
        },
        PlaylistFormat::Xspf => match playlists::parse_xspf_bytes(&prefix) {
            Ok(parsed) => parsed.playlist,
            Err(err) => return Err(parse_refusal("xspf", xspf_failure_kind(&err), &err)),
        },
        // The early refusal above returned for CUE; this arm exists
        // only to keep the match exhaustive without a wildcard.
        PlaylistFormat::Cue => return Err(cue_refusal()),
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
    // The sibling rule: the playlist's own parent is the join base.
    let parent = path.parent().unwrap_or(Path::new(""));
    Ok(playlist
        .entries
        .into_iter()
        .map(|entry| PlaylistEnqueueItem {
            source: enqueue_source(&entry.location, parent),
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

/// The CUE refusal: an honest typed refusal, never a wrong-lane parse
/// and never a silent drop.
fn cue_refusal() -> CommandError {
    CommandError::new(
        Stage::Playlist,
        ErrorCode::Unsupported,
        "cue sheets are the music-file lane (Phase-4)",
    )
    .with_detail("format", "cue")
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
            let dir = std::env::temp_dir().join(format!(
                "lumen-fx10-a09-{tag}-{}",
                std::process::id()
            )); // lumen-allow-literal: cfg(test) scratch filename — test-only, never a shipped surface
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
            SourceSpec::File { path: PathBuf::from("/abs/media/one.mp4") }
        );
        assert_eq!(items[1].source, SourceSpec::Url { url: "http://127.0.0.1/live".to_string() });
        assert_eq!(
            items[2].source,
            SourceSpec::Url { url: "file:///abs/media/two.flac".to_string() }
        );
        assert_eq!(items[3].source, SourceSpec::File { path: dir.0.join("sibling track.wav") });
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
        assert_eq!(items[0].source, SourceSpec::Url { url: "http://127.0.0.1/a.mp3".to_string() });
        assert_eq!(items[0].title.as_deref(), Some("Artist - Title One"));
        assert_eq!(items[1].source, SourceSpec::Url { url: "https://localhost/b".to_string() });
        assert_eq!(items[1].title.as_deref(), Some("Live Two"));
        assert_eq!(items[2].source, SourceSpec::File { path: dir.0.join("plain sibling.wav") });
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
            SourceSpec::Url { url: "http://127.0.0.1/stream1".to_string() }
        );
        assert_eq!(items[0].title.as_deref(), Some("Stream One"));
        assert_eq!(
            items[1].source,
            SourceSpec::File { path: dir.0.join("nested").join("track.mp3") }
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
        assert_eq!(items[0].source, SourceSpec::Url { url: "https://127.0.0.1/x".to_string() });
        assert_eq!(items[0].title.as_deref(), Some("Stream X"));
        assert_eq!(items[1].source, SourceSpec::File { path: dir.0.join("relative track.wav") });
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
            SourceSpec::File { path: root.0.join("lists").join("nested").join("track.mp3") }
        );
        assert_eq!(
            items[1].source,
            SourceSpec::File { path: root.0.join("lists").join("..").join("media").join("track.wav") }
        );
    }

    /// A CUE sheet classifies as a playlist but is honestly refused:
    /// cue sheets are the music-file lane (Phase-4) — typed, never a
    /// wrong-lane parse and never a silent drop.
    #[test]
    fn fx10_a09_cue_sheet_refuses_typed() {
        let dir = TempDir::new("cue");
        let body = concat!(
            "FILE \"concert.bin\" BINARY\n",
            "  TRACK 01 AUDIO\n",
            "    INDEX 01 00:00:00\n",
        );
        let cue = dir.write("concert.cue", body.as_bytes());
        match load_playlist_file(&cue) {
            Err(err) => {
                assert_eq!(err.stage, Stage::Playlist, "{err}");
                assert_eq!(err.code, ErrorCode::Unsupported, "{err}");
                assert_eq!(err.message, "cue sheets are the music-file lane (Phase-4)");
                assert_eq!(err.details.get("format").map(String::as_str), Some("cue"));
            }
            Ok(_) => unreachable!("a CUE sheet must refuse"),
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
                assert_eq!(err.details.get("classification").map(String::as_str), Some("media"));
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
                assert_eq!(err.details.get("kind").map(String::as_str), Some("invalid-utf8"));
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
                assert!(err.message.starts_with("cannot read the playlist file"), "{err}");
            }
            Ok(_) => unreachable!("an absent file must refuse"),
        }
    }
}
