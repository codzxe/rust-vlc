//! F3.3, FX10-A03 — the host playlist lane's regression suite
//! (REALITY-SCORE rows 136-138 `plfeat-*`: the queue can never
//! populate, `playlist.*` unserved in every shipped host — REALITY-
//! RESCORE §2.2 row 233 records the UI dispatching
//! `playlist.play-item`/`set-shuffle` into `wired=false`). Host
//! half: the thirteen `playlist.*` verbs driven through the REAL
//! dispatch entry ([`lumen_dispatch`]) over FX10-A01's
//! [`lumen_cli::queue::QueueModel`] and FX10-A09's
//! [`lumen_cli::playlist_files`] loader — the queue field, the open
//! lifecycle, the playlist FILE open lane, the Ended edge's
//! auto-advance, and remove-the-playing-item's advance — plus the
//! real binary's `--control-stdio` machine mode for the open-playlist
//! chain (the FX4-A02/FX5-A03/FX9-A01 precedent).
//!
//! The refusals that REMAIN are the honest ones (§2.13): nothing
//! current (`not-ready` for prev/skip), the navigation boundaries
//! (`not-found`/`out-of-range`), the catalog's own
//! `invalid-argument` for an empty `enqueue-many`, the xspf write
//! refusal (no XSPF writer exists — REALITY-SCORE row 079's write
//! half), and the loader's own typed taxonomy on an explicit load.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command as StdCommand, Stdio};

use commands::catalog::types::PlaylistEnqueueItem;
use commands::catalog::types::PlaylistItemId;
use commands::catalog::types::PlaylistSaveFormat;
use commands::catalog::types::RepeatMode;
use commands::catalog::types::SourceSpec;
use commands::envelope::RequestId;
use commands::Command;
use commands::CommandOutcome;
use commands::CommandResult;
use commands::PlaybackState;
use lumen_cli::dispatch::lumen_dispatch;
use lumen_cli::host::CliHost;
use testkit::Must;

/// The stereo PCM fixture (the row's own nominated media — a session
/// that opens with a live audio limb and runs ~0.2 s to its end).
fn wav_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/generated/valid/wav_pcm_s16le_44k1_st.wav")
}

