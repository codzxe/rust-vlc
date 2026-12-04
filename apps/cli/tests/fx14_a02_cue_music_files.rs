//! FX14-A02 — the CUE music-file lane's binary- and host-level oracle
//! (row 082 `plfmt-cue`: UNREACHABLE → the consumer lane). The real
//! `lumen` binary's `--control-stdio` machine mode (the fx10_a09
//! driving pattern) drives the shipped lane end to end: `session.open
//! album.cue` routes through the open lane's playlist-first branch →
//! `playlist_files::load_playlist_file`'s CUE arm (the cue parser's
//! FIRST shipped consumer — `playlists::parse_cue_bytes` behind
//! `playlist.load` and the open lane) → the queue populates with ONE
//! ITEM PER TRACK WINDOW (the parser's INDEX-01 windows), and the
//! queue's CONTENT reads back on the wire through `playlist.save`.
//! The pre-wave shape — the typed refusal "cue sheets are the
//! music-file lane (Phase-4)" — must be gone from the transcript.
//!
//! The start-position half is honestly delimited (the module docs of
//! `playlist_files.rs` + `queue.rs` own the wording): the queue item
//! CARRIES the window's INDEX-01 start offset (`QueueItem::start_ns`
//! through `QueueModel::enqueue_window`, fed by the loader's public
//! `load_cue_windows` door), but the host lane's open path starts
//! playback at FILE START today — no code seeks to the offset — and
//! the live open/load lane enqueues the window rows through the §2.9
//! wire row (`PlaylistEnqueueItem`, source + title only), so the
//! live queue's window items carry `start_ns: None` until that
//! wire/host bridge lands. Both follow-ups are recorded in the wave
//! report, not fabricated here.
//!
//! The in-process halves ride the fx10_a03 pattern (the real
//! `lumen_dispatch` over a `CliHost`): the single-window sheet over
//! the real WAV fixture actually PLAYS the underlying music file
//! (`media.get-info` answers the wav's own source, never the sheet),
//! and the window mapping's start positions are pinned through the
//! public loader door + the queue model's window seam.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command as StdCommand, Stdio};

use commands::catalog::types::{PlaylistEnqueueItem, SourceSpec};
use commands::{Command, CommandOutcome, CommandResult, PlaybackState};
use lumen_cli::dispatch::lumen_dispatch;
use lumen_cli::host::CliHost;
use lumen_cli::playlist_files::load_cue_windows;
use lumen_cli::queue::QueueModel;
use testkit::Must;

/// The stereo PCM fixture (the fx9/fx10 machine-mode suites' media —
/// the generated `xtask fixtures` corpus, `wav_pcm_s16le_44k1_st.wav`).
fn wav_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/generated/valid/wav_pcm_s16le_44k1_st.wav")
}

/// A temp dir that removes itself (the fx9/fx10 suite's convention).
struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("lumen-fx14-a02-{tag}-{}", std::process::id())); // lumen-allow-literal: cfg(test) scratch filename — test-only, never a shipped surface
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

/// A crafted three-window album sheet over the real WAV fixture: two
/// titled windows, a title-less middle one carrying an in-file pregap
/// (INDEX 00..01 — excluded from the window's start per cue.rs's
/// rule), and a third window at 02:25 (175 frames).
fn album_cue(dir: &TempDir) -> PathBuf {
    let wav = wav_path().display().to_string();
    let body = format!(
        "REM GENRE Ambient\nPERFORMER \"The Artist\"\nFILE \"{wav}\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Alpha\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    INDEX 00 00:00:50\n    INDEX 01 00:01:00\n  TRACK 03 AUDIO\n    TITLE \"Gamma\"\n    INDEX 01 00:02:25\n",
        wav = wav,
    );
    dir.write("album.cue", body.as_bytes())
}

/// Run the real binary's machine mode over one NDJSON script
/// (the fx9/fx10 machine-mode harness shape).
fn run_machine_mode(script: &str) -> (String, String, i32) {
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
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        output.status.code().unwrap_or(-1),
    )
}

/// Count the `"ids": […]` rows in one `playlist-items` response — the
/// ids' VALUES are the queue model's own; only the count is the
/// loader's arrival truth.
fn count_ids(response: &str) -> usize {
    let Some(start) = response.find("\"ids\":[") else {
        return 0;
    };
    let rest = &response[start + 7..];
    let end = rest.find(']').unwrap_or(rest.len());
    let list = &rest[..end];
    if list.is_empty() {
        0
    } else {
        list.split(',').count()
    }
}

