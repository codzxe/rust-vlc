//! FX15-A02 — the AU container family's regression suite
//! (REALITY-RESCORE row 011 `container-au`, the "5.A2 sibling;
//! trivial" note's landing): the Sun/NeXT AU family had ZERO shipped
//! consumers (no AU probe signature, no container-host arm — the
//! matrix row read `not_started` across all four platforms), so no
//! shipped binary could open a `.snd` file. This suite pins the
//! landed lane end-to-end:
//!
//! * the probe names the family on crafted bytes (the served
//!   big-endian PCM encodings with their track hints; the mu-law and
//!   8-bit-linear refusals honestly unhinted; the byte-swapped
//!   little-endian flavor an honest unknown);
//! * the REAL [`CliHost`] open lane (the `lumen_dispatch` entry the
//!   machine mode and the desktop shells drive): a crafted PCM
//!   session settles Playing, decodes (sample frames out, the
//!   consumer's counters), runs to its end and `media.get-info`
//!   answers the probe's `au` container id with the track facts;
//! * the real binary twice: the `--control-stdio` NDJSON chain (open
//!   → media.get-info → the wire's `container:"au"`) and the
//!   `lumen open` session-script lanes (accept / play to the end /
//!   the typed `--no-audio` empty-session refusal / the `--no-video`
//!   survivor / the `--start-time` landing at half the media);
//! * the demux-stage refusal through the real binary: a crafted
//!   mu-law AU refuses typed (`demux.au.unsupported-encoding`, exit
//!   65) — the honest answer for the family's most common
//!   in-the-wild encoding, which this engine has no decoder for.
//!
//! The honest delimits the row keeps (recorded in the matrix note):
//! mu-law (Sun encoding 1), 8-bit linear (2 — signed, no `pcm_s8`
//! registry descriptor) and the ADPCM/G.72x codes refuse typed at
//! the demux stage (no decoder arms); the little-endian AU flavor
//! ("dns.") probes as an honest unknown (a recorded known gap, the
//! ID3-prefix precedent). No committed ffmpeg fixture lane exists
//! for this family — the crafted vectors (the demux crate's own
//! public `test_support` builders) are the evidence.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command as StdCommand, Stdio};
use std::sync::Arc;

use commands::envelope::RequestId;
use commands::{Command, CommandOutcome, CommandResult, PlaybackState, WireRequest};
use lumen_cli::dispatch::lumen_dispatch;
use lumen_cli::host::CliHost;
use testkit::Must;