/// A temp dir that removes itself (the fx1_a09 suite's convention).
struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!(
            "lumen-fx10-a03-{tag}-{}",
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

/// Dispatch one catalog command through the REAL entry (the same
/// `lumen_dispatch` the machine mode and the desktop/tauri shells
/// drive — ARCH-5: one command layer).
fn dispatch(
    host: &mut CliHost,
    command: Command,
) -> Result<CommandOutcome<CommandResult>, commands::CommandError> {
    lumen_dispatch(
        host,
        &commands::WireRequest {
            request_id: RequestId(1),
            command,
        },
    )
    .result
}

/// One enqueued wav item's command payload.
fn wav_item(title: &str) -> PlaylistEnqueueItem {
    PlaylistEnqueueItem {
        source: SourceSpec::File {
            path: wav_path(),
        },
        title: Some(title.to_string()),
    }
}

/// THE read-back family (the row's first bullet): enqueue and
/// enqueue-many assign the queue's ids (1-based, sequential), and
/// set-shuffle/set-repeat answer the applied truth — all WITHOUT a
/// session (the queue is host-global state; a playlist fills before
/// anything plays).
#[test]
fn fx10_a03_enqueue_and_mode_read_backs_without_a_session() {
    let mut host = CliHost::new();
    // enqueue: the new item's handle.
    match dispatch(
        &mut host,
        Command::PlaylistEnqueue {
            source: SourceSpec::File {
                path: wav_path(),
            },
            title: Some("Item one".to_string()),
        },
    ) {
        Ok(CommandOutcome::Completed(CommandResult::PlaylistItem { id })) => {
            assert_eq!(id, PlaylistItemId(1), "the first id is 1");
        }
        other => unreachable!("enqueue without a session must complete: {other:?}"),
    }
    // enqueue-many: the batch's handles, in order.
    match dispatch(
        &mut host,
        Command::PlaylistEnqueueMany {
            items: vec![wav_item("Item two"), wav_item("Item three")],
        },
    ) {
        Ok(CommandOutcome::Completed(CommandResult::PlaylistItems { ids })) => {
            assert_eq!(
                ids,
                vec![PlaylistItemId(2), PlaylistItemId(3)],
                "the batch's ids follow the queue's own counter"
            );
        }
        other => unreachable!("enqueue-many must complete: {other:?}"),
    }
    // The catalog's own refusal: an empty batch enqueues nothing
    // (command.rs:344).
    match dispatch(&mut host, Command::PlaylistEnqueueMany { items: Vec::new() }) {
        Err(error) => {
            assert_eq!(
                error.code,
                commands::ErrorCode::InvalidArgument,
                "the empty batch's catalog refusal: {error}"
            );
            assert_eq!(error.stage, commands::Stage::Playlist, "{error}");
        }
        Ok(_) => unreachable!("an empty enqueue-many must refuse"),
    }
    // set-shuffle / set-repeat: the applied read-backs.
    for enabled in [true, false] {
        match dispatch(&mut host, Command::PlaylistSetShuffle { enabled }) {
            Ok(CommandOutcome::Completed(CommandResult::AppliedBool { value })) => {
                assert_eq!(value, enabled, "the applied shuffle flag's read-back");
            }
            other => unreachable!("set-shuffle {enabled} must complete: {other:?}"),
        }
    }
    for mode in [RepeatMode::All, RepeatMode::One, RepeatMode::Off] {
        match dispatch(&mut host, Command::PlaylistSetRepeat { mode }) {
            Ok(CommandOutcome::Completed(CommandResult::AppliedRepeat {
                mode: applied,
            })) => {
                assert_eq!(applied, mode, "the applied repeat mode's read-back");
            }
            other => unreachable!("set-repeat {mode:?} must complete: {other:?}"),
        }
    }
}

/// THE play-item lifecycle across two items (the row's second bullet):
/// play-item 1 opens the wav (a live session, Playing); play-item 2
/// runs the FULL lifecycle again (close-first, open, settle) and the
/// session id changes — the queue's current moved with it.
#[test]
fn fx10_a03_play_item_lifecycle_across_two_items() {
    let mut host = CliHost::new();
    let (first, second) = {
        let ids = [
            dispatch(
                &mut host,
                Command::PlaylistEnqueue {
                    source: SourceSpec::File {
                        path: wav_path(),
                    },
                    title: Some("Item one".to_string()),
                },
            ),
            dispatch(
                &mut host,
                Command::PlaylistEnqueue {
                    source: SourceSpec::File {
                        path: wav_path(),
                    },
                    title: Some("Item two".to_string()),
                },
            ),
        ];
        let mut assigned = [PlaylistItemId(0), PlaylistItemId(0)];
        for (outcome, slot) in ids.iter().zip(assigned.iter_mut()) {
            match outcome {
                Ok(CommandOutcome::Completed(CommandResult::PlaylistItem { id })) => *slot = *id,
                other => unreachable!("the enqueue must complete: {other:?}"),
            }
        }
        (assigned[0], assigned[1])
    };
    // Play item one: the class-A open lifecycle — accepted, settled,
    // playing, and media.get-info answers the ITEM's source (the wav),
    // not a queue artifact.
    let session_one;
    match dispatch(&mut host, Command::PlaylistPlayItem { id: first }) {
        Ok(CommandOutcome::Accepted { session, .. }) => {
            session_one = session;
            assert!(session.is_some(), "the open answered inside a session");
        }
        other => unreachable!("play-item must run the open lifecycle: {other:?}"),
    }
    assert_eq!(host.state(), PlaybackState::Playing, "settled and playing");
    match dispatch(&mut host, Command::MediaGetInfo) {
        Ok(CommandOutcome::Completed(CommandResult::MediaInfo { info })) => {
            assert_eq!(
                info.source,
                SourceSpec::File {
                    path: wav_path(),
                },
                "the open lane opened the ITEM's source"
            );
        }
        other => unreachable!("media.get-info must complete: {other:?}"),
    }
    // Play item two: the full lifecycle again — the session id moves.
    match dispatch(&mut host, Command::PlaylistPlayItem { id: second }) {
        Ok(CommandOutcome::Accepted { session, .. }) => {
            assert!(session.is_some());
            assert_ne!(
                session, session_one,
                "item two's open minted its own session"
            );
        }
        other => unreachable!("play-item two must run the open lifecycle: {other:?}"),
    }
    assert_eq!(host.state(), PlaybackState::Playing);
    // An absent id: the typed refusal, never a guessed neighbor.
    match dispatch(&mut host, Command::PlaylistPlayItem { id: PlaylistItemId(99) }) {
        Err(error) => {
            assert_eq!(error.code, commands::ErrorCode::NotFound, "{error}");
            assert_eq!(error.stage, commands::Stage::Playlist, "{error}");
        }
        Ok(_) => unreachable!("an absent id must refuse"),
    }
}

/// THE open-playlist lane (the row's third bullet, in-process half):
/// a crafted 2-item .m3u opens through `session.open`, populates the
/// queue, and PLAYS item 1 — `media.get-info` answers the wav's own
/// source, never the playlist file. `playlist.next` then runs item
/// two's lifecycle.
#[test]
fn fx10_a03_open_playlist_file_lane_plays_item_one() {
    let dir = TempDir::new("open-lane");
    let wav = wav_path().display().to_string();
    let body = format!(
        "#EXTM3U\n#EXTINF:-1,Item one\n{wav}\n#EXTINF:-1,Item two\n{wav}\n"
    );
    let list = dir.write("two.m3u", body.as_bytes());
    let mut host = CliHost::new();
    match dispatch(
        &mut host,
        Command::SessionOpen {
            source: SourceSpec::File { path: list.clone() },
            options: Default::default(),
        },
    ) {
        Ok(CommandOutcome::Accepted { session, .. }) => {
            assert!(session.is_some(), "the first item's open answered");
        }
        other => unreachable!("the playlist open must route to item one: {other:?}"),
    }
    assert_eq!(host.state(), PlaybackState::Playing, "item one plays");
    match dispatch(&mut host, Command::MediaGetInfo) {
        Ok(CommandOutcome::Completed(CommandResult::MediaInfo { info })) => {
            assert_eq!(
                info.source,
                SourceSpec::File { path: wav_path() },
                "the FIRST ITEM opened, not the playlist file itself"
            );
        }
        other => unreachable!("media.get-info must complete: {other:?}"),
    }
    // The queue it populated: next advances to item two.
    match dispatch(&mut host, Command::PlaylistNext) {
        Ok(CommandOutcome::Accepted { session, .. }) => {
            assert!(session.is_some(), "item two's open answered");
        }
        other => unreachable!("playlist.next over the loaded queue: {other:?}"),
    }
    assert_eq!(host.state(), PlaybackState::Playing, "item two plays");
}

/// THE auto-advance (the row's fourth bullet): pump item one to its
/// Ended edge and the queue advances HEADLESSLY — item two's own
/// session opens (a second media info trail), and item two's own end
/// is the honest stop (repeat Off, nothing follows).
#[test]
fn fx10_a03_auto_advance_at_the_ended_edge() {
    let mut host = CliHost::new();
    for title in ["Item one", "Item two"] {
        let enqueue = dispatch(
            &mut host,
            Command::PlaylistEnqueue {
                source: SourceSpec::File {
                    path: wav_path(),
                },
                title: Some(title.to_string()),
            },
        );
        assert!(enqueue.is_ok(), "{enqueue:?}");
    }
    match dispatch(&mut host, Command::PlaylistPlayItem { id: PlaylistItemId(1) }) {
        Ok(CommandOutcome::Accepted { .. }) => {}
        other => unreachable!("play-item one: {other:?}"),
    }
    assert_eq!(host.state(), PlaybackState::Playing);
    let session_one = host.session_id();
    // Drive playback to the end: item one's Ended edge auto-advances
    // (opening item two), item two plays, and ITS end is the honest
    // stop — the pump lands on a final Ended state.
    assert!(
        host.pump_until_state(PlaybackState::Ended, 2_000),
        "the queue plays out to the honest stop"
    );
    let session_two = host.session_id();
    assert_ne!(
        session_two, session_one,
        "the Ended edge advanced playback to item two's own session"
    );
    // The second media info trail: item two's open rode the events.
    let info_ready = host
        .events()
        .iter()
        .filter(|event| {
            matches!(event.kind, commands::EventKind::MediaInfoReady { .. })
        })
        .count();
    assert!(
        info_ready >= 2,
        "a media info trail per opened item, got {info_ready}"
    );
    // And the honest stop holds: further pumps do not resurrect a
    // queue that has nothing left to advance to.
    host.advance(4);
    assert_eq!(host.state(), PlaybackState::Ended, "no next item — the honest stop");
}

/// THE remove-the-playing-item advance (the row's sixth bullet):
/// removing the item whose session is live starts the advance
/// lifecycle — the positional successor opens — and an absent id
/// answers the typed NotFound.
#[test]
fn fx10_a03_remove_the_playing_item_advances_to_the_successor() {
    let mut host = CliHost::new();
    for title in ["Item one", "Item two"] {
        let enqueue = dispatch(
            &mut host,
            Command::PlaylistEnqueue {
                source: SourceSpec::File {
                    path: wav_path(),
                },
                title: Some(title.to_string()),
            },
        );
        assert!(enqueue.is_ok(), "{enqueue:?}");
    }
    match dispatch(&mut host, Command::PlaylistPlayItem { id: PlaylistItemId(1) }) {
        Ok(CommandOutcome::Accepted { .. }) => {}
        other => unreachable!("play-item one: {other:?}"),
    }
    assert_eq!(host.state(), PlaybackState::Playing);
    let session_one = host.session_id();
    // Remove the PLAYING item: the class-S answer is Unit, and the
    // advance lifecycle opened the successor.
    match dispatch(&mut host, Command::PlaylistRemove { id: PlaylistItemId(1) }) {
        Ok(CommandOutcome::Completed(CommandResult::Unit)) => {}
        other => unreachable!("remove must complete with Unit: {other:?}"),
    }
    assert_eq!(host.state(), PlaybackState::Playing, "the successor opened");
    assert_ne!(
        host.session_id(),
        session_one,
        "the advance lifecycle minted item two's session"
    );
    // The removed id is gone (never renumbered): playing it refuses.
    match dispatch(&mut host, Command::PlaylistPlayItem { id: PlaylistItemId(1) }) {
        Err(error) => {
            assert_eq!(error.code, commands::ErrorCode::NotFound, "{error}");
        }
        Ok(_) => unreachable!("the removed id must refuse"),
    }
    // An absent id: typed NotFound.
    match dispatch(&mut host, Command::PlaylistRemove { id: PlaylistItemId(99) }) {
        Err(error) => {
            assert_eq!(error.code, commands::ErrorCode::NotFound, "{error}");
        }
        Ok(_) => unreachable!("an absent id must refuse"),
    }
}

/// The prev/skip navigation family: skip lands on the target item's
/// own session, prev near-start REWINDS to the previous item, prev on
/// the FIRST item near-start clamps to a restart (the VLC convention
/// — the session re-opens), and the boundaries answer the typed
/// refusals (not-ready with nothing current; out-of-range beyond the
/// list).
#[test]
fn fx10_a03_prev_skip_and_their_boundaries() {
    let mut host = CliHost::new();
    for title in ["Item one", "Item two", "Item three"] {
        let enqueue = dispatch(
            &mut host,
            Command::PlaylistEnqueue {
                source: SourceSpec::File {
                    path: wav_path(),
                },
                title: Some(title.to_string()),
            },
        );
        assert!(enqueue.is_ok(), "{enqueue:?}");
    }
    match dispatch(&mut host, Command::PlaylistPlayItem { id: PlaylistItemId(1) }) {
        Ok(CommandOutcome::Accepted { .. }) => {}
        other => unreachable!("play-item one: {other:?}"),
    }
    let session_one = host.session_id();
    // skip(1): the open lifecycle of item at current+1.
    match dispatch(&mut host, Command::PlaylistSkip { n: 1 }) {
        Ok(CommandOutcome::Accepted { session, .. }) => {
            assert!(session.is_some());
            assert_ne!(session, session_one, "skip(1) opened item two");
        }
        other => unreachable!("skip(1) must run the open lifecycle: {other:?}"),
    }
    // skip beyond the list: the typed out-of-range with the allowed
    // range in the details.
    match dispatch(&mut host, Command::PlaylistSkip { n: 5 }) {
        Err(error) => {
            assert_eq!(error.code, commands::ErrorCode::OutOfRange, "{error}");
            assert_eq!(error.stage, commands::Stage::Playlist, "{error}");
            assert!(
                error.details.contains_key("allowed_range"),
                "the allowed range rides the details: {error}"
            );
        }
        Ok(_) => unreachable!("a skip outside the list must refuse"),
    }
    // prev near-start (the fixture runs ~0.2 s — always near-start):
    // rewind to the previous item.
    let session_two = host.session_id();
    match dispatch(&mut host, Command::PlaylistPrev) {
        Ok(CommandOutcome::Accepted { session, .. }) => {
            assert_ne!(session, session_two, "prev rewound to item one");
        }
        other => unreachable!("prev must run the open lifecycle: {other:?}"),
    }
    // prev on the FIRST item near-start: the clamp — a restart of the
    // current item (the chapters.rs:96-98 shape the model leaves to
    // the host).
    match dispatch(&mut host, Command::PlaylistPrev) {
        Ok(CommandOutcome::Accepted { session, .. }) => {
            assert!(session.is_some(), "the restart opened a fresh session");
        }
        other => unreachable!("the first-item clamp must restart: {other:?}"),
    }
    // A fresh host (nothing current): prev and skip answer the typed
    // not-ready — the without-session refusals of THIS lane.
    let mut fresh = CliHost::new();
    for verb in [
        dispatch(&mut fresh, Command::PlaylistPrev),
        dispatch(&mut fresh, Command::PlaylistSkip { n: 1 }),
    ] {
        match verb {
            Err(error) => {
                assert_eq!(error.code, commands::ErrorCode::NotReady, "{error}");
                assert_eq!(error.stage, commands::Stage::Playlist, "{error}");
            }
            Ok(_) => unreachable!("nothing current must refuse"),
        }
    }
}

/// The save lane: m3u8 through the playlists crate's own canonical
/// writer (read back by a real `playlist.load` — the roundtrip),
/// json through serde_json, and the xspf REFUSAL (no writer exists —
/// REALITY-SCORE row 079's write half; never a fabricated one).
#[test]
fn fx10_a03_save_m3u8_and_json_with_the_xspf_refusal() {
    let dir = TempDir::new("save");
    let mut host = CliHost::new();
    let enqueue = dispatch(
        &mut host,
        Command::PlaylistEnqueueMany {
            items: vec![wav_item("Save one"), wav_item("Save two")],
        },
    );
    assert!(enqueue.is_ok(), "{enqueue:?}");
    // m3u8: canonical extended M3U.
    let m3u = dir.0.join("saved.m3u8");
    match dispatch(
        &mut host,
        Command::PlaylistSave {
            path: m3u.clone(),
            format: None,
        },
    ) {
        Ok(CommandOutcome::Completed(CommandResult::Unit)) => {}
        other => unreachable!("the m3u8 save must complete: {other:?}"),
    }
    let written = std::fs::read_to_string(&m3u).must();
    assert!(written.starts_with("#EXTM3U"), "the canonical header: {written}");
    assert!(
        written.contains("#EXTINF:-1,Save one"),
        "the title and the -1 unknown marker: {written}"
    );
    assert!(
        written.contains("wav_pcm_s16le_44k1_st.wav"),
        "the location verbatim: {written}"
    );
    assert_eq!(
        written.matches("wav_pcm_s16le_44k1_st.wav").count(),
        2,
        "both items' locations: {written}"
    );
    // The roundtrip: a real playlist.load reads the saved file back.
    match dispatch(
        &mut host,
        Command::PlaylistLoad {
            path: m3u.clone(),
            append: true,
        },
    ) {
        Ok(CommandOutcome::Completed(CommandResult::PlaylistItems { ids })) => {
            assert_eq!(
                ids,
                vec![PlaylistItemId(3), PlaylistItemId(4)],
                "the saved list reloaded as two fresh items"
            );
        }
        other => unreachable!("the saved m3u8 must load back: {other:?}"),
    }
    // json: the queue as the catalog's own wire items.
    let json = dir.0.join("saved.json");
    match dispatch(
        &mut host,
        Command::PlaylistSave {
            path: json.clone(),
            format: None,
        },
    ) {
        Ok(CommandOutcome::Completed(CommandResult::Unit)) => {}
        other => unreachable!("the json save must complete: {other:?}"),
    }
    let serialized = std::fs::read_to_string(&json).must();
    assert!(serialized.starts_with('['), "a JSON array of items: {serialized}");
    assert!(
        serialized.contains("\"kind\":\"file\"") && serialized.contains("Save one"),
        "the catalog's own item wire shape: {serialized}"
    );
    // xspf: the honest typed refusal — no XSPF writer exists.
    match dispatch(
        &mut host,
        Command::PlaylistSave {
            path: dir.0.join("saved.xspf"),
            format: Some(PlaylistSaveFormat::Xspf),
        },
    ) {
        Err(error) => {
            assert_eq!(error.code, commands::ErrorCode::Unsupported, "{error}");
            assert_eq!(error.stage, commands::Stage::Playlist, "{error}");
        }
        Ok(_) => unreachable!("the xspf save must refuse honestly"),
    }
    // An un-inferable extension without an explicit format.
    match dispatch(
        &mut host,
        Command::PlaylistSave {
            path: dir.0.join("saved.weird"),
            format: None,
        },
    ) {
        Err(error) => {
            assert_eq!(error.code, commands::ErrorCode::InvalidArgument, "{error}");
        }
        Ok(_) => unreachable!("an un-inferable format must refuse"),
    }
}

/// The load lane: append enqueues behind the current list; replace
/// (append=false) composes clear + enqueue — nothing opens, and the
/// queue's own read-back (a save) reflects exactly the loaded list.
#[test]
fn fx10_a03_load_appends_or_replaces() {
    let dir = TempDir::new("load");
    let wav = wav_path().display().to_string();
    let body = format!("#EXTM3U\n#EXTINF:-1,Loaded one\n{wav}\n#EXTINF:-1,Loaded two\n{wav}\n");
    let list = dir.write("loaded.m3u", body.as_bytes());
    let mut host = CliHost::new();
    let enqueue = dispatch(
        &mut host,
        Command::PlaylistEnqueueMany {
            items: vec![wav_item("Manual")],
        },
    );
    assert!(enqueue.is_ok(), "{enqueue:?}");
    // append: ids continue behind the existing item.
    match dispatch(
        &mut host,
        Command::PlaylistLoad {
            path: list.clone(),
            append: true,
        },
    ) {
        Ok(CommandOutcome::Completed(CommandResult::PlaylistItems { ids })) => {
            assert_eq!(
                ids,
                vec![PlaylistItemId(2), PlaylistItemId(3)],
                "append continues the queue's id counter"
            );
        }
        other => unreachable!("the append load must complete: {other:?}"),
    }
    // replace: the queue becomes exactly the loaded list.
    match dispatch(
        &mut host,
        Command::PlaylistLoad {
            path: list.clone(),
            append: false,
        },
    ) {
        Ok(CommandOutcome::Completed(CommandResult::PlaylistItems { ids })) => {
            assert_eq!(
                ids,
                vec![PlaylistItemId(4), PlaylistItemId(5)],
                "replace keeps ids never-reused while emptying the list"
            );
        }
        other => unreachable!("the replace load must complete: {other:?}"),
    }
    // The queue's own read-back: a save reflects exactly the loaded
    // list (the manual item is gone).
    let m3u = dir.0.join("after.m3u8");
    let save = dispatch(
        &mut host,
        Command::PlaylistSave {
            path: m3u.clone(),
            format: None,
        },
    );
    assert!(save.is_ok(), "{save:?}");
    let written = std::fs::read_to_string(&m3u).must();
    assert_eq!(
        written.matches("wav_pcm_s16le_44k1_st.wav").count(),
        2,
        "exactly the loaded two items: {written}"
    );
    assert!(
        !written.contains("Manual"),
        "the replaced item's title is gone: {written}"
    );
}

/// The clear honesty: the queue empties (the next save answers an
/// empty list) while the live session keeps playing — and at ITS
/// Ended edge the empty queue never advances (the honest stop that
/// realizes the catalog's "stops playback if an item was playing").
#[test]
fn fx10_a03_clear_empties_the_queue_and_the_ended_edge_stops() {
    let dir = TempDir::new("clear");
    let mut host = CliHost::new();
    let open = dispatch(
        &mut host,
        Command::SessionOpen {
            source: SourceSpec::File {
                path: wav_path(),
            },
            options: Default::default(),
        },
    );
    assert!(open.is_ok(), "{open:?}");
    // A plain `session.open` answers `Accepted` while the engine may
    // still sit in the transient `Buffering` (the open pumps only
    // until `Opening` clears — the class-A settle is the caller's
    // pacing, the REPL's post-command step): settle before asserting,
    // the harness's open-and-settle convention.
    host.settle();
    assert_eq!(host.state(), PlaybackState::Playing);
    let enqueue = dispatch(
        &mut host,
        Command::PlaylistEnqueueMany {
            items: vec![wav_item("Later")],
        },
    );
    assert!(enqueue.is_ok(), "{enqueue:?}");
    match dispatch(&mut host, Command::PlaylistClear) {
        Ok(CommandOutcome::Completed(CommandResult::Unit)) => {}
        other => unreachable!("clear must complete with Unit: {other:?}"),
    }
    assert_eq!(
        host.state(),
        PlaybackState::Playing,
        "the current item keeps playing — nothing opens or closes"
    );
    // The queue's read-back: an empty list.
    let empty = dir.0.join("empty.m3u8");
    let save = dispatch(
        &mut host,
        Command::PlaylistSave {
            path: empty.clone(),
            format: None,
        },
    );
    assert!(save.is_ok(), "{save:?}");
    let written = std::fs::read_to_string(&empty).must();
    assert_eq!(written, "#EXTM3U\n", "an emptied queue saves the bare header");
    // And at the session's own end, the empty queue does not advance:
    assert!(
        host.pump_until_state(PlaybackState::Ended, 2_000),
        "the cleared queue plays to its honest stop"
    );
    host.advance(4);
    assert_eq!(host.state(), PlaybackState::Ended, "never advances");
}

/// THE machine-mode chain through the real binary (the row's
/// open-playlist NDJSON bullet): `session.open` on the crafted
/// 2-item .m3u answers accepted with item one playing (its
/// media-info answers the WAV, never the playlist file),
/// `playlist.next` runs item two's lifecycle (a new session id in the
/// response envelope), the mode read-backs answer their payloads, and
/// the enqueue family assigns ids — no `unsupported-for-host`
/// anywhere on stdout or stderr.
#[test]
fn fx10_a03_machine_mode_playlist_chain() {
    let dir = TempDir::new("machine-mode");
    let wav = wav_path().display().to_string();
    let body = format!(
        "#EXTM3U\n#EXTINF:-1,Item one\n{wav}\n#EXTINF:-1,Item two\n{wav}\n"
    );
    let list = dir.write("chain.m3u", body.as_bytes()).display().to_string();
    let script = format!(
        concat!(
            "{{\"requestId\": 1, \"cmd\": \"session.open\", \"args\": {{\"source\": {{\"kind\": \"file\", \"path\": \"{list}\"}}}}}}\n",
            "{{\"requestId\": 2, \"cmd\": \"media.get-info\"}}\n",
            "{{\"requestId\": 3, \"cmd\": \"playlist.next\"}}\n",
            "{{\"requestId\": 4, \"cmd\": \"media.get-info\"}}\n",
            "{{\"requestId\": 5, \"cmd\": \"playlist.set-shuffle\", \"args\": {{\"enabled\": true}}}}\n",
            "{{\"requestId\": 6, \"cmd\": \"playlist.set-repeat\", \"args\": {{\"mode\": \"all\"}}}}\n",
            "{{\"requestId\": 7, \"cmd\": \"playlist.enqueue\", \"args\": {{\"source\": {{\"kind\": \"file\", \"path\": \"{wav}\"}}, \"title\": \"Machine added\"}}}}\n",
            "{{\"requestId\": 8, \"cmd\": \"playlist.enqueue-many\", \"args\": {{\"items\": [{{\"source\": {{\"kind\": \"file\", \"path\": \"{wav}\"}}, \"title\": \"Batch one\"}}]}}}}\n"
        ),
        list = list,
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
    assert_eq!(lines.len(), 8, "one NDJSON response per request:\n{out}{err}");
    // The open of the playlist file: accepted, item one's session (1).
    let response = lines[0];
    assert!(response.contains("\"requestId\":1"), "{response}");
    assert!(response.contains("\"accepted\""), "{response}");
    assert!(response.contains("\"session\":1"), "{response}");
    // Item one plays: media.get-info answers the WAV's own source.
    let response = lines[1];
    assert!(response.contains("\"requestId\":2"), "{response}");
    assert!(response.contains("\"kind\":\"media-info\""), "{response}");
    assert!(response.contains("wav_pcm_s16le_44k1_st.wav"), "{response}");
    assert!(
        !response.contains("chain.m3u"),
        "the playlist file itself never opened as media: {response}"
    );
    // next: item two's lifecycle — its own session id in the envelope.
    let response = lines[2];
    assert!(response.contains("\"requestId\":3"), "{response}");
    assert!(response.contains("\"accepted\""), "{response}");
    assert!(response.contains("\"session\":2"), "{response}");
    // The second media info trail (item two's).
    let response = lines[3];
    assert!(response.contains("\"requestId\":4"), "{response}");
    assert!(response.contains("\"kind\":\"media-info\""), "{response}");
    assert!(response.contains("wav_pcm_s16le_44k1_st.wav"), "{response}");
    // The mode read-backs.
    let response = lines[4];
    assert!(response.contains("\"requestId\":5"), "{response}");
    assert!(response.contains("\"kind\":\"applied-bool\""), "{response}");
    assert!(response.contains("\"value\":true"), "{response}");
    let response = lines[5];
    assert!(response.contains("\"requestId\":6"), "{response}");
    assert!(response.contains("\"kind\":\"applied-repeat\""), "{response}");
    assert!(response.contains("\"mode\":\"all\""), "{response}");
    // The enqueue family's id assignment over the loaded queue.
    let response = lines[6];
    assert!(response.contains("\"requestId\":7"), "{response}");
    assert!(response.contains("\"kind\":\"playlist-item\""), "{response}");
    assert!(response.contains("\"id\":3"), "{response}");
    let response = lines[7];
    assert!(response.contains("\"requestId\":8"), "{response}");
    assert!(response.contains("\"kind\":\"playlist-items\""), "{response}");
    assert!(response.contains("\"ids\":[4]"), "{response}");
    // The FX10 refusal string is gone from the whole transcript.
    for line in lines {
        assert!(
            !line.contains("unsupported-for-host"),
            "the FX10-A03 refusal must be gone: {line}"
        );
    }
    assert!(!err.contains("unsupported-for-host"), "{err}");
}

/// The without-session honest refusals of the surfaces this lane
/// owns beyond the queue: media.get-info (the chapters snapshot's
/// gate) and the chapter seek arm answer the family's not-ready.
#[test]
fn fx10_a03_without_session_surfaces_refuse_not_ready() {
    let mut host = CliHost::new();
    match dispatch(&mut host, Command::MediaGetInfo) {
        Err(error) => {
            assert_eq!(error.code, commands::ErrorCode::NotReady, "{error}");
            assert_eq!(error.stage, commands::Stage::Session, "{error}");
        }
        Ok(_) => unreachable!("media.get-info without a session must refuse"),
    }
    match dispatch(
        &mut host,
        Command::PlaybackSeek {
            target: commands::catalog::types::SeekTarget::Chapter { index: 0 },
        },
    ) {
        Err(error) => {
            assert_eq!(error.code, commands::ErrorCode::NotReady, "{error}");
            assert_eq!(error.stage, commands::Stage::Session, "{error}");
        }
        Ok(_) => unreachable!("a chapter seek without a session must refuse"),
    }
}