/// Dispatch one catalog command through the REAL entry (the fx10_a03
/// harness shape — the same `lumen_dispatch` the machine mode and the
/// desktop/tauri shells drive, ARCH-5: one command layer).
fn dispatch(
    host: &mut CliHost,
    command: Command,
) -> Result<CommandOutcome<CommandResult>, commands::CommandError> {
    lumen_dispatch(
        host,
        &commands::WireRequest {
            request_id: commands::envelope::RequestId(1),
            command,
        },
    )
    .result
}

/// THE end-to-end oracle (the fx10_a09 pattern): `lumen open
/// album.cue` — the pre-wave dying path (the typed "music-file lane"
/// refusal) — now populates the queue with ONE ITEM PER TRACK WINDOW;
/// `playlist.load` of the same sheet answers the three window ids; and
/// `playlist.save` reads the queue's CONTENT back on the wire: three
/// entries in sheet order, the titled windows' titles verbatim, the
/// title-less one derived from the sheet's own track number, every
/// location the underlying music file.
#[test]
fn fx14_a02_machine_mode_open_cue_loads_one_item_per_track_window() {
    let dir = TempDir::new("machine-open");
    let cue = album_cue(&dir);
    let out = dir.0.join("windows.m3u8");
    let cue_path = cue.display().to_string();
    let out_path = out.display().to_string();
    let wav = wav_path().display().to_string();
    let script = format!(
        "{{\"requestId\": 1, \"cmd\": \"session.open\", \"args\": {{\"source\": {{\"kind\": \"file\", \"path\": \"{cue}\"}}}}}}\n\
         {{\"requestId\": 2, \"cmd\": \"playlist.load\", \"args\": {{\"path\": \"{cue}\", \"append\": false}}}}\n\
         {{\"requestId\": 3, \"cmd\": \"playlist.save\", \"args\": {{\"path\": \"{out}\"}}}}\n",
        cue = cue_path,
        out = out_path,
    );
    let (stdout, stderr, code) = run_machine_mode(&script);
    assert_eq!(code, 0, "stdout:\n{stdout}\nstderr:\n{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        3,
        "one NDJSON response per request:\n{stdout}{stderr}"
    );
    // The open of the .cue is accepted (class A; the playlist-first
    // branch — the first WINDOW's music file opened, never the sheet
    // probed as media).
    assert!(lines[0].contains("\"requestId\":1"), "{}", lines[0]);
    assert!(lines[0].contains("\"accepted\""), "{}", lines[0]);
    // The load answers the loader's arrival truth: the three window
    // ids on the wire.
    assert!(lines[1].contains("\"requestId\":2"), "{}", lines[1]);
    assert!(
        lines[1].contains("\"kind\":\"playlist-items\""),
        "{}",
        lines[1]
    );
    assert_eq!(
        count_ids(lines[1]),
        3,
        "one queue item per track window:\n{stdout}{stderr}"
    );
    // The save completes (class S) — the queue's content below.
    assert!(lines[2].contains("\"requestId\":3"), "{}", lines[2]);
    assert!(!lines[2].contains("\"error\""), "{}", lines[2]);
    // The retired refusal is gone from the whole transcript, and the
    // pre-wave unserved shape never returns.
    for line in lines {
        assert!(
            !line.contains("cue sheets are the music-file lane"),
            "the retired typed refusal must be gone: {line}"
        );
        assert!(
            !line.contains("unsupported-for-host"),
            "the pre-wave unserved refusal must be gone: {line}"
        );
    }
    // The queue's content, read back through the save: three titled
    // entries in sheet order, every location the underlying wav.
    let saved = std::fs::read_to_string(&out).must();
    let extinf: Vec<&str> = saved
        .lines()
        .filter(|line| line.starts_with("#EXTINF:"))
        .collect();
    assert_eq!(
        extinf,
        vec![
            "#EXTINF:-1,Alpha",
            "#EXTINF:-1,Track 02",
            "#EXTINF:-1,Gamma",
        ],
        "the window rows in sheet order:\n{saved}"
    );
    let locations: Vec<&str> = saved
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect();
    assert_eq!(locations.len(), 3, "three window rows:\n{saved}");
    assert!(
        locations.iter().all(|line| *line == wav),
        "every row points at the underlying music file:\n{saved}"
    );
}

