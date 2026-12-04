//! The network playlist lane (feature rows `network-auth` +
//! `network-remote-playlists` — REALITY-RESCORE §3's UNREACHABLE
//! ruling at :149, FX14-A05, a re-land of a lost session):
//! `playlist.load http://…/list.m3u` — and `lumen open` of an http(s)
//! URL that IS a playlist — fetches the body over the streaming
//! crate's REAL transport machinery and parses it with the loader's
//! own four format arms:
//!
//! 1. **the fetch** — the production composition is
//!    [`UreqClient`](streaming::client::UreqClient) (the hardened
//!    rustls transport, the `HttpFetch` port's real client) wrapped
//!    in [`AuthFetch`](streaming::auth::AuthFetch) (the challenge-
//!    first 401 answerer — Basic + Digest MD5; URL userinfo is the
//!    shipped credential carrier, the
//!    [`CredentialStore`](streaming::auth::CredentialStore) seam
//!    rides [`load_remote_playlist_over`]) wrapped in
//!    [`RetryFetch`](streaming::reconnect::RetryFetch) (bounded
//!    retries under the lane's document-fetch policy — the
//!    FETCH-RETRY half of row `network-reconnect-buffering`,
//!    consumed here). The wrapping order is the port's own rule
//!    (fetch.rs): `RetryFetch` AROUND `AuthFetch`, never inside — a
//!    401 challenge must surface to the auth layer, not the retry
//!    ladder.
//! 2. **the parse** — the fetched bytes + the URL go to
//!    [`crate::playlist_files::load_remote_playlist_body`]: the
//!    probe's extension + content agreement classifies, the four
//!    format arms (m3u/pls/xspf/cue) parse, and every location
//!    resolves against the playlist's URL through the crate's RFC
//!    3986 resolver — the relative-URI resolution half.
//!
//! The two host seams that route here (host.rs): `playlist.load`'s
//! path argument and the open lane's URL source — an http(s) spelling
//! hands the argument to this lane; EVERYTHING else keeps the file
//! lane's behavior verbatim (a `ftp://` load still answers the file
//! loader's unreadable-file refusal).
//!
//! # Honest delimits (the report and the matrix rows carry the same
//! set)
//!
//! * **Redirect bases**: the fetch rides the transport's own bounded
//!   redirect following (the ureq client's loop/cross-host gates, or
//!   the auth wrapper's manual walk when a challenge composes) —
//!   relative entry locations resolve against the URL THE USER
//!   SPELLED, not a post-redirect final URL
//!   (`crates/streaming/src/remote_playlist.rs`'s final-URL
//!   discipline is that in-crate door's own; matching it here is the
//!   recorded followup).
//! * **No keychain**: no settings key seeds a credential store in the
//!   shipped host — URL userinfo (`http://user:pass@host/list.m3u`)
//!   is the one shipped credential carrier; the store seam (the row's
//!   OS-keychain `[VERIFY]` half) composes through
//!   [`load_remote_playlist_over`] and is executed by the
//!   integration suite.
//! * **The fetch is whole-body bounded** (the port's 8 MiB response
//!   budget): this lane loads documents, never streams media — the
//!   ranged resource (the open lane) owns media; a remote MEDIA url
//!   answers the loader's not-a-playlist fallback signal and the
//!   open path proceeds.
//!
//! # Never
//!
//! Async runtimes (the host is sync by architecture — the port
//! itself is sync), panics, `unsafe`, unbounded bodies, a second HTTP
//! client.

use std::sync::Arc;

use commands::catalog::types::PlaylistEnqueueItem;
use commands::{CommandError, ErrorCode, Stage};
use streaming::auth::{AuthFetch, CredentialStore};
use streaming::client::UreqClient;
use streaming::clock::{SystemClock, WallClock};
use streaming::error::NetworkError;
use streaming::fetch::{HttpFetch, HttpRequest, HttpResponse, RedirectPolicy};
use streaming::reconnect::{RetryFetch, RetryPolicy};

use crate::playlist_files::load_remote_playlist_body;

