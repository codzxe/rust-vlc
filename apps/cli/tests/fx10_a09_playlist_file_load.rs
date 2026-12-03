//! FX10-A09 — the playlist FILE loader's binary-level oracle (the
//! FX4-A02 / FX5-A03 / FX9-A01 machine-mode precedent): the real
//! `lumen` binary's `--control-stdio` mode drives the loader through
//! the wave's host lane — FX10-A03's `playlist.load` handler and the
//! open lane's playlist-first branch call
//! `lumen_cli::playlist_files::load_playlist_file` (the two rows'
//! interlock). Pre-wave, `playlist.load` answered the dispatch
//! catch-all's `[control.unsupported-for-host]` "playlist model is a
//! Phase-4 card" refusal, and `lumen open playlist.m3u` died in the
//! media probe (text answers no-demuxer — the queue could never
//! populate from a file). Post-wave, the crafted `.m3u` populates the
//! queue through the open lane and `playlist.load` answers the
//! loader's own typed truths on the wire.
//!
//! (The loader's direct unit tests live in the module's own
//! `#[cfg(test)]` block — `load_playlist_file` is `pub(crate)`,
//! invisible to an integration test crate; the binary is the only
//! outside-in door.)

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command as StdCommand, Stdio};

use testkit::Must;

/// The stereo PCM fixture (the fx9 machine-mode suites' media — the
/// generated `xtask fixtures` corpus, `wav_pcm_s16le_44k1_st.wav`).
fn wav_path() -> String {
    format!(
        "{}/../../tests/fixtures/generated/valid/wav_pcm_s16le_44k1_st.wav",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// A temp dir that removes itself (the fx9 suite's convention).
struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> TempDir {
        let dir = std::env::temp_dir()
            .join(format!("lumen-fx10-a09-{tag}-{}", std::process::id())); // lumen-allow-literal: cfg(test) scratch filename — test-only, never a shipped surface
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

/// Count the `"ids": […]` rows in one `playlist-items` response — the
/// ids' VALUES are the queue model's own (this suite never pins
/// numbering); only the count is the loader's arrival truth.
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

/// Run the real binary's machine mode over one NDJSON script
/// (the fx9 machine-mode harness shape).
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

/// THE A03 interlock's end-to-end oracle (asserted in A03's suite
/// too): `lumen open playlist.m3u` — the audit's exact dying path —
/// now opens the crafted two-item playlist (class-A accept), and the
/// queue's population is read back on the wire through `playlist.load`
/// answering the loader's `playlist-items` with both ids. The
/// pre-wave shape (`unsupported-for-host`, "the playlist model is a
/// Phase-4 card") must be gone from the transcript.
#[test]
fn fx10_a09_machine_mode_open_loads_the_crafted_m3u_into_the_queue() {
    let dir = TempDir::new("machine-open");
    // The crafted 2-item M3U: both entries the generated WAV fixture
    // (the fx9 machine-mode media), the first one titled — title
    // harvesting rides the same wire.
    let playlist = dir.write(
        "queue.m3u",
        format!(
            "#EXTM3U\n#EXTINF:120,Track One\n{wav}\n{wav}\n",
            wav = wav_path(),
        )
        .as_bytes(),
    );
    let path = playlist.display().to_string();
    let script = format!(
        "{{\"requestId\": 1, \"cmd\": \"session.open\", \"args\": {{\"source\": {{\"kind\": \"file\", \"path\": \"{path}\"}}}}}}\n\
         {{\"requestId\": 2, \"cmd\": \"playlist.load\", \"args\": {{\"path\": \"{path}\", \"append\": false}}}}\n",
        path = path,
    );
    let (out, err, code) = run_machine_mode(&script);
    assert_eq!(code, 0, "stdout:\n{out}\nstderr:\n{err}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines.len(),
        2,
        "one NDJSON response per request:\n{out}{err}"
    );
    // The open of the .m3u is accepted (class A; the machine mode
    // never settles) — the playlist-first branch, not the media
    // probe's text-file death the audit recorded.
    assert!(lines[0].contains("\"requestId\":1"), "{}", lines[0]);
    assert!(lines[0].contains("\"accepted\""), "{}", lines[0]);
    // The load completes with the loader's arrival truth: the two
    // enqueued item ids on the wire (values are the queue model's).
    assert!(lines[1].contains("\"requestId\":2"), "{}", lines[1]);
    assert!(
        lines[1].contains("\"kind\":\"playlist-items\""),
        "{}",
        lines[1]
    );
    assert!(lines[1].contains("\"ids\":["), "{}", lines[1]);
    assert_eq!(
        count_ids(lines[1]),
        2,
        "two items from the crafted two-entry m3u:\n{out}{err}"
    );
    for line in lines {
        assert!(
            !line.contains("unsupported-for-host"),
            "the pre-wave unserved refusal must be gone: {line}"
        );
    }
}

/// The typed answers on the wire, through the same real binary: a
/// `.txt` answers the loader's fallback signal (`probe`/`unsupported`,
/// the classification in details — the shape FX10-A03's open lane
/// treats as "continue down the media path", surfaced honestly by an
/// EXPLICIT load request), and a truncated XSPF answers the crate's
/// own parse failure mapped typed (`probe`/`corrupt`).
#[test]
fn fx10_a09_machine_mode_playlist_load_answers_the_typed_refusals() {
    let dir = TempDir::new("machine-refusals");
    let prose = dir.write("notes.txt", b"just some prose\nnot a playlist\n");
    // An XSPF truncated mid-character: the dangling UTF-8 lead byte
    // fails the playlists crate's own parser (InvalidUtf8).
    let mut xspf: Vec<u8> = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<playlist version=\"1\">\n",
        "  <trackList>\n",
        "    <track><location>file:///x.wav</location><title>Ti",
    )
    .as_bytes()
    .to_vec();
    xspf.push(0xE4);
    let truncated = dir.write("truncated.xspf", &xspf);
    let script = format!(
        "{{\"requestId\": 1, \"cmd\": \"playlist.load\", \"args\": {{\"path\": \"{txt}\", \"append\": false}}}}\n\
         {{\"requestId\": 2, \"cmd\": \"playlist.load\", \"args\": {{\"path\": \"{xspf}\", \"append\": false}}}}\n",
        txt = prose.display().to_string(),
        xspf = truncated.display().to_string(),
    );
    let (out, err, code) = run_machine_mode(&script);
    assert_eq!(code, 0, "stdout:\n{out}\nstderr:\n{err}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines.len(),
        2,
        "one NDJSON response per request:\n{out}{err}"
    );
    // The .txt: the not-a-playlist signal, typed on the wire.
    assert!(lines[0].contains("\"requestId\":1"), "{}", lines[0]);
    assert!(lines[0].contains("\"error\""), "{}", lines[0]);
    assert!(lines[0].contains("\"stage\":\"probe\""), "{}", lines[0]);
    assert!(
        lines[0].contains("\"code\":\"unsupported\""),
        "{}",
        lines[0]
    );
    assert!(lines[0].contains("not a playlist"), "{}", lines[0]);
    assert!(
        lines[0].contains("\"classification\":\"not-a-playlist\""),
        "{}",
        lines[0]
    );
    // The truncated XSPF: the crate parse failure, typed.
    assert!(lines[1].contains("\"requestId\":2"), "{}", lines[1]);
    assert!(lines[1].contains("\"error\""), "{}", lines[1]);
    assert!(lines[1].contains("\"stage\":\"probe\""), "{}", lines[1]);
    assert!(lines[1].contains("\"code\":\"corrupt\""), "{}", lines[1]);
    assert!(lines[1].contains("playlist parse failed"), "{}", lines[1]);
    assert!(lines[1].contains("not valid UTF-8"), "{}", lines[1]);
    for line in lines {
        assert!(
            !line.contains("unsupported-for-host"),
            "the pre-wave unserved refusal must be gone: {line}"
        );
    }
}
