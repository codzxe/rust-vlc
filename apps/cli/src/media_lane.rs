//! The media navigation lane — the §2.10 chapter verbs and the issue
//! #32 bookmark trio's host half (FIX-PLAN §5 F3.4, FX10-A04).
//!
//! # What this module is
//!
//! The wave's parallelization shape for host work: an `impl CliHost`
//! block in its own file, touching only the host's pub/`pub(crate)`
//! members — [`CliHost::facts`] (the pub accessor over the session's
//! harvested `MediaFacts`, whose `chapters` field is FX10-A02's
//! harvest), [`CliHost::dispatch_seek`] (the engine's native class-A
//! seek flow), and FX10-A03's `media_lane()` accessor into this
//! module's [`MediaLane`] state (the `CliHost` field A03 owns; the
//! session-closed reset that gives bookmarks their per-media lifetime
//! rides A03's `session_closed` interlock over this lane). FX10-A08's
//! dispatch arms call the five handlers below by exact name.
//!
//! # The pre-wave defect (REALITY-SCORE rows 108/109)
//!
//! All five catalog ids (`media.get-chapters` through
//! `media.remove-bookmark`, command.rs:423-449) parsed cleanly while
//! no shipped host served any of them: route()'s catch-all
//! (dispatch.rs:214-215) answered the `unsupported-for-host`
//! refusal, so the engine's two pure halves — `playback-engine`'s
//! chapter resolution (chapters.rs:108 `chapter_target`) and its
//! bookmark list (bookmarks.rs:48-110, 17 green tests, zero callers)
//! — stayed dead code and every real session answered
//! `chapters: []` (host.rs:1366's placeholder). This module is the
//! host half that connects them.
//!
//! # The verbs' contracts (spec.rs:603-641)
//!
//! - **`media.get-chapters`** (class S): the `facts().chapters` twin
//!   read of `media.get-info`'s chapters — every chapterless family
//!   answers the honest empty list, never an error.
//! - **`media.set-chapter`** (class A, gen-bumping, spec.rs:610-617):
//!   `chapter_target(&facts.chapters, index)` resolves the index to
//!   the absolute ns position and the existing [`CliHost::dispatch_seek`]
//!   flow carries it (the same resolution A03's dispatch_seek `Chapter`
//!   arm uses); a not-found index is the typed `NotFound` refusal —
//!   never a guessed neighbor chapter.
//! - **`media.get-bookmarks`** (class S): the live list, insertion
//!   order.
//! - **`media.add-bookmark`** (class S, spec.rs:627-633):
//!   `BookmarkList::add` assigns the creation-ordered id; its `None`
//!   on a negative position is the typed `InvalidArgument` refusal (a
//!   bookmark is a position, not a delta).
//! - **`media.remove-bookmark`** (class S, spec.rs:635-641): the
//!   answer is the UPDATED list (command.rs:661-666); `remove`'s
//!   `false` is the typed `NotFound` refusal.
//!
//! No-session refusals follow the audio-verb family (host.rs:1442):
//! `not-ready`, stage `session`.

use commands::catalog::command::CommandResult;
use commands::catalog::types::{Chapter, SeekTarget as WireSeekTarget, Timestamp};
use commands::envelope::CommandOutcome;
use commands::{CommandError, ErrorCode, Stage};
use playback_engine::SeekTarget as EngineSeekTarget;

use crate::host::CliHost;

/// Wire `Timestamp` is µs; the engine's targets are ns.
const US_TO_NS: i64 = 1_000;

/// The media navigation lane's own state (the `CliHost` field A03
/// owns and hands out through `media_lane()`): the engine's pure
/// bookmark list today — the class-S session-scoped half of the
/// `media.*-bookmark` verbs (issue #32).
///
/// Construction note: [`MediaLane::new`] seeds the engine list's id
/// counter at 1 (the `BookmarkList::new` contract, bookmarks.rs:49-56
/// — ids creation-ordered from 1); [`Default`] forwards to it, so no
/// construction path can hand out the id-0 start the derived
/// `BookmarkList` default would carry.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaLane {
    /// The session's bookmark list — the engine's pure state half
    /// (ids creation-ordered from 1, negative refused, remove without
    /// renumbering; `clear()` is the per-media reset A03's
    /// `session_closed` interlock calls).
    pub bookmarks: playback_engine::bookmarks::BookmarkList,
}