/// THE plays-item-one oracle (the fx10_a03 pattern): a single-window
/// sheet over the REAL wav fixture opens through the playlist-first
/// branch and PLAYS the underlying music file — `media.get-info`
/// answers the wav's own source, never the cue sheet itself.
#[test]
fn fx14_a02_open_cue_plays_the_underlying_music_file() {
    let dir = TempDir::new("open-plays");
    let wav = wav_path().display().to_string();
    let body = format!(
        "FILE \"{wav}\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Solo Window\"\n    INDEX 01 00:00:00\n",
        wav = wav,
    );
    let cue = dir.write("solo.cue", body.as_bytes());
    let mut host = CliHost::new();
    match dispatch(
        &mut host,
        Command::SessionOpen {
            source: SourceSpec::File { path: cue },
            options: Default::default(),
        },
    ) {
        Ok(CommandOutcome::Accepted { session, .. }) => {
            assert!(session.is_some(), "the first window's open answered");
        }
        other => unreachable!("the cue open must route to the music file: {other:?}"),
    }
    assert_eq!(host.state(), PlaybackState::Playing, "the wav plays");
    match dispatch(&mut host, Command::MediaGetInfo) {
        Ok(CommandOutcome::Completed(CommandResult::MediaInfo { info })) => {
            assert_eq!(
                info.source,
                SourceSpec::File { path: wav_path() },
                "the underlying MUSIC file opened, not the cue sheet itself"
            );
        }
        other => unreachable!("media.get-info must complete: {other:?}"),
    }
}

/// THE start-position oracle (the honest-delimit half): the loader's
/// public window door answers each window's INDEX-01 start offset —
/// track 2's in-file pregap excluded (the start is the INDEX-01
/// offset, never the pregap's earlier edge) — and the queue model's
/// window seam RECORDS them on real `QueueItem`s. A plain §2.9
/// enqueue carries no start (`None`), the delimit's other half.
#[test]
fn fx14_a02_cue_windows_carry_the_start_positions() {
    let dir = TempDir::new("window-starts");
    let cue = album_cue(&dir);
    let wav = wav_path();
    let windows = match load_cue_windows(&cue) {
        Ok(windows) => windows,
        Err(err) => unreachable!("{err}"),
    };
    assert_eq!(windows.len(), 3, "one window per track:\n{windows:?}");
    // 00:00:00 → 0; 00:01:00 → 1 s (the 50-frame pregap before it
    // stays OUT of the start); 00:02:25 → 175 frames → 2.333… s.
    assert_eq!(
        windows
            .iter()
            .map(|window| window.start_ns)
            .collect::<Vec<_>>(),
        vec![0, 1_000_000_000, 2_333_333_333]
    );
    assert_eq!(
        windows[0].item.title.as_deref(),
        Some("Alpha"),
        "titles ride the window rows"
    );
    assert_eq!(
        windows[1].item.title.as_deref(),
        Some("Track 02"),
        "the title-less window reads as the sheet's own track number"
    );
    // The model seam: the window rows enqueue as real queue items WITH
    // their start offsets recorded (the queue item CARRIES the start).
    let mut model = QueueModel::new();
    for window in windows {
        let _ = model.enqueue_window(window.item, window.start_ns);
    }
    let items = model.items();
    assert_eq!(items.len(), 3);
    assert_eq!(
        items
            .iter()
            .map(|item| item.title.clone())
            .collect::<Vec<_>>(),
        vec![
            Some("Alpha".to_string()),
            Some("Track 02".to_string()),
            Some("Gamma".to_string()),
        ]
    );
    assert!(items
        .iter()
        .all(|item| item.source == SourceSpec::File { path: wav.clone() }));
    assert_eq!(
        items.iter().map(|item| item.start_ns).collect::<Vec<_>>(),
        vec![Some(0), Some(1_000_000_000), Some(2_333_333_333)],
        "the window starts are recorded on the queue items"
    );
    // The delimit's other half: a plain §2.9 enqueue carries no start
    // (the wire row is source + title only today).
    let _ = model.enqueue(PlaylistEnqueueItem {
        source: SourceSpec::File { path: wav },
        title: None,
    });
    assert_eq!(
        model.items()[3].start_ns,
        None,
        "a plain enqueue carries no window start"
    );
}
