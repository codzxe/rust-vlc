//! FX14-A01 — the ASF open lane's regression suite (REALITY-RESCORE
//! row 007 `container-asf`, verdict UNREACHABLE → the shipped
//! consumer lane): the demux crate's real, tested ASF demuxer had
//! ZERO shipped consumers (no ASF probe signature, no container-host
//! arm — rg-verified this session), so every shipped binary refused
//! ASF typed (`probe.no-demuxer`, the compat-matrix run's measured
//! refusal; audit/final/CONTRADICTIONS.md C-009). This suite pins
//! the landed lane end-to-end:
//!
//! * the probe names the family on REAL bytes (the demux crate's
//!   committed ffmpeg-authored fixtures — mjpeg video, PCM audio and
//!   the honest unhinted WMV2/WMAv2 pair — plus the crafted vector);
//! * the REAL [`CliHost`] open lane (the `lumen_dispatch` entry the
//!   machine mode and the desktop shells drive): a crafted PCM
//!   session settles Playing, decodes (sample frames out, the
//!   consumer's counters), runs to its end and `media.get-info`
//!   answers the probe's `asf` container id with the track facts;
//! * the committed `asf_mjpeg.asf` fixture decodes video through the
//!   existing `mjpeg` dispatch arm — frames accepted, presented,
//!   nothing refused;
//! * the real binary twice: the `--control-stdio` NDJSON chain
//!   (open → media.get-info → the wire's `container:"asf"`) and the
//!   `lumen open` session-script lanes (accept / play to the end / the
//!   typed `--no-audio` empty-session refusal / the `--no-video`
//!   survivor).
//!
//! The honest delimits the row keeps (recorded in the matrix note):
//! WMA audio and WMV1/2/3/VC-1/MSMPEG4 video decode stay refused
//! typed (`cli.codec_unavailable` — no decoder arms); the container
//! lane itself (probe → demux → packets → decodable payloads) is
//! what this suite executes.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command as StdCommand, Stdio};
use std::sync::Arc;

use commands::envelope::RequestId;
use commands::{Command, CommandOutcome, CommandResult, PlaybackState, WireRequest};
use lumen_cli::dispatch::lumen_dispatch;
use lumen_cli::host::CliHost;
use testkit::Must;

/// A demux-crate committed fixture (sha256-pinned by the demux
/// suite — cross-crate read-only, the registry_roundtrip.rs
/// crate-relative convention).
fn demux_fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/demux/src/asf/fixtures")
        .join(name)
}

/// A temp dir that removes itself (the fx10_a03 suite's convention).
struct TempDir(PathBuf);
impl TempDir {
    fn new() -> TempDir {
        // The counter suffix keeps each test's scratch dir distinct:
        // cargo test runs this file's five tests in parallel threads,
        // and one shared `/tmp/lumen-fx14-a01-<pid>` name would let the
        // first finisher's `Drop` delete the dir out from under the
        // still-running siblings (the observed ENOENT).
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "lumen-fx14-a01-{}-{seq}",
            std::process::id()
        )); // lumen-allow-literal: cfg(test) scratch dir name — test-only, never a shipped surface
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

// ---------------------------------------------------------------------------
// The crafted-bytes seam: the demux crate's own public `test_support`
// builders + a local copy of the data-packet vector builder (the
// demux crate's `data_packet`, non-exported — copied verbatim with
// its lineage comment, the containers/asf.rs unit-test twin).
// ---------------------------------------------------------------------------

/// One synthesized payload spec (the ffmpeg-verified field set —
/// `crates/demux/src/asf/tests.rs`'s `P`).
struct P {
    stream: u16,
    keyframe: bool,
    mo: u8,
    offset: u32,
    replicated: Option<(u32, u32)>,
    data: Vec<u8>,
}