impl MediaLane {
    /// An empty lane: the bookmark list fresh, ids starting at 1.
    #[must_use]
    pub fn new() -> Self {
        Self {
            bookmarks: playback_engine::bookmarks::BookmarkList::new(),
        }
    }
}

impl Default for MediaLane {
    fn default() -> Self {
        Self::new()
    }
}

impl CliHost {
    /// The `media.get-chapters` verb (class S, §2.10): the live
    /// session's harvested chapter rows — the `facts().chapters` twin
    /// read of `media.get-info`'s chapters field (A02's harvest: MP4
    /// `tref/chap`/`chpl` markers and MKV edition targets in movie
    /// order). A chapterless family answers the honest empty list,
    /// never an error and never a fabricated default.
    ///
    /// # Errors
    /// No session (`not-ready`, stage `session`) — the audio-verb
    /// family's refusal shape (host.rs:1442).
    pub(crate) fn media_get_chapters(&self) -> Result<CommandResult, CommandError> {
        let facts = self.facts().ok_or_else(no_session_open)?;
        Ok(CommandResult::Chapters {
            chapters: facts.chapters.clone(),
        })
    }

    /// The `media.set-chapter` verb (class A, gen-bumping — the receipt
    /// answers at accept under the mint, spec.rs:610-617): resolve the
    /// chapter index against the live session's rows through the
    /// engine's own lookup (`chapter_target`, chapters.rs:108) and
    /// hand the resolved absolute position to the existing
    /// [`CliHost::dispatch_seek`] flow — the engine's seven-step
    /// in-pipeline seek with its `timing.seek-completed` /
    /// `timing.seek-failed` terminal, exactly the machinery
    /// `playback.seek` rides (the mp4 seek lane has been real since
    /// FX5). A not-found index answers the typed `NotFound` — never a
    /// guess (no clamping to a neighbor chapter, no silent head-seek).
    ///
    /// # Errors
    /// Typed at each honest boundary: no session (`not-ready`, stage
    /// `session`), a chapter index the media does not declare
    /// (`not-found`, stage `session`), and every typed refusal the
    /// composed seek flow itself can answer (the state table's, the
    /// submit's, the bounded terminal wait's).
    pub(crate) fn media_set_chapter(
        &mut self,
        index: u32,
    ) -> Result<CommandOutcome<CommandResult>, CommandError> {
        let facts = self.facts().ok_or_else(no_session_open)?;
        let engine_target = playback_engine::chapter_target(&facts.chapters, index)
            .ok_or_else(|| no_chapter(index, &facts.chapters))?;
        // `chapter_target` only ever constructs the absolute ns form
        // (chapters.rs:108-115); the wire seek the shared flow takes is
        // the µs `Timestamp` it converts with the same µs→ns factor —
        // the round trip is exact because every chapter start came
        // from the wire's µs rows in the first place. A non-absolute
        // answer would be an engine invariant breach, surfaced typed
        // (never fabricated into a seek).
        let position_ns = match engine_target {
            EngineSeekTarget::Absolute { position_ns } => position_ns,
            other => {
                return Err(CommandError::new(
                    Stage::Control,
                    ErrorCode::Internal,
                    format!(
                        "chapter_target answered a non-absolute target ({other:?}) — bug report"
                    ),
                ));
            }
        };
        self.dispatch_seek(WireSeekTarget::Absolute {
            time: Timestamp(position_ns / US_TO_NS),
        })
    }