/// The lane's retry budget: a playlist body is a small bounded
/// DOCUMENT (the port's 8 MiB response cap), not a mid-stream fetch —
/// three retries under a tight backoff (the full-jitter ladder 50 ms →
/// 100 ms → 200 ms; worst-case wall clock ≈ 350 ms) keeps the load
/// verb snappy where the default mid-stream posture (500 ms → 8 s)
/// belongs. The bounded backoff itself is row 099's fetch-retry half.
const RETRIES: u32 = 3;
const INITIAL_BACKOFF_MS: u64 = 50;
const MAX_BACKOFF_MS: u64 = 200;

/// The lane's document-fetch policy (the module docs' posture).
fn lane_policy() -> RetryPolicy {
    RetryPolicy {
        max_retries: RETRIES,
        initial_ms: INITIAL_BACKOFF_MS,
        max_ms: MAX_BACKOFF_MS,
    }
}

/// The http(s) URL text of a source argument, when the argument names
/// one — the ROUTING check both host seams apply (`playlist.load`'s
/// path argument and the open lane's URL source): an http/https
/// spelling routes to this lane; everything else (a bare path,
/// `file://`, `ftp://`, any other scheme) keeps the existing lane's
/// behavior verbatim.
pub fn http_url(text: &str) -> Option<&str> {
    let (scheme, _) = text.split_once("://")?;
    let shaped = !scheme.is_empty()
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.');
    let http = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    (shaped && http).then_some(text)
}

/// The production door (the host lanes' call): the real ureq client
/// under the challenge-first auth wrapper under the lane's bounded
/// retry policy over the system clock — the module docs' composition.
///
/// # Errors
/// The transport's typed failures (mapped through
/// [`network_refusal`]) and the loader's own parse refusals (the
/// remote body door's taxonomy).
pub fn load_remote_playlist(url: &str) -> Result<Vec<PlaylistEnqueueItem>, CommandError> {
    // The composition (the module docs' order): the port's real client,
    // the challenge-first wrapper, the bounded retry ladder.
    let auth = AuthFetch::new(UreqClient::new());
    let transport = RetryFetch::new_checked(Arc::new(auth), lane_policy(), SystemClock::shared())
        .map_err(|reason| policy_refusal(reason))?;
    load_over(&transport, url)
}

/// The outside-in door (the integration suite's composition): the
/// SAME fetch orchestration over an injected transport handle,
/// credential store, clock, and policy — the shipped lane code driven
/// through its own seams (mockhttp's client + FakeClock keep the
/// retry ladder and the challenge answer deterministic; the
/// production posture rides [`load_remote_playlist`]'s no-store
/// composition).
///
/// # Errors
/// [`RetryPolicy::validate`]'s verdict surfaced typed (a
/// mis-configured policy is a configuration bug, never a clamp), the
/// transport's typed failures, and the loader's own parse refusals.
pub fn load_remote_playlist_over<S: CredentialStore + 'static>(
    inner: Arc<dyn HttpFetch>,
    store: Option<S>,
    clock: Arc<dyn WallClock>,
    policy: RetryPolicy,
    url: &str,
) -> Result<Vec<PlaylistEnqueueItem>, CommandError> {
    // URL userinfo stays the request's own (the wrapper's first
    // credential source — it parses, strips, and uses it); the store,
    // when one is provided, is the fallback source behind it.
    let mut auth = AuthFetch::new(SharedFetch(inner));
    if let Some(store) = store {
        auth = auth.with_store(store);
    }
    let transport = RetryFetch::new_checked(Arc::new(auth), policy, clock)
        .map_err(|reason| policy_refusal(reason))?;
    load_over(&transport, url)
}

/// The lane's shared tail: fetch the document through the composed
/// transport, then hand the body bytes to the loader's remote door
/// (the parse half — the module docs' step 2).
fn load_over(
    transport: &dyn HttpFetch,
    url: &str,
) -> Result<Vec<PlaylistEnqueueItem>, CommandError> {
    let body = fetch_document(transport, url)?;
    load_remote_playlist_body(&body, url)
}

