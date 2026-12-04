//! FX14-A05 — the network playlist lane's oracle (rows 100/101
//! `network-auth`/`network-remote-playlists`, UNREACHABLE → the
//! consumer lane; row 099's fetch-retry half consumed): the real
//! `lumen` binary's `--control-stdio` machine mode drives the shipped
//! lane end to end over the streaming crate's test oracle — the
//! mockhttp server, a REAL HTTP/1.1 socket on an ephemeral loopback
//! port (`crates/streaming/src/mockhttp.rs` — the streaming crate's
//! own suites' pattern, re-used from `apps/cli`'s dependency on the
//! streaming crate). Pre-wave, `playlist.load http://…/list.m3u`
//! answered the FILE lane's unreadable-file refusal (`File::open` on
//! a URL string); post-wave the composition serves: the ureq client
//! → the challenge-first `AuthFetch` → the bounded `RetryFetch`
//! fetching the body, the loader's remote body door parsing it (the
//! four format arms), the queue gaining the URL-resolved entries —
//! read back on the wire through `playlist.save` (the fx14_a02
//! read-back pattern).
//!
//! The in-process halves drive the lane's own composed door
//! (`load_remote_playlist_over`) with the same test oracle: the
//! auth-challenge answers (Basic + Digest from the credential store
//! — the request log proves the probe-then-retry wire shape), the
//! bounded retry ladder (scripted 503 weather over a `FakeClock` —
//! the backoff advances virtual time instantly and the sleeps record
//! the schedule), and the typed refusals (an always-failing server,
//! a parse-failure body).

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command as StdCommand, Stdio};
use std::sync::Arc;

use commands::catalog::types::SourceSpec;
use commands::{ErrorCode, Stage};
use lumen_cli::net_playlist::load_remote_playlist_over;
use streaming::auth::{CredentialStore, Credentials, InMemoryCredentialStore};
use streaming::clock::{FakeClock, WallClock};
use streaming::fetch::Url;
use streaming::mockhttp::{MockAuth, MockConfig, MockServer, ScriptedStatus};
use streaming::reconnect::RetryPolicy;
use testkit::Must;

/// The stereo PCM fixture (the fx9/fx10 machine-mode suites' media —
/// the generated `xtask fixtures` corpus, `wav_pcm_s16le_44k1_st.wav`),
/// served over the wire as the remote playlist's first item.
fn wav_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/generated/valid/wav_pcm_s16le_44k1_st.wav")
}