    /// The `media.get-bookmarks` verb (class S, issue #32): the live
    /// session's bookmark list, insertion order — the list's own
    /// read-back, never a remembered request.
    ///
    /// # Errors
    /// No session (`not-ready`, stage `session`).
    pub(crate) fn media_get_bookmarks(&mut self) -> Result<CommandResult, CommandError> {
        self.facts().ok_or_else(no_session_open)?;
        let bookmarks = self.media_lane().bookmarks.entries().to_vec();
        Ok(CommandResult::Bookmarks { bookmarks })
    }

    /// The `media.add-bookmark` verb (class S, issue #32): create a
    /// bookmark at `time_us` (µs from media start) on the lane's
    /// engine-owned list and answer the CREATED row with the id the
    /// list assigned — creation-ordered from 1, never reused. A
    /// negative position is the list's own typed `None`, answered as
    /// the typed `InvalidArgument` refusal (a bookmark is a position,
    /// not a delta — spec.rs:627-633, never a clamp).
    ///
    /// # Errors
    /// No session (`not-ready`, stage `session`); a negative `time_us`
    /// (`invalid-argument`, stage `session`).
    pub(crate) fn media_add_bookmark(
        &mut self,
        time_us: i64,
        label: Option<String>,
    ) -> Result<CommandResult, CommandError> {
        self.facts().ok_or_else(no_session_open)?;
        let bookmark = self
            .media_lane()
            .bookmarks
            .add(time_us, label)
            .ok_or_else(|| negative_bookmark_time(time_us))?;
        Ok(CommandResult::BookmarkAdded { bookmark })
    }

    /// The `media.remove-bookmark` verb (class S, issue #32): delete
    /// the bookmark with `id` — ids of later bookmarks untouched, no
    /// renumbering — and answer the UPDATED list (command.rs:661-666,
    /// the same result `media.get-bookmarks` answers). An id the list
    /// does not carry is the engine list's own `false`, answered as
    /// the typed `NotFound` refusal.
    ///
    /// # Errors
    /// No session (`not-ready`, stage `session`); an id the session's
    /// list does not carry (`not-found`, stage `session`).
    pub(crate) fn media_remove_bookmark(&mut self, id: u32) -> Result<CommandResult, CommandError> {
        self.facts().ok_or_else(no_session_open)?;
        if !self.media_lane().bookmarks.remove(id) {
            return Err(no_bookmark(id));
        }
        Ok(CommandResult::Bookmarks {
            bookmarks: self.media_lane().bookmarks.entries().to_vec(),
        })
    }
}

/// The no-session refusal — the audio-verb family's shape
/// (host.rs:1442): stage `session`, `not-ready`, the state truth.
/// (A sibling-module twin of host.rs's private helper; the module
/// boundary keeps the code identical but the symbol local.)
fn no_session_open() -> CommandError {
    CommandError::new(Stage::Session, ErrorCode::NotReady, "no session open")
}

/// The not-found chapter refusal: the media's own chapter count names
/// the honest bound — never a guessed neighbor chapter.
fn no_chapter(index: u32, chapters: &[Chapter]) -> CommandError {
    CommandError::new(
        Stage::Session,
        ErrorCode::NotFound,
        format!(
            "no chapter {index}: this media declares {} chapters",
            chapters.len()
        ),
    )
}

/// The negative-position refusal (spec.rs:627-633): a bookmark is a
/// position (µs from media start), not a delta — refused typed, never
/// clamped to the media start.
fn negative_bookmark_time(time_us: i64) -> CommandError {
    CommandError::new(
        Stage::Session,
        ErrorCode::InvalidArgument,
        format!(
            "a bookmark is a position (µs from media start), not a delta: \
             {time_us} µs is negative"
        ),
    )
}

/// The not-found bookmark refusal: the id this session's list does
/// not carry (ids are creation-ordered and never reused, so a stale
/// id stays stale).
fn no_bookmark(id: u32) -> CommandError {
    CommandError::new(
        Stage::Session,
        ErrorCode::NotFound,
        format!("no bookmark {id}: this session's list does not carry that id"),
    )
}