/// One bounded document fetch: GET `url` through `transport` with the
/// remote-playlist Accept header, the remote-playlist redirect budget,
/// and the port's default response limit. Redirect chains are
/// followed by the transport itself under the request's policy (the
/// ureq client's own loop/cross-host gates; the auth wrapper's manual
/// walk when a challenge composes) — this lane never re-walks them
/// (the module docs' redirect-base delimit).
fn fetch_document(transport: &dyn HttpFetch, url: &str) -> Result<Vec<u8>, CommandError> {
    // The port's own typed URL validation runs inside the transport
    // (the ureq client parses before connecting); the lane's
    // non-success belt below covers any transport that hands a
    // complete non-2xx response back as Ok.
    let request = HttpRequest::get(url)
        .with_redirects(RedirectPolicy {
            max_redirects: streaming::remote_playlist::MAX_PLAYLIST_REDIRECTS,
            ..RedirectPolicy::default()
        })
        .with_header("Accept", "audio/x-mpegurl, application/xspf+xml, */*")
        .map_err(|err| network_refusal(&err))?;
    let response = transport
        .fetch(request)
        .map_err(|err| network_refusal(&err))?;
    if !response.is_success() {
        return Err(network_refusal(&NetworkError::http_status(response.status)));
    }
    Ok(response.body)
}

/// A transparent `Arc<dyn HttpFetch>` forwarder — the composed door
/// takes a transport HANDLE (mock or real) while the auth wrapper
/// takes a sized inner; this shim is the one-line bridge.
/// `fetch_with_challenge` forwards too, so 401 challenges surface to
/// the auth layer (the port's wrapping-order rule).
struct SharedFetch(Arc<dyn HttpFetch>);

impl HttpFetch for SharedFetch {
    fn fetch(&self, request: HttpRequest) -> Result<HttpResponse, NetworkError> {
        self.0.fetch(request)
    }
    fn fetch_with_challenge(&self, request: HttpRequest) -> Result<HttpResponse, NetworkError> {
        self.0.fetch_with_challenge(request)
    }
}

/// The transport's typed failure mapped onto the command layer (the
/// `wire_error` family's shape — stage + code + the source's own
/// display + a machine-readable detail): the network family
/// (`input`/`network`, doc 05 §2.13's connection/DNS/TLS/timeout
/// class) with the streaming vocabulary's stable dotted code in the
/// detail row. The vocabulary's Displays are structured detail only —
/// redaction-safe by construction (MP §12), like the loader's own
/// refusals.
fn network_refusal(err: &NetworkError) -> CommandError {
    CommandError::new(
        Stage::Input,
        ErrorCode::Network,
        format!("cannot fetch the remote playlist: {err}"),
    )
    .with_detail("code", err.code())
}

/// A mis-configured retry policy is a configuration bug — the
/// builder's typed verdict surfaced verbatim (never a clamp).
fn policy_refusal(reason: &'static str) -> CommandError {
    CommandError::new(
        Stage::Config,
        ErrorCode::InvalidArgument,
        format!("the network playlist retry policy is invalid: {reason}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The routing check: http/https (any case) route to the lane;
    /// every other spelling — a bare path, `file://`, `ftp://`, a
    /// non-scheme text — keeps the file lane's behavior verbatim.
    #[test]
    fn http_url_routes_only_http_and_https() {
        assert_eq!(
            http_url("http://127.0.0.1:8123/list.m3u"),
            Some("http://127.0.0.1:8123/list.m3u")
        );
        assert_eq!(
            http_url("HTTPS://example.org/stations.pls"), // lumen-allow-literal: URL-routing test vector — data under test
            Some("HTTPS://example.org/stations.pls")
        );
        assert_eq!(http_url("ftp://media.local/list.m3u"), None);
        assert_eq!(http_url("file:///media/list.m3u"), None);
        assert_eq!(http_url("/plain/path.m3u"), None);
        assert_eq!(http_url("sibling.m3u"), None);
        assert_eq!(http_url("not a url"), None);
    }

    /// The document-fetch posture is bounded and valid: the tight
    /// ladder satisfies the policy's own invariants and its ceilings
    /// step 50 → 100 → 200 ms (the module docs' table).
    #[test]
    fn the_document_fetch_policy_is_bounded_and_valid() {
        let policy = lane_policy();
        assert!(policy.validate().is_ok(), "the lane policy must be valid");
        assert_eq!(policy.max_retries, RETRIES);
        assert_eq!(policy.ceiling_ms(0), INITIAL_BACKOFF_MS);
        assert_eq!(policy.ceiling_ms(1), INITIAL_BACKOFF_MS * 2);
        assert_eq!(policy.ceiling_ms(2), MAX_BACKOFF_MS);
    }
}
