//! FX15-A01 — the raw-FLAC ES lane's regression suite (row 009
//! `container-flac-native`, the retired `open_flac` refusal's landing
//! card): the demux crate's re-landed native-FLAC demuxer
//! (`crates/demux/src/es/flac.rs`) driven through the REAL shipped
//! consumer lane. This suite pins the end-to-end truth on the codecs
//! crate's committed ffmpeg-authored fixtures (the always-on coverage
//! — the bytes and their recorded reference live in
//! `crates/codecs/tests/data/flac_bitexact_reference.txt`):
//!
//! * the REAL [`CliHost`] open lane (the `lumen_dispatch` entry the
//!   machine mode and the desktop shells drive): `flac_s16_stereo_
//!   44100.flac` opens, settles Playing, `media.get-info` answers the
//!   probe's `flac` container id with the demuxer's track descriptor,
//!   the STREAMINFO geometry (2 ch, 44.1 kHz) and the DECLARED extent
//!   (22 050 samples = 0.5 s — the one ES lane that states its
//!   duration at open), the run decodes every packet through the
//!   wired `flac` decode arm (claxon — the provider seeds the
//!   harvested 34-byte STREAMINFO blob, the retired refusal's own
//!   landing contract), plays to its end and the consumer's audio
//!   counters prove the decode (5 frames accepted, nothing refused);
//! * the real binary twice: the `--control-stdio` NDJSON chain
//!   (open → media.get-info → the wire's `container:"flac"` + the
//!   geometry + the known duration) and the `lumen open`
//!   session-script lanes (accept / play to the end / the typed
//!   `--no-audio` empty-session refusal naming the container / the
//!   `--no-video` survivor).
//!
//! The demux-side framing truth (packet boundaries, pts at the
//! sample clock, the dead-zone regression — the previous session's
//! walk dropped frames at the declared max-frame bound on the very
//! fixtures used here) lives in `crates/demux/tests/
//! fx15_a01_flac_es_demux.rs`; the lane's open-path facts (probe →
//! container host → harvest) in `apps/cli/src/containers/es.rs`'s own
//! test module.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command as StdCommand, Stdio};

use commands::envelope::RequestId;
use commands::{Command, CommandOutcome, CommandResult, PlaybackState, WireRequest};
use lumen_cli::dispatch::lumen_dispatch;
use lumen_cli::host::CliHost;
use testkit::Must;

/// The committed codec-crate fixture home (the adts/es container
/// convention — real ffmpeg-authored bytes, the corpus-independent
/// lane).
fn codec_fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/codecs/tests/fixtures")
        .join(name)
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