/// Encode one payload header + data (the `5d` property-flags form —
/// the demux tests' `payload_bytes` verbatim).
fn payload_bytes(p: &P) -> Vec<u8> {
    let mut b = Vec::new();
    b.push((if p.keyframe { 0x80 } else { 0x00 }) | u8::try_from(p.stream).unwrap_or(0x7F));
    b.push(p.mo);
    b.extend_from_slice(&p.offset.to_le_bytes());
    match p.replicated {
        Some((size, pts)) => {
            b.push(8);
            b.extend_from_slice(&size.to_le_bytes());
            b.extend_from_slice(&pts.to_le_bytes());
        }
        None => b.push(0),
    }
    b.extend_from_slice(&(p.data.len() as u16).to_le_bytes());
    b.extend_from_slice(&p.data);
    b
}

/// Build one fixed-size data packet (the demux tests' `data_packet`
/// verbatim: audio-spread EC, flags 0x11, property flags 0x5d,
/// padding patched to close the packet exactly).
fn data_packet(send_ms: u32, duration_ms: u16, payloads: &[P], total: usize) -> Vec<u8> {
    let mut b = Vec::with_capacity(total);
    b.extend_from_slice(&[0x82, 0x00, 0x00]); // Error correction
    b.push(0x11); // Packet flags: type 01 + padding field present
    b.push(0x5d); // Property flags (the ffmpeg constant)
    b.extend_from_slice(&[0x00, 0x00]); // Padding length (patched)
    b.extend_from_slice(&send_ms.to_le_bytes());
    b.extend_from_slice(&duration_ms.to_le_bytes());
    b.push(0x80 | payloads.len() as u8); // Payload count (high bit)
    for p in payloads {
        b.extend_from_slice(&payload_bytes(p));
    }
    let padding = total - b.len();
    assert!(padding <= u16::MAX as usize, "packet overflow");
    b[5..7].copy_from_slice(&(padding as u16).to_le_bytes());
    b.extend(std::iter::repeat_n(0u8, padding));
    assert_eq!(b.len(), total);
    b
}

/// A completed-object payload spec (the demux tests' `object`).
fn object(stream: u16, keyframe: bool, mo: u8, pts_ms: u32, data: &[u8]) -> P {
    P {
        stream,
        keyframe,
        mo,
        offset: 0,
        replicated: Some((data.len() as u32, pts_ms)),
        data: data.to_vec(),
    }
}

/// The crafted PCM lane: 8 kHz mono 16-bit, four 66-byte packets each
/// carrying one completed 34-byte object (17 sample frames a packet —
/// 68 sample frames total, pts 0/100/200/300 ms).
fn crafted_pcm_asf() -> Arc<[u8]> {
    let wfx = demux::asf::test_support::waveformatex(0x0001, 1, 8000, 2, 16);
    let packets: Vec<Vec<u8>> = (0..4u32)
        .map(|index| {
            data_packet(
                index * 100,
                100,
                &[object(
                    1,
                    true,
                    (index as u8) + 1,
                    index * 100,
                    &[(index * 7 % 256) as u8; 34],
                )],
                66,
            )
        })
        .collect();
    demux::asf::test_support::asf_with_packets(&wfx, 0, 66, &packets, None)
}

/// Dispatch one catalog command through the REAL entry (the same
/// `lumen_dispatch` the machine mode and the desktop shells drive).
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