/// A temp dir that removes itself (the fx9/fx14 suite convention).
struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("lumen-fx14-a05-{tag}-{}", std::process::id())); // lumen-allow-literal: cfg(test) scratch filename — test-only, never a shipped surface
        std::fs::create_dir_all(&dir).must();
        TempDir(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Run the real binary's machine mode over one NDJSON script (the
/// fx9/fx14 machine-mode harness shape).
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

/// The lane door's tiny test policy (the assignment's "set tiny
/// backoff"): three retries under a 5 ms → 10 ms ladder over the
/// `FakeClock` — virtual time advances instantly, the sleeps record
/// the bounded schedule.
fn tiny_policy() -> RetryPolicy {
    RetryPolicy {
        max_retries: 3,
        initial_ms: 5,
        max_ms: 10,
    }
}

/// THE happy-path oracle (the assignment's first bullet): the real
/// binary serves `playlist.load http://127.0.0.1:PORT/list.m3u` — the
/// PRODUCTION composition (the ureq client, no store) over the
/// mockhttp server's real loopback socket. The crafted m3u carries a
/// RELATIVE entry (the resolution half), an absolute http entry and a
/// `file://` entry; the answer is `playlist-items` (Completed), and
/// `playlist.save` reads the queue's CONTENT back on the wire: the
/// resolved absolute URL (joined against the playlist's own URL), the
/// verbatim http and `file://` rows, the `#EXTINF` titles verbatim.
/// The pre-wave shape — the file lane's "cannot read the playlist
/// file" io refusal for a URL argument — must be gone.
#[test]
fn fx14_a05_machine_mode_playlist_load_serves_the_remote_m3u() {
    let body = concat!(
        "#EXTM3U\n",
        "#EXTINF:120,Alpha One\n",
        "track.wav\n",
        "#EXTINF:-1,Live Two\n",
        "http://127.0.0.1/live\n",
        "file:///abs/two.flac\n",
    );
    let server = MockServer::spawn(MockConfig {
        routes: vec![("/list.m3u".to_string(), body.as_bytes().to_vec())],
        ..MockConfig::default()
    })
    .must();
    let url = server.url("/list.m3u");
    let dir = TempDir::new("machine-load");
    let out = dir.0.join("queue.m3u8").display().to_string();
    let script = format!(
        "{{\"requestId\": 1, \"cmd\": \"playlist.load\", \"args\": {{\"path\": \"{url}\", \"append\": false}}}}\n\
         {{\"requestId\": 2, \"cmd\": \"playlist.save\", \"args\": {{\"path\": \"{out}\"}}}}\n",
        url = url,
        out = out,
    );
    let (stdout, stderr, code) = run_machine_mode(&script);
    assert_eq!(code, 0, "stdout:\n{stdout}\nstderr:\n{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        2,
        "one NDJSON response per request:\n{stdout}{stderr}"
    );
    // The load COMPLETES (class S) with the loader's arrival truth:
    // the three item ids on the wire.
    assert!(lines[0].contains("\"requestId\":1"), "{}", lines[0]);
    assert!(
        !lines[0].contains("\"error\""),
        "the remote load must answer, not refuse:\n{stdout}{stderr}"
    );
    assert!(
        lines[0].contains("\"kind\":\"playlist-items\""),
        "{}",
        lines[0]
    );
    assert_eq!(
        count_ids(lines[0]),
        3,
        "one queue item per entry:\n{stdout}{stderr}"
    );
    // The save completes — the queue's content below.
    assert!(lines[1].contains("\"requestId\":2"), "{}", lines[1]);
    assert!(!lines[1].contains("\"error\""), "{}", lines[1]);
    // The pre-wave refusal shape is gone from the whole transcript.
    for line in lines {
        assert!(
            !line.contains("cannot read the playlist file"),
            "the retired io refusal must be gone: {line}"
        );
    }
    // The queue's content, read back through the save: the resolved
    // absolute URL (the RELATIVE entry joined against the playlist's
    // own URL — the resolution half), the verbatim http row, the
    // `file://` row, in order.
    let saved = std::fs::read_to_string(dir.0.join("queue.m3u8")).must();
    let resolved = server.url("/track.wav");
    let locations: Vec<&str> = saved
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect();
    assert_eq!(
        locations,
        vec![
            resolved.as_str(),
            "http://127.0.0.1/live", // lumen-allow-literal: test-double URL data under test — never a shipped endpoint
            "file:///abs/two.flac", // lumen-allow-literal: test-double URL data under test — never a shipped endpoint
        ],
        "the RESOLVED queue rows:\n{saved}"
    );
    let extinf: Vec<&str> = saved
        .lines()
        .filter(|line| line.starts_with("#EXTINF:"))
        .collect();
    assert_eq!(
        extinf,
        vec![
            "#EXTINF:-1,Alpha One",
            "#EXTINF:-1,Live Two",
            // The title-less third entry keeps its own `-1` duration
            // marker row (the write lane's round-trip fidelity — the
            // duration survives verbatim without a title).
            "#EXTINF:-1"
        ],
        "the titles ride verbatim:\n{saved}"
    );
}

/// THE open-lane oracle: `lumen open http://…/list.m3u` — the URL
/// branch of the open lane's playlist-first try — populates the queue
/// through the network lane and OPENS the first item over the ranged
/// http media open (the wav fixture served at the RESOLVED url): the
/// open is accepted (class A), the queue reads back one row — the
/// resolved URL — and `media.get-info` answers the ITEM's source (the
/// remote wav), never the playlist URL.
#[test]
fn fx14_a05_machine_mode_open_loads_the_remote_playlist_and_plays_item_one() {
    let wav = std::fs::read(wav_path()).must();
    let body = "#EXTM3U\n#EXTINF:120,Served One\ntrack.wav\n";
    let server = MockServer::spawn(MockConfig {
        routes: vec![
            ("/list.m3u".to_string(), body.as_bytes().to_vec()),
            ("/track.wav".to_string(), wav),
        ],
        ..MockConfig::default()
    })
    .must();
    let url = server.url("/list.m3u");
    let dir = TempDir::new("machine-open");
    let out = dir.0.join("queue.m3u8").display().to_string();
    let script = format!(
        "{{\"requestId\": 1, \"cmd\": \"session.open\", \"args\": {{\"source\": {{\"kind\": \"url\", \"url\": \"{url}\"}}}}}}\n\
         {{\"requestId\": 2, \"cmd\": \"media.get-info\"}}\n\
         {{\"requestId\": 3, \"cmd\": \"playlist.load\", \"args\": {{\"path\": \"{url}\", \"append\": false}}}}\n\
         {{\"requestId\": 4, \"cmd\": \"playlist.save\", \"args\": {{\"path\": \"{out}\"}}}}\n",
        url = url,
        out = out,
    );
    let (stdout, stderr, code) = run_machine_mode(&script);
    assert_eq!(code, 0, "stdout:\n{stdout}\nstderr:\n{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        4,
        "one NDJSON response per request:\n{stdout}{stderr}"
    );
    // The open of the remote playlist is ACCEPTED (class A): the
    // playlist-first URL branch populated the queue and opened the
    // first item (the remote wav through the ranged http open).
    assert!(lines[0].contains("\"requestId\":1"), "{}", lines[0]);
    assert!(lines[0].contains("\"accepted\""), "{}", lines[0]);
    assert!(lines[0].contains("\"session\":1"), "{}", lines[0]);
    // The playing media is the ITEM's source — the resolved remote
    // wav, never the playlist URL — and the container is the wav's.
    let wav_url = server.url("/track.wav");
    assert!(lines[1].contains("\"requestId\":2"), "{}", lines[1]);
    assert!(lines[1].contains("\"kind\":\"media-info\""), "{}", lines[1]);
    assert!(
        lines[1].contains("\"kind\":\"url\"") && lines[1].contains(&wav_url),
        "media.get-info answers the ITEM's source (the remote wav):\n{}",
        lines[1]
    );
    assert!(
        lines[1].contains("\"container\":\"wav\""),
        "the wav container on the wire:\n{}",
        lines[1]
    );
    // The load answers the one item id.
    assert!(lines[2].contains("\"requestId\":3"), "{}", lines[2]);
    assert_eq!(count_ids(lines[2]), 1, "one queue item:\n{stdout}{stderr}");
    // The queue's content read back: the resolved URL.
    let saved = std::fs::read_to_string(dir.0.join("queue.m3u8")).must();
    let locations: Vec<&str> = saved
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect();
    assert_eq!(
        locations,
        vec![wav_url.as_str()],
        "the resolved row:\n{saved}"
    );
}

/// THE always-fails oracle over the PRODUCTION composition (the real
/// ureq client): a server answering 500 on every request exhausts the
/// lane's bounded retry ladder and answers the TYPED network refusal
/// — `input`/`network` with the streaming vocabulary's dotted code —
/// never a panic, never a hang (the lane's tight document posture:
/// three retries under a 50 → 100 → 200 ms jitter ladder, the run
/// completes bounded).
#[test]
fn fx14_a05_machine_mode_unreachable_playlist_answers_typed_never_hangs() {
    let server = MockServer::spawn(MockConfig {
        force_status: Some(500),
        routes: vec![("/list.m3u".to_string(), b"#EXTM3U\n".to_vec())],
        ..MockConfig::default()
    })
    .must();
    let url = server.url("/list.m3u");
    let script = format!(
        "{{\"requestId\": 1, \"cmd\": \"playlist.load\", \"args\": {{\"path\": \"{url}\", \"append\": false}}}}\n",
        url = url,
    );
    let (stdout, stderr, code) = run_machine_mode(&script);
    assert_eq!(code, 0, "stdout:\n{stdout}\nstderr:\n{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        1,
        "one NDJSON response, bounded — never a hang:\n{stdout}{stderr}"
    );
    assert!(lines[0].contains("\"requestId\":1"), "{}", lines[0]);
    assert!(lines[0].contains("\"error\""), "{}", lines[0]);
    assert!(lines[0].contains("\"stage\":\"input\""), "{}", lines[0]);
    assert!(
        lines[0].contains("\"code\":\"network\""),
        "the typed network refusal:\n{}",
        lines[0]
    );
    assert!(
        lines[0].contains("cannot fetch the remote playlist"),
        "{}",
        lines[0]
    );
    assert!(
        lines[0].contains("\"code\":\"streaming.net.http-status\""),
        "the vocabulary's stable code in the detail row:\n{}",
        lines[0]
    );
    // The bounded budget was spent: the ladder's four fetches.
    assert_eq!(server.requests().len(), 4, "first attempt + 3 retries");
}

/// The routing's honest keep: a NON-http scheme (ftp) keeps the file
/// lane's behavior verbatim — the pre-wave unreadable-file refusal for
/// a URL-shaped path argument, unchanged by this lane.
#[test]
fn fx14_a05_machine_mode_non_http_scheme_keeps_the_existing_refusal() {
    let script = concat!(
        "{\"requestId\": 1, \"cmd\": \"playlist.load\", \"args\": {\"path\": \"ftp://media.local/list.m3u\", \"append\": false}}\n" // lumen-allow-literal: test-double URL data under test — never a shipped endpoint
    );
    let (stdout, stderr, code) = run_machine_mode(script);
    assert_eq!(code, 0, "stdout:\n{stdout}\nstderr:\n{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 1, "one NDJSON response:\n{stdout}{stderr}");
    assert!(lines[0].contains("\"error\""), "{}", lines[0]);
    assert!(lines[0].contains("\"stage\":\"input\""), "{}", lines[0]);
    assert!(
        lines[0].contains("\"code\":\"inaccessible\""),
        "the EXISTING typed refusal, kept:\n{}",
        lines[0]
    );
    assert!(
        lines[0].contains("cannot read the playlist file"),
        "{}",
        lines[0]
    );
}

/// The lane door over the mock socket: the crafted m3u's rows come
/// back RESOLVED — the relative entry against the playlist's URL, the
/// nested relative joined, the absolute verbatim — through the lane's
/// composed door (the same fetch orchestration, the mock transport).
#[test]
fn fx14_a05_lane_serves_the_crafted_m3u_over_the_mockhttp_socket() {
    let body = concat!(
        "#EXTM3U\n",
        "#EXTINF:120,Alpha One\n",
        "track.wav\n",
        "#EXTINF:-1,Live Two\n",
        "nested/inner.mp3\n",
        "http://127.0.0.1/live\n",
    );
    let server = MockServer::spawn(MockConfig {
        routes: vec![("/list.m3u".to_string(), body.as_bytes().to_vec())],
        ..MockConfig::default()
    })
    .must();
    let items = match load_remote_playlist_over(
        Arc::new(server.client()),
        None::<InMemoryCredentialStore>,
        Arc::new(FakeClock::new()),
        tiny_policy(),
        &server.url("/list.m3u"),
    ) {
        Ok(items) => items,
        Err(err) => unreachable!("{err}"),
    };
    assert_eq!(items.len(), 3, "one row per entry:\n{items:?}");
    assert_eq!(
        items[0].source,
        SourceSpec::Url {
            url: server.url("/track.wav")
        }
    );
    assert_eq!(items[0].title.as_deref(), Some("Alpha One"));
    assert_eq!(
        items[1].source,
        SourceSpec::Url {
            url: server.url("/nested/inner.mp3")
        }
    );
    assert_eq!(
        items[2].source,
        SourceSpec::Url {
            url: "http://127.0.0.1/live".to_string() // lumen-allow-literal: test-double URL data under test — never a shipped endpoint
        }
    );
}

/// THE auth oracle (the assignment's second bullet): the server
/// answers 401 + `WWW-Authenticate: Basic`, the credential STORE
/// feeds the answer — the challenge-first probe carried no
/// credentials, the authorized retry carries the exact Basic header
/// (the request log is the wire truth), and the queue gains the
/// resolved entries. `AuthFetch` consumed.
#[test]
fn fx14_a05_remote_auth_challenge_answers_basic_from_the_store() {
    let body = "#EXTM3U\n#EXTINF:120,Protected\ntrack.wav\n";
    let server = MockServer::spawn(MockConfig {
        auth: Some(MockAuth::basic("user", "pass", "Lumen Test")),
        routes: vec![("/list.m3u".to_string(), body.as_bytes().to_vec())],
        ..MockConfig::default()
    })
    .must();
    let store = InMemoryCredentialStore::new();
    store.put(
        &Url::parse(&server.url("/list.m3u")).must(),
        Credentials::new("user", "pass"),
    );
    let items = match load_remote_playlist_over(
        Arc::new(server.client()),
        Some(store),
        Arc::new(FakeClock::new()),
        tiny_policy(),
        &server.url("/list.m3u"),
    ) {
        Ok(items) => items,
        Err(err) => unreachable!("{err}"),
    };
    assert_eq!(items.len(), 1, "the protected playlist loads:\n{items:?}");
    assert_eq!(
        items[0].source,
        SourceSpec::Url {
            url: server.url("/track.wav")
        }
    );
    assert_eq!(items[0].title.as_deref(), Some("Protected"));
    // The wire: the probe (no credentials — the challenge-first
    // contract), then the authorized retry with the Basic header.
    let logged = server.requests();
    assert_eq!(logged.len(), 2, "challenge, then the retry");
    assert!(
        logged[0].header("authorization").is_none(),
        "credentials are withheld until challenged"
    );
    assert_eq!(
        logged[1].header("authorization"),
        // base64("user:pass") — RFC 4648 vector territory.
        Some("Basic dXNlcjpwYXNz")
    );
}

/// The auth oracle's Digest half: the server answers 401 + the RFC
/// 2617 §3.5 digest challenge, the store feeds the credential, and
/// the authorized retry carries the recomputed Digest answer (the
/// mock re-verifies it — a wrong computation cannot pass).
#[test]
fn fx14_a05_remote_auth_challenge_answers_digest_from_the_store() {
    const RFC2617_NONCE: &str = "dcd98b7102dd2f0e8b11d0f600bfb0c093";
    let body = "#EXTM3U\ntrack.wav\n";
    let server = MockServer::spawn(MockConfig {
        auth: Some(MockAuth::digest(
            "Mufasa",
            "Circle Of Life",
            "testrealm@host.com",
            RFC2617_NONCE,
        )),
        routes: vec![("/dir/list.m3u".to_string(), body.as_bytes().to_vec())],
        ..MockConfig::default()
    })
    .must();
    let store = InMemoryCredentialStore::new();
    store.put(
        &Url::parse(&server.url("/dir/list.m3u")).must(),
        Credentials::new("Mufasa", "Circle Of Life"),
    );
    let items = match load_remote_playlist_over(
        Arc::new(server.client()),
        Some(store),
        Arc::new(FakeClock::new()),
        tiny_policy(),
        &server.url("/dir/list.m3u"),
    ) {
        Ok(items) => items,
        Err(err) => unreachable!("{err}"),
    };
    assert_eq!(items.len(), 1, "the digest-protected playlist loads");
    let logged = server.requests();
    assert_eq!(logged.len(), 2, "challenge, then the retry");
    assert!(logged[0].header("authorization").is_none());
    let sent = logged[1].header("authorization").must();
    assert!(sent.starts_with("Digest "), "the retry is a Digest answer");
    assert!(sent.contains("username=\"Mufasa\""));
    assert!(sent.contains("realm=\"testrealm@host.com\""));
    assert!(sent.contains(&format!("nonce=\"{RFC2617_NONCE}\"")));
}

/// THE retry oracle (the assignment's third bullet): the server fails
/// twice (scripted 503 weather — retryable), then serves — the
/// bounded `RetryPolicy`/`BackoffSchedule` is consumed (the lane
/// retries under the tiny policy's full-jitter ladder; the FakeClock
/// records the sleeps, each under its ceiling; the server saw three
/// fetches).
#[test]
fn fx14_a05_transient_failures_retry_under_the_policy_then_succeed() {
    let body = "#EXTM3U\n#EXTINF:120,Recovered\ntrack.wav\n";
    let server = MockServer::spawn(MockConfig {
        routes: vec![("/list.m3u".to_string(), body.as_bytes().to_vec())],
        scripted_status: vec![("/list.m3u".to_string(), ScriptedStatus::new(vec![503, 503]))],
        ..MockConfig::default()
    })
    .must();
    let clock = Arc::new(FakeClock::new());
    let items = match load_remote_playlist_over(
        Arc::new(server.client()),
        None::<InMemoryCredentialStore>,
        Arc::clone(&clock) as Arc<dyn WallClock>,
        tiny_policy(),
        &server.url("/list.m3u"),
    ) {
        Ok(items) => items,
        Err(err) => unreachable!("{err}"),
    };
    assert_eq!(items.len(), 1, "the playlist loads after the weather");
    assert_eq!(items[0].title.as_deref(), Some("Recovered"));
    // The bounded ladder: two backoffs, each a full-jitter draw under
    // its own ceiling (5 ms for retry 1, 10 ms for retry 2 — a drawn
    // zero is not recorded by the fake clock, hence the bound form).
    let sleeps = clock.sleeps();
    assert!(
        sleeps.len() <= 2,
        "one backoff per retry, never more:\n{sleeps:?}"
    );
    assert!(
        sleeps.iter().all(|slept| *slept <= 10),
        "every backoff under the policy ceiling:\n{sleeps:?}"
    );
    // The server saw the three fetches: fail, fail, succeed.
    assert_eq!(server.requests().len(), 3);
}

/// The always-fails oracle (the lane door, deterministic): the typed
/// network refusal — `input`/`network` with the vocabulary's dotted
/// code — and the BOUNDED budget (the ladder's sleeps under their
/// ceilings, the first attempt + three retries on the wire) — never a
/// panic, never a hang.
#[test]
fn fx14_a05_always_failing_server_answers_the_typed_network_refusal() {
    let server = MockServer::spawn(MockConfig {
        force_status: Some(500),
        routes: vec![("/list.m3u".to_string(), b"#EXTM3U\n".to_vec())],
        ..MockConfig::default()
    })
    .must();
    let clock = Arc::new(FakeClock::new());
    match load_remote_playlist_over(
        Arc::new(server.client()),
        None::<InMemoryCredentialStore>,
        Arc::clone(&clock) as Arc<dyn WallClock>,
        tiny_policy(),
        &server.url("/list.m3u"),
    ) {
        Err(err) => {
            assert_eq!(err.stage, Stage::Input, "{err}");
            assert_eq!(err.code, ErrorCode::Network, "{err}");
            assert!(
                err.message.starts_with("cannot fetch the remote playlist"),
                "{err}"
            );
            assert_eq!(
                err.details.get("code").map(String::as_str),
                Some("streaming.net.http-status")
            );
            let sleeps = clock.sleeps();
            assert!(
                sleeps.len() <= 3,
                "the ladder is bounded — never a hang:\n{sleeps:?}"
            );
            assert!(
                sleeps.iter().all(|slept| *slept <= 10),
                "every backoff under the policy ceiling:\n{sleeps:?}"
            );
            assert_eq!(
                server.requests().len(),
                4,
                "first attempt + three retries — the budget spent"
            );
        }
        Ok(_) => unreachable!("an always-failing server must refuse"),
    }
}

/// The parse-failure oracle (the assignment's fourth bullet): a
/// fetched body that fails the crate's own parser answers the LOADER's
/// existing typed parse refusal — `probe`/`corrupt` with the
/// `format`/`kind` machine rows — through the full lane (the fetch,
/// the classification, the parse), not the transport's vocabulary.
#[test]
fn fx14_a05_remote_parse_failure_answers_the_loaders_typed_refusal() {
    // An m3u truncated mid-character: the dangling UTF-8 lead byte
    // fails the playlists crate's own parser (InvalidUtf8).
    let mut bytes: Vec<u8> = concat!("#EXTM3U\n#EXTINF:120,Ti").as_bytes().to_vec();
    bytes.push(0xE4);
    let server = MockServer::spawn(MockConfig {
        routes: vec![("/broken.m3u".to_string(), bytes)],
        ..MockConfig::default()
    })
    .must();
    match load_remote_playlist_over(
        Arc::new(server.client()),
        None::<InMemoryCredentialStore>,
        Arc::new(FakeClock::new()),
        tiny_policy(),
        &server.url("/broken.m3u"),
    ) {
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
        Ok(_) => unreachable!("an unparseable body must refuse"),
    }
}