/// THE committed-fixture session through the REAL CliHost open lane:
/// open accepts inside a session, the state settles Playing, the
/// `media.get-info` answers the probe's `flac` container id with the
/// demuxer's descriptor + the STREAMINFO geometry + the declared
/// extent (0.5 s — the duration this family can honestly state at
/// open), the whole media plays out to its end, and the consumer's
/// audio counters prove the decode through the wired claxon arm
/// (every one of the 5 frames accepted, nothing refused, nothing
/// dropped stale).
#[test]
fn fx15_a01_flac_session_opens_decodes_and_ends() {
    let mut host = CliHost::new();
    match dispatch(
        &mut host,
        Command::SessionOpen {
            source: commands::catalog::types::SourceSpec::File {
                path: codec_fixture("flac_s16_stereo_44100.flac"),
            },
            options: Default::default(),
        },
    ) {
        Ok(CommandOutcome::Accepted { session, .. }) => {
            assert!(session.is_some(), "the open answered inside a session");
        }
        other => unreachable!("the committed FLAC fixture must open: {other:?}"),
    }
    host.settle();
    assert_eq!(host.state(), PlaybackState::Playing, "settled and playing");

    match dispatch(&mut host, Command::MediaGetInfo) {
        Ok(CommandOutcome::Completed(CommandResult::MediaInfo { info })) => {
            assert_eq!(info.container.as_deref(), Some("flac"));
            assert_eq!(info.tracks.len(), 1);
            assert_eq!(
                info.tracks[0].codec.description.as_deref(),
                Some("flac"),
                "the demuxer's own descriptor"
            );
            assert!(
                matches!(
                    &info.duration,
                    commands::catalog::types::Duration::Known { time } if time.0 == 500_000
                ),
                "the declared 22 050-sample extent at 44.1 kHz = 0.5 s"
            );
            let audio = match info.tracks[0].audio.as_ref() {
                Some(audio) => audio,
                None => unreachable!("the FLAC track carries its geometry"),
            };
            assert_eq!(audio.channels, 2);
            assert_eq!(audio.sample_rate, Some(44_100));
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
        accepted >= 5,
        "the five frames decoded (frames accepted: {accepted})"
    );
    assert_eq!(refused, 0, "nothing refused");
    assert_eq!(stale, 0, "nothing dropped stale");
}

/// THE machine-mode NDJSON chain through the real binary (the
/// FX4-A02/FX5-A03/FX14-A01 precedent): `session.open` on the
/// committed FLAC fixture answers accepted with a live session, and
/// `media.get-info` answers the wire's `container:"flac"` with the
/// demuxer's own track descriptor, the harvested geometry and the
/// known duration — no `unsupported-for-host` anywhere.
#[test]
fn fx15_a01_machine_mode_opens_flac_and_names_the_container() {
    let path = codec_fixture("flac_s16_stereo_44100.flac")
        .display()
        .to_string();
    let script = format!(
        concat!(
            "{{\"requestId\": 1, \"cmd\": \"session.open\", \"args\": {{\"source\": {{\"kind\": \"file\", \"path\": \"{path}\"}}}}}}\n",
            "{{\"requestId\": 2, \"cmd\": \"media.get-info\"}}\n"
        ),
        path = path,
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
        response.contains("\"container\":\"flac\""),
        "the probe's format id on the wire: {response}"
    );
    assert!(
        response.contains("\"description\":\"flac\""),
        "the demuxer's own descriptor: {response}"
    );
    assert!(
        response.contains("\"channels\":2") && response.contains("\"sampleRate\":44100"),
        "the harvested STREAMINFO geometry: {response}"
    );
    assert!(
        response.contains("\"kind\":\"known\"") && response.contains("\"time\":500000"),
        "the declared 0.5 s extent: {response}"
    );
    assert!(!err.contains("unsupported-for-host"), "{err}");
    for line in lines {
        assert!(!line.contains("unsupported-for-host"), "{line}");
    }
}

/// THE `lumen open` session-script lanes (the container-conformance
/// row shape, the wav/asf audio-only pattern): the committed FLAC
/// fixture accepts, plays to its end (the `end-of-media` event), the
/// `--no-audio` flag is the typed exit-65 empty-session refusal
/// naming the container, `--no-video` is the no-op survivor
/// (audio-only family).
#[test]
fn fx15_a01_binary_open_lanes_accept_and_refuse_honestly() {
    let path = codec_fixture("flac_s16_stereo_44100.flac")
        .display()
        .to_string();
    let (out, err, code) = run(&["open", &path], "advance 512\ntime\nquit\n");
    assert_eq!(code, 0, "lane flac must exit clean:\nstdout:\n{out}");
    assert!(out.contains("ok: accepted session=1"), "{out}");
    assert!(err.is_empty(), "lane flac stderr:\n{err}");
    assert!(out.contains("event: end-of-media"), "{out}");
    assert!(out.contains("ok: time "), "{out}");

    // `--no-audio` empties the session: the typed exit-65 refusal
    // naming the container (the wav row's measured shape).
    let (out, err, code) = run(&["open", &path, "--no-audio"], "quit\n");
    assert_eq!(
        code, 65,
        "lane flac --no-audio:\nstdout:\n{out}\nstderr:\n{err}"
    );
    assert!(err.contains("[control.unsupported]"), "{err}");
    assert!(err.contains("session.no-decodable-track"), "{err}");
    assert!(
        err.contains("container `flac` tracks: (none reported)"),
        "the refusal names the probe's container id: {err}"
    );
    assert!(!out.contains("ok: accepted"), "{out}");

    // `--no-video` is a no-op (there is no video limb to drop).
    let (out, _err, code) = run(&["open", &path, "--no-video"], "quit\n");
    assert_eq!(code, 0, "lane flac --no-video:\n{out}");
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