/// A temp dir that removes itself (the fx10_a03/fx14_a01
/// convention).
struct TempDir(PathBuf);
impl TempDir {
    fn new() -> TempDir {
        // The counter suffix keeps each test's scratch dir distinct:
        // cargo test runs this file's tests in parallel threads.
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("lumen-fx15-a02-{}-{seq}", std::process::id())); // lumen-allow-literal: cfg(test) scratch dir name — test-only, never a shipped surface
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

/// The crafted served PCM lane: 8 kHz mono 16-bit big-endian, 800
/// whole sample frames (a 0.100 s media — one 1600-byte packet, the
/// arithmetic exact).
fn crafted_pcm_au() -> Arc<[u8]> {
    demux::au::test_support::minimal_au(
        1,
        8_000,
        demux::au::format::ENC_LINEAR16,
        &vec![0x5Au8; 800 * 2],
    )
}

/// A crafted mu-law AU (Sun encoding 1 — structurally valid, the
/// encoding this engine refuses typed).
fn crafted_mulaw_au() -> Arc<[u8]> {
    demux::au::test_support::minimal_au(1, 8_000, demux::au::format::ENC_MULAW, &[0u8; 4])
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

/// THE probe naming on crafted bytes: the served encodings probe `au`
/// above the threshold with their track hints named exactly as the
/// demuxer names them; mu-law and 8-bit linear stay honestly
/// unhinted (no decoder arm exists for either — never a promise); the
/// byte-swapped little-endian flavor does not anchor at all.
#[test]
fn fx15_a02_probe_names_the_au_family_on_crafted_bytes() {
    use media_types::ids::MediaKind;
    let registry = media_probe::ProbeRegistry::with_builtins();
    let config = media_probe::ProbeConfig::new(4096, 60).must();
    let meta = media_probe::SourceMeta::new(None, Some("au"));

    for (code, descriptor) in [
        (demux::au::format::ENC_LINEAR16, "pcm_s16be"),
        (demux::au::format::ENC_LINEAR24, "pcm_s24be"),
        (demux::au::format::ENC_LINEAR32, "pcm_s32be"),
        (demux::au::format::ENC_FLOAT32, "pcm_f32be"),
        (demux::au::format::ENC_FLOAT64, "pcm_f64be"),
    ] {
        let bytes = (*demux::au::test_support::minimal_au(1, 48_000, code, &[0x5Au8; 8])).to_vec();
        let report = registry.probe(&bytes, &meta, &config).must();
        assert_eq!(
            report.format.as_str(),
            "au",
            "encoding {code}: the family id the open path routes on"
        );
        assert!(
            report.confidence.as_u8() >= 60,
            "encoding {code}: {} below the threshold",
            report.confidence.as_u8()
        );
        assert_eq!(report.track_hints.len(), 1, "encoding {code}");
        assert_eq!(report.track_hints[0].kind, MediaKind::Audio);
        assert_eq!(
            report.track_hints[0].codec.as_str(),
            descriptor,
            "encoding {code}: named exactly as the demuxer names it"
        );
    }

    // The refused encodings: the family is named (the magic intact),
    // the track is not — the demuxer's typed refusal owns them.
    for code in [
        demux::au::format::ENC_MULAW,
        demux::au::format::ENC_LINEAR8,
        10,
        23,
    ] {
        let bytes = (*demux::au::test_support::minimal_au(1, 8_000, code, &[0u8; 4])).to_vec();
        let report = registry.probe(&bytes, &meta, &config).must();
        assert_eq!(report.format.as_str(), "au", "encoding {code}");
        assert!(
            report.track_hints.is_empty(),
            "encoding {code}: never a hint for an undecodable stream"
        );
    }

    // The byte-swapped little-endian flavor ("dns."): the honest
    // unknown (the recorded known gap both layers share).
    let swapped: Vec<u8> = {
        let mut b = b"dns.\x00\x00\x00\x18".to_vec();
        b.extend_from_slice(&[0u8; 16]);
        b
    };
    let err = match registry.probe(&swapped, &meta, &config) {
        Ok(_) => unreachable!("the swapped flavor must not anchor"),
        Err(err) => err,
    };
    assert_eq!(err.context.code, "probe.no-demuxer");
}

/// THE crafted PCM session through the REAL CliHost open lane: open
/// accepts inside a session, the state settles Playing, `advance`
/// runs the whole media to its end, the consumer's audio counters
/// prove decode (frames accepted > 0, nothing refused), the position
/// moved (the audio-master sample counter), and `media.get-info`
/// answers the probe's `au` container id with the PCM track's
/// geometry.
#[test]
fn fx15_a02_crafted_pcm_session_opens_decodes_and_ends() {
    let dir = TempDir::new();
    let crafted = dir.write("crafted.au", &crafted_pcm_au());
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
        other => unreachable!("the crafted AU open must accept: {other:?}"),
    }
    host.settle();
    assert_eq!(host.state(), PlaybackState::Playing, "settled and playing");

    // The info's container is the probe id, the track row carries
    // the demuxer's descriptor and the harvested geometry.
    match dispatch(&mut host, Command::MediaGetInfo) {
        Ok(CommandOutcome::Completed(CommandResult::MediaInfo { info })) => {
            assert_eq!(info.container.as_deref(), Some("au"));
            assert_eq!(info.tracks.len(), 1);
            assert_eq!(
                info.tracks[0].codec.description.as_deref(),
                Some("pcm_s16be"),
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
    // One 800-frame packet: one decoded audio frame.
    assert!(
        accepted >= 1,
        "the packet decoded (frames accepted: {accepted})"
    );
    assert_eq!(refused, 0, "nothing refused");
    assert_eq!(stale, 0, "nothing dropped stale");
}

/// THE machine-mode NDJSON chain through the real binary (the
/// FX4-A02/FX5-A03/FX10-A03/FX14-A01 precedent): `session.open` on
/// the crafted AU answers accepted with a live session, and
/// `media.get-info` answers the wire's `container:"au"` with the
/// demuxer's own track descriptor and geometry — no
/// `unsupported-for-host` anywhere.
#[test]
fn fx15_a02_machine_mode_opens_au_and_names_the_container() {
    let dir = TempDir::new();
    let crafted = dir
        .write("machine-mode.au", &crafted_pcm_au())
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
        response.contains("\"container\":\"au\""),
        "the probe's format id on the wire: {response}"
    );
    assert!(
        response.contains("\"description\":\"pcm_s16be\""),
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
/// row shape, the WAV/AIFF audio-only pattern): the crafted PCM
/// media accepts, plays to its end (the `end-of-media` event and the
/// exact 0.100000s extent AU declares), `--no-audio` is the typed
/// empty-session refusal naming the container, `--no-video` is the
/// no-op survivor (audio-only family), `--start-time 50ms` lands at
/// exactly half the media.
#[test]
fn fx15_a02_binary_open_lanes_accept_and_refuse_honestly() {
    let dir = TempDir::new();
    let path = dir
        .write("binary-lane.au", &crafted_pcm_au())
        .display()
        .to_string();
    let (out, err, code) = run(&["open", &path], "advance 512\ntime\nquit\n");
    assert_eq!(code, 0, "lane au must exit clean:\nstdout:\n{out}");
    assert!(out.contains("ok: accepted session=1"), "{out}");
    assert!(err.is_empty(), "lane au stderr:\n{err}");
    assert!(out.contains("event: end-of-media"), "{out}");
    assert!(out.contains("ok: time "), "{out}");
    assert!(
        out.contains("ok: time 0.100000s (100.0%)"),
        "the exact declared extent: {out}"
    );

    // `--no-audio` empties the session: the typed exit-65 refusal
    // naming the container (the wav/aiff rows' measured shape).
    let (out, err, code) = run(&["open", &path, "--no-audio"], "quit\n");
    assert_eq!(
        code, 65,
        "lane au --no-audio:\nstdout:\n{out}\nstderr:\n{err}"
    );
    assert!(err.contains("[control.unsupported]"), "{err}");
    assert!(err.contains("session.no-decodable-track"), "{err}");
    assert!(
        err.contains("container `au` tracks: (none reported)"),
        "the refusal names the probe's container id: {err}"
    );
    assert!(!out.contains("ok: accepted"), "{out}");

    // `--no-video` is a no-op (there is no video limb to drop).
    let (out, _err, code) = run(&["open", &path, "--no-video"], "quit\n");
    assert_eq!(code, 0, "lane au --no-video:\n{out}");
    assert!(out.contains("ok: accepted session=1"), "{out}");

    // `--start-time 50ms` lands at exactly half the 0.100 s media.
    let (out, err, code) = run(&["open", &path, "--start-time", "50ms"], "time\nquit\n");
    assert_eq!(
        code, 0,
        "lane au --start-time:\nstdout:\n{out}\nstderr:\n{err}"
    );
    assert!(out.contains("ok: accepted session=1"), "{out}");
    assert!(out.contains("ok: time 0.050000s (50.0%)"), "{out}");
}

/// THE demux-stage refusal through the real binary: a crafted mu-law
/// AU — the family's most common in-the-wild encoding — probes `au`
/// (magic intact) and the container host's `start()` pre-pass
/// refuses typed (`demux.au.unsupported-encoding`, exit 65): the
/// honest no, never a guessed decode lane. The truncated-head twin
/// answers `demux.au.truncated` the same way.
#[test]
fn fx15_a02_refused_streams_refuse_typed_through_the_binary() {
    let dir = TempDir::new();
    let mulaw = dir
        .write("mulaw.au", &crafted_mulaw_au())
        .display()
        .to_string();
    let (out, err, code) = run(&["open", &mulaw], "quit\n");
    assert_eq!(
        code, 65,
        "the mu-law refusal is exit 65:\nstdout:\n{out}\nstderr:\n{err}"
    );
    assert!(err.contains("error: [demux."), "{err}");
    assert!(err.contains("demux.au.unsupported-encoding"), "{err}");
    assert!(!out.contains("ok: accepted"), "{out}");

    // A magic-intact AU cut inside the fixed header: the typed
    // truncation code (the probe still names au; the demuxer owns
    // the refusal).
    let truncated: Vec<u8> = (*crafted_pcm_au())[..20].to_vec();
    let cut = dir.write("truncated.au", &truncated).display().to_string();
    let (out, err, code) = run(&["open", &cut], "quit\n");
    assert_eq!(
        code, 65,
        "the truncated head refusal is exit 65:\nstdout:\n{out}\nstderr:\n{err}"
    );
    assert!(err.contains("error: [demux."), "{err}");
    assert!(err.contains("demux.au.truncated"), "{err}");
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
