//! The playlist queue model — the pure state half of the §2.9
//! `playlist.*` verbs (FIX-PLAN §5 F3.3, the FX10-A01 lane).
//!
//! # What this module is
//!
//! The thirteen cataloged playlist verbs (`playlist.enqueue` through
//! `playlist.load`, command.rs:332-410; class S/A per spec.rs:474-576)
//! live in the [`commands`] catalog, but no shipped host ever
//! populated a queue: none of them is in dispatch.rs's `SERVED`
//! table, so the queue can never fill and
//! audit/final/REALITY-SCORE.md rows 136-138 (plfeat-queue-model /
//! plfeat-repeat-loop-shuffle / plfeat-save-load) sit UNREACHABLE.
//! This module is the testable list semantics the host lane
//! (FX10-A03's `CliHost` queue field) drives those verbs with: no
//! I/O, no engine state, no clocks — the same pure-state shape the
//! engine's bookmarks module (crates/playback-engine/src/bookmarks.rs)
//! set for its feature. Class S vs A is the host's arm concern, never
//! the model's (spec.rs:474-576).
//!
//! # Semantics
//!
//! - **ids**: 1-based, unique for the model's lifetime, never reused
//!   — a remove does not renumber the survivors, and a clear does not
//!   rewind the counter (a wrapped counter would recycle ids a host
//!   might still hold; `PlaylistItemId` is "stable within the playlist
//!   lifetime", types.rs:64-66, and the model instance is that
//!   lifetime). This deliberately diverges from bookmarks.rs's
//!   clear-resets-numbering rule — that list is per-media, this one
//!   is per-playlist.
//! - **enqueue** never opens anything (command.rs:333); an empty
//!   `enqueue_many` stays empty — the invalid-argument refusal for
//!   it is the caller's to answer (command.rs:344).
//! - **remove** deletes without renumbering; removing the current
//!   item clears the current marker — starting the advance lifecycle
//!   on that is the host's call (catalog :365-366), never the
//!   model's.
//! - **move**: `to_index` is the item's FINAL position in the list;
//!   anything `>= len` refuses `false`.
//! - **advance** is THE advancement truth: repeat `One` → the same
//!   item; `All` wraps (insertion order, or the shuffle walk when
//!   enabled); `Off` advances in insertion order and answers `None`
//!   at the list end. `One` with nothing current starts the walk
//!   like `Off` — there is nothing to repeat yet.
//! - **shuffle** affects ADVANCEMENT ORDER ONLY (catalog :383-384):
//!   `items`, `previous` and `step` keep insertion order. The walk
//!   order is a deterministic id-hash permutation of the unplayed
//!   set — same id set ⇒ same order (VLC's random walk made
//!   deterministic for headless testability). When the unplayed set
//!   empties under repeat `All` the bookkeeping resets so the walk
//!   wraps in the same order every cycle; under `Off` nothing resets
//!   — exhaustion is the walk's honest `None`.
//!   **[PROPOSAL: swapping the hash permutation for an RNG is a later
//!   Lead call; every consumer below is order-agnostic.]**
//! - **step** (`playlist.skip`) is list arithmetic on the current
//!   position: `current + n`, negative goes back, out of range is
//!   the typed `None` — never a wrap (wrapping is repeat's
//!   business).
//! - **previous** is restart-then-rewind, the jump-prev convention
//!   crates/playback-engine/src/chapters.rs:24-31 owns, 10 s
//!   threshold: more than [`RESTART_THRESHOLD_NS`] elapsed restarts
//!   the current item; a near-start position rewinds to the previous
//!   item in insertion order; the first item near-start answers
//!   `None` (clamping to a restart of it is the host's call — the
//!   chapters.rs:96-98 shape).
//! - **navigation moves the marker**: `play_item`, `advance`,
//!   `step` and a rewinding `previous` all set the current; the
//!   queries (`current`, `current_id`, `items`, `summary`, the flag
//!   read-backs) are pure.
//! - **cue track windows** (FX14-A02, row 082 `plfmt-cue`): a window
//!   row can be enqueued with its INDEX-01 start offset recorded on
//!   the item ([`QueueItem::start_ns`], set through
//!   [`QueueModel::enqueue_window`] — the music-file lane's
//!   recording seam). HONEST DELIMIT, recorded-not-sought: the
//!   offset is queue state only — the host lane's open path starts
//!   playback at file start today (it hands the open no start time),
//!   so no code seeks to it; and the live open/load lane enqueues
//!   window rows through the §2.9 wire shape (`PlaylistEnqueueItem` —
//!   source + title only), so live-queue window items carry `None`
//!   until that wire/host bridge lands. The loader's
//!   `load_cue_windows` (the playlist_files module) keeps the window
//!   mapping real meanwhile.