/// THE probe naming (the assignment's (d), on real bytes): the three
/// committed ffmpeg-authored fixtures and the crafted vector, through
/// the REAL builtin registry — every one probes `asf` above the
/// threshold, the decodable families carry their track hints named
/// exactly as the demuxer names them, and the WMV2/WMAv2 pair stays
/// honestly unhinted (no decoder arm exists for either — never a
/// promise).
#[test]
fn fx14_a01_probe_names_the_asf_family_on_real_bytes() {
    use media_types::ids::MediaKind;
    let registry = media_probe::ProbeRegistry::with_builtins();
    let config = media_probe::ProbeConfig::new(4096, 60).must();
    let meta = media_probe::SourceMeta::new(None, Some("asf"));
    for path in [
        demux_fixture("asf_mjpeg.asf"),
        demux_fixture("asf_pcm_s16le.wma"),
        demux_fixture("wmv_wmv2_wma_av.wmv"),
    ] {
        let bytes = std::fs::read(&path).must();
        let window = &bytes[..bytes.len().min(4096)];
        let report = registry.probe(window, &meta, &config).must();
        assert_eq!(
            report.format.as_str(),
            "asf",
            "{}: the family id the open path routes on",
            path.display()
        );
        assert!(
            report.confidence.as_u8() >= 60,
            "{}: {} below the threshold",
            path.display(),
            report.confidence.as_u8()
        );
    }
    // The hint rows: mjpeg + pcm hint, the wmv/wma pair does not.
    let hints = |path: &PathBuf| {
        let bytes = std::fs::read(path).must();
        let window = &bytes[..bytes.len().min(4096)];
        registry
            .probe(window, &meta, &config)
            .must()
            .track_hints
            .iter()
            .map(|hint| (hint.kind, hint.codec.as_str().to_string()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        hints(&demux_fixture("asf_mjpeg.asf")),
        vec![(MediaKind::Video, "mjpeg".to_string())]
    );
    assert_eq!(
        hints(&demux_fixture("asf_pcm_s16le.wma")),
        vec![(MediaKind::Audio, "pcm_s16le".to_string())]
    );
    assert!(
        hints(&demux_fixture("wmv_wmv2_wma_av.wmv")).is_empty(),
        "wmv2/wmav2 carry no decoder — never a hint"
    );
    // And the crafted vector (the container host's own builder bytes).
    let crafted = crafted_pcm_asf();
    let report = registry.probe(&crafted, &meta, &config).must();
    assert_eq!(report.format.as_str(), "asf");
    assert_eq!(
        report
            .track_hints
            .iter()
            .map(|hint| (hint.kind, hint.codec.as_str().to_string()))
            .collect::<Vec<_>>(),
        vec![(MediaKind::Audio, "pcm_s16le".to_string())]
    );
}

/// THE crafted PCM session through the REAL CliHost open lane: open
/// accepts inside a session, the state settles Playing, `advance`
/// runs the whole media to its end, the consumer's audio counters
/// prove decode (frames accepted > 0, nothing refused), the position
/// moved (the audio-master sample counter), and `media.get-info`
/// answers the probe's `asf` container id with the PCM track's
/// geometry.
#[test]
fn fx14_a01_crafted_pcm_session_opens_decodes_and_ends() {
    let dir = TempDir::new();
    let crafted = dir.write("crafted.wma", &crafted_pcm_asf());
    let mut host = CliHost::new();
    match dispatch(
        &mut host,
        Command::SessionOpen {
            source: commands::catalog::types::SourceSpec::File {
                path: crafted.clone(),
            },
            options: Default::default(),
        },
    ) {
        Ok(CommandOutcome::Accepted { session, .. }) => {
            assert!(session.is_some(), "the open answered inside a session");
        }
        other => unreachable!("the crafted ASF open must accept: {other:?}"),
    }
    host.settle();
    assert_eq!(host.state(), PlaybackState::Playing, "settled and playing");

    // The probe names the format (d): the info's container is the
    // probe id, the track row carries the demuxer's descriptor and
    // the harvested geometry.
    match dispatch(&mut host, Command::MediaGetInfo) {
        Ok(CommandOutcome::Completed(CommandResult::MediaInfo { info })) => {
            assert_eq!(info.container.as_deref(), Some("asf"));
            assert_eq!(info.tracks.len(), 1);
            assert_eq!(
                info.tracks[0].codec.description.as_deref(),
                Some("pcm_s16le"),
                "the demuxer's own descriptor"
            );
            let audio = info.tracks[0].audio.as_ref();
            let audio = match audio {
                Some(audio) => audio,
                None => unreachable!("the PCM track carries its geometry"),
            };
            assert_eq!(audio.channels, 1);
            assert_eq!(audio.sample_rate, Some(8000));
        }
        other => unreachable!("media.get-info must complete: {other:?}"),
    }

    // The run: the whole media plays out to its end.
    host.advance(lumen_cli::host::RUN_PUMPS as u32);
    assert_eq!(host.state(), PlaybackState::Ended, "the run ended");
    assert!(host.position_us() > 0, "the sample counter moved");
    let (accepted, refused, stale) = match host.audio_lane_counters() {
        Some(counters) => counters,
        None => unreachable!("the audio lane wired its consumer"),
    };
    assert!(
        accepted >= 4,
        "the four packets decoded (frames accepted: {accepted})"
    );
    assert_eq!(refused, 0, "nothing refused");
    assert_eq!(stale, 0, "nothing dropped stale");
}

/// THE committed MJPEG fixture through the REAL CliHost open lane:
/// the video limb decodes — every one of the ffmpeg-authored frames
/// reaches the consumer, presents flow through the renderer's
/// headless lane, nothing is refused — and `media.get-info` answers
/// the coded geometry the BITMAPINFOHEADER declared.
#[test]
fn fx14_a01_mjpeg_fixture_decodes_video_frames() {
    let mut host = CliHost::new();
    match dispatch(
        &mut host,
        Command::SessionOpen {
            source: commands::catalog::types::SourceSpec::File {
                path: demux_fixture("asf_mjpeg.asf"),
            },
            options: Default::default(),
        },
    ) {
        Ok(CommandOutcome::Accepted { session, .. }) => {
            assert!(session.is_some());
        }
        other => unreachable!("the committed ASF fixture must open: {other:?}"),
    }
    host.settle();
    assert_eq!(host.state(), PlaybackState::Playing, "settled and playing");
    match dispatch(&mut host, Command::MediaGetInfo) {
        Ok(CommandOutcome::Completed(CommandResult::MediaInfo { info })) => {
            assert_eq!(info.container.as_deref(), Some("asf"));
            assert_eq!(info.tracks.len(), 1);
            assert_eq!(
                info.tracks[0].codec.description.as_deref(),
                Some("mjpeg"),
                "the demuxer's own descriptor"
            );
            let video = info.tracks[0].video.as_ref();
            let video = match video {
                Some(video) => video,
                None => unreachable!("the MJPEG track carries its geometry"),
            };
            assert_eq!((video.width, video.height), (64, 48));
            assert!(
                video.frame_rate.is_none(),
                "ASF declares no frame rate — the honest None"
            );
        }
        other => unreachable!("media.get-info must complete: {other:?}"),
    }
    host.advance(lumen_cli::host::RUN_PUMPS as u32);
    // The video-only pacing keeps the session at the playing boundary
    // (the ivf rows' own measured truth — end-of-media is the
    // audio-master lanes' assertion); the decode proof is the
    // accounting, not the state.
    assert!(
        matches!(host.state(), PlaybackState::Playing | PlaybackState::Ended),
        "no fatal on the video lane: {:?}",
        host.state()
    );
    let accounting = host.headless_accounting().must();
    assert!(
        accounting.frames_accepted >= 10,
        "every ffmpeg-authored frame decoded (10 at 10 fps × 1 s): {accounting:?}"
    );
    assert!(
        accounting.video_presented >= 1,
        "the renderer's headless lane presented: {accounting:?}"
    );
    assert_eq!(accounting.video_refused, 0, "{accounting:?}");
    assert_eq!(accounting.frames_refused, 0, "{accounting:?}");
    assert_eq!(accounting.scheduler_dropped_late, 0, "{accounting:?}");
}

/// THE machine-mode NDJSON chain through the real binary (the
/// FX4-A02/FX5-A03/FX10-A03 precedent): `session.open` on the
/// crafted ASF answers accepted with a live session, and
/// `media.get-info` answers the wire's `container:"asf"` with the
/// demuxer's own track descriptor and geometry — no
/// `unsupported-for-host` anywhere.
#[test]
fn fx14_a01_machine_mode_opens_asf_and_names_the_container() {
    let dir = TempDir::new();
    let crafted = dir
        .write("machine-mode.wma", &crafted_pcm_asf())
        .display()
        .to_string();
    let script = format!(
        concat!(
            "{{\"requestId\": 1, \"cmd\": \"session.open\", \"args\": {{\"source\": {{\"kind\": \"file\", \"path\": \"{crafted}\"}}}}}}\n",
            "{{\"requestId\": 2, \"cmd\": \"media.get-info\"}}\n"
        ),
        crafted = crafted,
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
        2,
        "one NDJSON response per request:\n{out}{err}"
    );
    let response = lines[0];
    assert!(response.contains("\"requestId\":1"), "{response}");
    assert!(response.contains("\"accepted\""), "{response}");
    assert!(response.contains("\"session\":1"), "{response}");
    let response = lines[1];
    assert!(response.contains("\"requestId\":2"), "{response}");
    assert!(response.contains("\"kind\":\"media-info\""), "{response}");
    assert!(
        response.contains("\"container\":\"asf\""),
        "the probe's format id on the wire: {response}"
    );
    assert!(
        response.contains("\"description\":\"pcm_s16le\""),
        "the demuxer's own descriptor: {response}"
    );
    assert!(
        response.contains("\"channels\":1") && response.contains("\"sampleRate\":8000"),
        "the harvested PCM geometry: {response}"
    );
    assert!(!err.contains("unsupported-for-host"), "{err}");
    for line in lines {
        assert!(!line.contains("unsupported-for-host"), "{line}");
    }
}

/// THE `lumen open` session-script lanes (the container-conformance
/// row shape, the WAV row's audio-only pattern): the crafted PCM
/// media accepts, plays to its end (the `end-of-media` event and the
/// honest `(0.0%)` — ASF declares no extent), `--no-audio` is the
/// typed empty-session refusal naming the container, `--no-video` is
/// the no-op survivor (audio-only family).
#[test]
fn fx14_a01_binary_open_lanes_accept_and_refuse_honestly() {
    let dir = TempDir::new();
    let path = dir
        .write("binary-lane.wma", &crafted_pcm_asf())
        .display()
        .to_string();
    let (out, err, code) = run(&["open", &path], "advance 512\ntime\nquit\n");
    assert_eq!(code, 0, "lane asf must exit clean:\nstdout:\n{out}");
    assert!(out.contains("ok: accepted session=1"), "{out}");
    assert!(err.is_empty(), "lane asf stderr:\n{err}");
    assert!(out.contains("event: end-of-media"), "{out}");
    assert!(out.contains("ok: time "), "{out}");
    assert!(
        out.contains("(0.0%)"),
        "the honest unknown-extent fraction: {out}"
    );

    // `--no-audio` empties the session: the typed exit-65 refusal
    // naming the container (the wav row's measured shape).
    let (out, err, code) = run(&["open", &path, "--no-audio"], "quit\n");
    assert_eq!(
        code, 65,
        "lane asf --no-audio:\nstdout:\n{out}\nstderr:\n{err}"
    );
    assert!(err.contains("[control.unsupported]"), "{err}");
    assert!(err.contains("session.no-decodable-track"), "{err}");
    assert!(
        err.contains("container `asf` tracks: (none reported)"),
        "the refusal names the probe's container id: {err}"
    );
    assert!(!out.contains("ok: accepted"), "{out}");

    // `--no-video` is a no-op (there is no video limb to drop).
    let (out, _err, code) = run(&["open", &path, "--no-video"], "quit\n");
    assert_eq!(code, 0, "lane asf --no-video:\n{out}");
    assert!(out.contains("ok: accepted session=1"), "{out}");
}

/// Run the binary once with `args` and a piped stdin script (the
/// container-conformance `run` helper verbatim).
fn run(args: &[&str], script: &str) -> (String, String, i32) {
    let mut child = StdCommand::new(env!("CARGO_BIN_EXE_lumen"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .must();
    {
        let stdin = child.stdin.as_mut().must();
        if let Err(err) = stdin.write_all(script.as_bytes()) {
            assert_eq!(
                err.kind(),
                std::io::ErrorKind::BrokenPipe,
                "unexpected stdin write failure: {err}"
            );
        }
    }
    let output = child.wait_with_output().must();
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        output.status.code().unwrap_or(-1),
    )
}