use std::collections::HashSet;

use commands::catalog::types::{
    PlaylistEnqueueItem, PlaylistItemId, PlaylistSummary, RepeatMode, SourceSpec,
};

/// How far into an item a `previous` step still restarts the current
/// item instead of rewinding — the jump-prev threshold
/// crates/playback-engine/src/chapters.rs:49 owns (10 s).
const RESTART_THRESHOLD_NS: i64 = 10 * 1_000_000_000;

/// One queued item: the enqueue payload plus the id the model
/// assigned it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct QueueItem {
    /// The item handle, stable for the playlist lifetime.
    pub id: PlaylistItemId,
    /// What to open when the item plays (the model never opens).
    pub source: SourceSpec,
    /// Display title override.
    pub title: Option<String>,
    /// The CUE track-window's INDEX-01 start offset, nanoseconds — the
    /// music-file lane's RECORDING (FX14-A02, row `plfmt-cue`). `None`
    /// on every plain §2.9 enqueue (its wire row carries no start).
    ///
    /// HONEST DELIMIT (recorded, not sought): carrying this offset is
    /// queue state only — the host lane's open path starts playback at
    /// file start today, so no code seeks to it; and the live
    /// open/load lane enqueues window rows through the §2.9 wire
    /// shape (`PlaylistEnqueueItem` — source + title only), so the
    /// live queue's window items carry `None` until that bridge
    /// lands. [`QueueModel::enqueue_window`] and the loader's
    /// `load_cue_windows` (playlist_files) keep the mapping real and
    /// testable meanwhile.
    pub start_ns: Option<u64>,
}

/// The pure playlist queue model (§2.9) — see the module docs for
/// the semantics contract. No I/O, no engine state: the host lane
/// owns the open/advance lifecycles and the wire shapes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueModel {
    /// The list, insertion order (the order the UI shows).
    items: Vec<QueueItem>,
    /// The next id to hand out (1-based, monotonic, never rewound).
    next_id: u64,
    /// The current item's id, always present in `items` when set.
    current: Option<PlaylistItemId>,
    /// Ids the walk has visited since the last cycle reset (the
    /// shuffle bookkeeping; maintained in insertion order too).
    played: HashSet<u64>,
    /// The shuffle flag (advancement order only).
    shuffle: bool,
    /// The repeat mode.
    repeat: RepeatMode,
}

impl QueueModel {
    /// An empty queue: no items, no current, shuffle off, repeat
    /// `Off`, ids starting at 1.
    #[must_use]
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            next_id: 1,
            current: None,
            played: HashSet::new(),
            shuffle: false,
            repeat: RepeatMode::Off,
        }
    }

    /// Enqueue one item; the returned id is its handle for the
    /// playlist lifetime (1-based, never reused). Enqueue never
    /// opens anything (catalog :333).
    pub fn enqueue(&mut self, item: PlaylistEnqueueItem) -> PlaylistItemId {
        self.push_row(item.source, item.title, None)
    }

    /// Enqueue one CUE track-window row with its INDEX-01 start offset
    /// RECORDED on the item (FX14-A02, the music-file lane's seam —
    /// [`QueueItem::start_ns`] owns the recorded-not-sought delimit).
    /// The returned id is the row's handle, exactly as [`Self::enqueue`]
    /// assigns one: same counter, same never-reuse law.
    pub fn enqueue_window(&mut self, item: PlaylistEnqueueItem, start_ns: u64) -> PlaylistItemId {
        self.push_row(item.source, item.title, Some(start_ns))
    }

    /// The shared enqueue body: assign the next id, push the row.
    /// Id-space exhaustion is unreachable in any real session;
    /// saturating (not wrapping) keeps "never reused" honest
    /// without a panic path.
    fn push_row(
        &mut self,
        source: SourceSpec,
        title: Option<String>,
        start_ns: Option<u64>,
    ) -> PlaylistItemId {
        let id = PlaylistItemId(self.next_id);
        self.items.push(QueueItem {
            id,
            source,
            title,
            start_ns,
        });
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Enqueue several items (`playlist.enqueue-many`). An empty
    /// vector stays empty — the catalog's invalid-argument refusal
    /// for it is the caller's to answer (command.rs:344).
    pub fn enqueue_many(&mut self, items: Vec<PlaylistEnqueueItem>) -> Vec<PlaylistItemId> {
        items.into_iter().map(|item| self.enqueue(item)).collect()
    }

    /// Remove the item with `id` — `true` when it existed. No
    /// renumbering (ids are handles, not positions); removing the
    /// current item clears the marker, and starting the advance
    /// lifecycle on that is the host's call (catalog :365-366).
    pub fn remove(&mut self, id: PlaylistItemId) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.id != id);
        self.played.remove(&id.0);
        if self.current == Some(id) {
            self.current = None;
        }
        before != self.items.len()
    }

    /// Move the item with `id` so it ends up at `to_index` — its
    /// FINAL position in the list. `false` when the id is absent or
    /// the index is out of range (`>= len`); a refusal changes
    /// nothing. The current marker moves with the item (it tracks
    /// the id, never a position).
    pub fn move_item(&mut self, id: PlaylistItemId, to_index: u32) -> bool {
        let Some(from) = self.items.iter().position(|item| item.id == id) else {
            return false;
        };
        if to_index as usize >= self.items.len() {
            return false;
        }
        let item = self.items.remove(from);
        self.items.insert(to_index as usize, item);
        true
    }

    /// Empty the list (`playlist.clear`): items, the current marker
    /// and the shuffle bookkeeping all reset. The id counter never
    /// rewinds — ids are unique for the model's lifetime.
    pub fn clear(&mut self) {
        self.items.clear();
        self.current = None;
        self.played.clear();
    }

    /// Set the shuffle flag (`playlist.set-shuffle`): affects
    /// ADVANCEMENT ORDER ONLY — the list, `previous` and `step`
    /// keep insertion order (catalog :383-384).
    pub fn set_shuffle(&mut self, enabled: bool) {
        self.shuffle = enabled;
    }

    /// The shuffle flag read-back.
    #[must_use]
    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    /// Set the repeat mode (`playlist.set-repeat`).
    pub fn set_repeat(&mut self, mode: RepeatMode) {
        self.repeat = mode;
    }

    /// The repeat mode read-back.
    #[must_use]
    pub fn repeat_mode(&self) -> RepeatMode {
        self.repeat
    }

    /// Mark `id` current (`playlist.play-item`'s model half) and
    /// return the item. `None` when no item carries it — the typed
    /// refusal, never a guessed neighbor.
    pub fn play_item(&mut self, id: PlaylistItemId) -> Option<QueueItem> {
        let item = self.items.iter().find(|item| item.id == id)?;
        let snapshot = item.clone();
        self.current = Some(id);
        self.played.insert(id.0);
        Some(snapshot)
    }

    /// The current item's id, if one is active.
    #[must_use]
    pub fn current_id(&self) -> Option<PlaylistItemId> {
        self.current
    }

    /// The current item, if one is active.
    #[must_use]
    pub fn current(&self) -> Option<QueueItem> {
        self.current
            .and_then(|id| self.items.iter().find(|item| item.id == id))
            .cloned()
    }

    /// THE advancement truth. Repeat `One` → the same item; `All`
    /// wraps (insertion order, or the shuffle walk when enabled);
    /// `Off` → next in insertion order, `None` at the list end (or
    /// when the shuffle walk has exhausted the unplayed set). Marks
    /// the target current.
    pub fn advance(&mut self) -> Option<QueueItem> {
        if self.items.is_empty() {
            return None;
        }
        // Repeat One: the same item, forever — nothing to walk to.
        if self.repeat == RepeatMode::One && self.current.is_some() {
            return self.current();
        }
        // Repeat All: when the walk has covered every item, the
        // bookkeeping resets so the next cycle wraps in the same
        // order (under Off nothing resets — exhaustion is the end).
        if self.repeat == RepeatMode::All && self.played.len() >= self.items.len() {
            self.played.clear();
        }
        let item = (if self.shuffle {
            self.next_unplayed_in_shuffle_order()
        } else {
            self.next_in_insertion_order()
        })?;
        let id = item.id;
        let snapshot = item.clone();
        self.current = Some(id);
        self.played.insert(id.0);
        Some(snapshot)
    }

    /// The `playlist.skip` target: the item at `current + n` in
    /// insertion order (negative goes back, `n = 0` is the current
    /// item). `None` when nothing is current or the target falls
    /// outside the list — the honest typed answer, never a wrap.
    pub fn step(&mut self, n: i32) -> Option<QueueItem> {
        let current = self.current?;
        let position = self.items.iter().position(|item| item.id == current)? as i64;
        let target = position + i64::from(n);
        if target < 0 || target >= self.items.len() as i64 {
            return None;
        }
        let item = self.items.get(target as usize)?;
        let id = item.id;
        let snapshot = item.clone();
        self.current = Some(id);
        self.played.insert(id.0);
        Some(snapshot)
    }

    /// The `playlist.prev` target — restart-then-rewind, the
    /// jump-prev convention chapters.rs:24-31 owns, 10 s threshold:
    /// more than [`RESTART_THRESHOLD_NS`] elapsed restarts the
    /// current item (the marker is unchanged); a near-start position
    /// rewinds to the previous item in insertion order. `None` when
    /// nothing is current, or when the current is the first item
    /// near-start (nothing to rewind to — clamping to a restart of
    /// the first item is the host's call, the chapters.rs:96-98
    /// shape).
    pub fn previous(&mut self, elapsed_ns: i64) -> Option<QueueItem> {
        let current = self.current?;
        if elapsed_ns > RESTART_THRESHOLD_NS {
            return self.current();
        }
        let position = self.items.iter().position(|item| item.id == current)?;
        if position == 0 {
            return None;
        }
        let item = self.items.get(position - 1)?;
        let id = item.id;
        let snapshot = item.clone();
        self.current = Some(id);
        self.played.insert(id.0);
        Some(snapshot)
    }

    /// Every item, insertion order (the list the UI shows — shuffle
    /// never reorders it).
    #[must_use]
    pub fn items(&self) -> &[QueueItem] {
        &self.items
    }

    /// The §2.12 snapshot read-back (types.rs:746-755): count +
    /// current + the mode flags.
    #[must_use]
    pub fn summary(&self) -> PlaylistSummary {
        PlaylistSummary {
            item_count: u32::try_from(self.items.len()).unwrap_or(u32::MAX),
            current: self.current,
            shuffle: self.shuffle,
            repeat: self.repeat,
        }
    }

    /// The next item in insertion order: the one after the current
    /// (the first when nothing is current), the wrap target under
    /// repeat `All`, `None` at the list end under `Off`.
    fn next_in_insertion_order(&self) -> Option<&QueueItem> {
        let start = match self.current {
            Some(id) => self.items.iter().position(|item| item.id == id)? + 1,
            None => 0,
        };
        if start < self.items.len() {
            self.items.get(start)
        } else if self.repeat == RepeatMode::All {
            self.items.first()
        } else {
            None
        }
    }

    /// The first unplayed item in shuffle order (the id-hash
    /// permutation). `None` when the walk is exhausted — under
    /// repeat `All` the bookkeeping has already been reset above, so
    /// this `None` can only surface under `Off` (or an exhausted
    /// `One`, which never walks).
    fn next_unplayed_in_shuffle_order(&self) -> Option<&QueueItem> {
        self.items
            .iter()
            .filter(|item| !self.played.contains(&item.id.0))
            .min_by(|a, b| {
                let a_key = (shuffle_key(a.id.0), a.id.0);
                let b_key = (shuffle_key(b.id.0), b.id.0);
                a_key.cmp(&b_key)
            })
    }
}

/// The deterministic shuffle hash for one item id: a splitmix64-style
/// finalizer (ours, in-file — std's `DefaultHasher` is not documented
/// stable across compiler releases). Callers compare `(hash, id)` so
/// the walk order is a total order — same id set ⇒ same walk order,
/// across runs, platforms and Rust versions.
fn shuffle_key(id: u64) -> u64 {
    let mut z = id.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
