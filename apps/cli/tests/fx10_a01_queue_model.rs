//! FX10-A01 regression tests: the pure playlist queue model
//! (`lumen_cli::queue::QueueModel`) — the state half the §2.9
//! `playlist.*` verbs need. The audit's finding
//! (audit/final/REALITY-SCORE.md rows 136-138, UNREACHABLE, and the
//! §7 flip pool of audit/fix/REALITY-RESCORE.md): no shipped host
//! carries ANY playlist queue — none of the thirteen verbs is in
//! dispatch.rs's `SERVED` table, so the queue can never populate.
//! These tests pin the model's semantics through the real catalog
//! types (`commands::catalog::types`), the exact API the FX10-A03
//! host lane is contracted against: id assignment (1-based, never
//! reused), remove/move/clear, advancement under all three
//! `RepeatMode`s × shuffle on/off, shuffle-order determinism, the
//! restart-then-rewind `previous` boundary, and the honest `None`s.
//! Pure unit tests — no I/O, no engine state, no clocks.

use std::path::PathBuf;

use commands::catalog::types::{
    PlaylistEnqueueItem, PlaylistItemId, PlaylistSummary, RepeatMode, SourceSpec,
};
use lumen_cli::queue::{QueueItem, QueueModel};

/// The jump-prev threshold the queue's `previous` shares with
/// `crates/playback-engine/src/chapters.rs:49` (10 s; strictly
/// greater restarts, at-or-below rewinds).
const TEN_SECONDS_NS: i64 = 10 * 1_000_000_000;

/// An enqueue payload for `name` — a distinct file source + title.
fn enqueue_item(name: &str) -> PlaylistEnqueueItem {
    PlaylistEnqueueItem {
        source: SourceSpec::File {
            path: PathBuf::from(name),
        },
        title: Some(name.to_string()),
    }
}

/// The queue item `enqueue_item(name)` produces once assigned `id`
/// (a plain §2.9 enqueue carries no window start — FX14-A02's
/// `start_ns` rides as `None` here).
fn queue_item(id: u64, name: &str) -> QueueItem {
    QueueItem {
        id: PlaylistItemId(id),
        source: SourceSpec::File {
            path: PathBuf::from(name),
        },
        title: Some(name.to_string()),
        start_ns: None,
    }
}

/// The ids in list order.
fn ids(model: &QueueModel) -> Vec<u64> {
    model.items().iter().map(|item| item.id.0).collect()
}

/// The ids of `steps` consecutive advances (short walks only — a
/// `None` answer cuts the sequence short).
fn advanced_ids(model: &mut QueueModel, steps: usize) -> Vec<u64> {
    (0..steps)
        .filter_map(|_| model.advance().map(|item| item.id.0))
        .collect()
}

/// A three-item queue, nothing current, default flags.
fn three_items() -> QueueModel {
    let mut model = QueueModel::new();
    model.enqueue(enqueue_item("a"));
    model.enqueue(enqueue_item("b"));
    model.enqueue(enqueue_item("c"));
    model
}

/// Ids are 1-based and never reused: a remove frees a slot but the
/// counter never rewinds to it, and the survivors keep their ids
/// (handles, not positions — no renumbering).
#[test]
fn fx10_a01_ids_are_one_based_and_never_reused() {
    let mut model = QueueModel::new();
    assert_eq!(model.enqueue(enqueue_item("a")), PlaylistItemId(1));
    assert_eq!(model.enqueue(enqueue_item("b")), PlaylistItemId(2));
    assert_eq!(model.enqueue(enqueue_item("c")), PlaylistItemId(3));
    assert_eq!(ids(&model), vec![1, 2, 3]);

    assert!(model.remove(PlaylistItemId(2)));
    assert_eq!(ids(&model), vec![1, 3], "no renumbering on remove");
    assert_eq!(
        model.enqueue(enqueue_item("d")),
        PlaylistItemId(4),
        "id 2 is never reused"
    );
    assert_eq!(ids(&model), vec![1, 3, 4]);
    assert!(!model.remove(PlaylistItemId(99)), "absent id refuses");
}

/// `enqueue_many` assigns the same ids one-by-one; an EMPTY vector
/// stays empty (the catalog's `invalid-argument` refusal for it is
/// the caller's to answer, command.rs:344) and touches nothing.
#[test]
fn fx10_a01_enqueue_many_empty_stays_empty() {
    let mut model = QueueModel::new();
    let assigned = model.enqueue_many(vec![enqueue_item("a"), enqueue_item("b")]);
    assert_eq!(assigned, vec![PlaylistItemId(1), PlaylistItemId(2)]);
    assert_eq!(ids(&model), vec![1, 2]);

    assert!(model.enqueue_many(Vec::new()).is_empty());
    assert_eq!(ids(&model), vec![1, 2], "empty stays empty, nothing added");
    assert_eq!(model.current_id(), None);
}

/// Removing the CURRENT item clears the marker and does not advance
/// by itself — starting the advance lifecycle on it is the host's
/// call (catalog :365-366); the next advance then restarts the walk
/// over the survivors.
#[test]
fn fx10_a01_remove_clears_current_without_advancing() {
    let mut model = three_items();
    assert_eq!(
        model.play_item(PlaylistItemId(1)).map(|item| item.id),
        Some(PlaylistItemId(1))
    );
    assert!(model.remove(PlaylistItemId(1)));
    assert_eq!(model.current_id(), None, "the model never auto-advances");
    assert_eq!(ids(&model), vec![2, 3]);
    assert_eq!(
        model.advance().map(|item| item.id),
        Some(PlaylistItemId(2)),
        "the next advance restarts the walk over the survivors"
    );
}

/// `move_item` lands the item at its FINAL index; an out-of-range or
/// absent target refuses `false` and changes nothing; the current
/// marker follows the id (it never tracked a position).
#[test]
fn fx10_a01_move_reorders_and_refuses_out_of_range() {
    let mut model = three_items();

    assert!(model.move_item(PlaylistItemId(1), 2));
    assert_eq!(ids(&model), vec![2, 3, 1], "item 1 ends AT index 2");
    assert!(model.move_item(PlaylistItemId(3), 0));
    assert_eq!(ids(&model), vec![3, 2, 1]);

    assert!(
        !model.move_item(PlaylistItemId(2), 3),
        "len 3 refuses index 3"
    );
    assert_eq!(ids(&model), vec![3, 2, 1], "a refusal changes nothing");
    assert!(!model.move_item(PlaylistItemId(99), 0), "absent id refuses");

    assert_eq!(
        model.play_item(PlaylistItemId(1)).map(|item| item.id),
        Some(PlaylistItemId(1))
    );
    assert!(model.move_item(PlaylistItemId(1), 2));
    assert_eq!(
        model.current_id(),
        Some(PlaylistItemId(1)),
        "the marker moves with the item"
    );
    assert_eq!(ids(&model), vec![3, 2, 1]);
}

/// `clear` empties list, current and the shuffle bookkeeping but
/// leaves the mode flags alone (a clear is not a settings reset) and
/// NEVER rewinds the id counter — ids are unique for the model's
/// lifetime.
#[test]
fn fx10_a01_clear_empties_without_rewinding_ids() {
    let mut model = three_items();
    assert_eq!(
        model.play_item(PlaylistItemId(2)).map(|item| item.id),
        Some(PlaylistItemId(2))
    );
    model.set_shuffle(true);
    model.set_repeat(RepeatMode::One);
    assert_eq!(model.advance().map(|item| item.id), Some(PlaylistItemId(2)));

    model.clear();
    assert!(model.items().is_empty());
    assert_eq!(model.current_id(), None);
    assert_eq!(model.summary().item_count, 0);
    assert!(model.shuffle(), "clear does not reset the flags");
    assert_eq!(model.repeat_mode(), RepeatMode::One);
    assert_eq!(
        model.enqueue(enqueue_item("d")),
        PlaylistItemId(4),
        "the counter never rewinds — id 1 is never recycled"
    );
}

/// Repeat `Off`, shuffle off: advance walks insertion order, answers
/// `None` at the list end, and a further advance stays `None`.
#[test]
fn fx10_a01_advance_off_insertion_order_stops_at_end() {
    let mut model = three_items();
    assert_eq!(advanced_ids(&mut model, 3), vec![1, 2, 3]);
    assert_eq!(model.current_id(), Some(PlaylistItemId(3)));
    assert_eq!(model.advance(), None, "list end is an honest None");
    assert_eq!(model.advance(), None, "and it stays None");
    assert_eq!(model.current_id(), Some(PlaylistItemId(3)));
}

/// Repeat `All`, shuffle off: advance wraps in insertion order,
/// forever.
#[test]
fn fx10_a01_advance_all_insertion_order_wraps() {
    let mut model = three_items();
    model.set_repeat(RepeatMode::All);
    assert_eq!(advanced_ids(&mut model, 7), vec![1, 2, 3, 1, 2, 3, 1]);
}

/// Repeat `One`: advance returns the same item, shuffle on or off —
/// there is nothing to walk to. With nothing current yet, the first
/// advance starts the walk (insertion order unshuffled, the
/// permutation-first item when shuffled — there is nothing to
/// repeat).
#[test]
fn fx10_a01_advance_repeat_one_returns_same_item_both_flags() {
    for enabled in [false, true] {
        let mut model = three_items();
        assert_eq!(
            model.play_item(PlaylistItemId(2)).map(|item| item.id),
            Some(PlaylistItemId(2))
        );
        model.set_repeat(RepeatMode::One);
        model.set_shuffle(enabled);
        for _ in 0..3 {
            assert_eq!(
                model.advance().map(|item| item.id),
                Some(PlaylistItemId(2)),
                "shuffle={enabled}: the same item forever"
            );
        }
        assert_eq!(model.current_id(), Some(PlaylistItemId(2)));
    }

    let mut plain = three_items();
    plain.set_repeat(RepeatMode::One);
    assert_eq!(
        plain.advance().map(|item| item.id),
        Some(PlaylistItemId(1)),
        "One with nothing current starts the insertion-order walk"
    );
    let mut shuffled = three_items();
    shuffled.set_repeat(RepeatMode::One);
    shuffled.set_shuffle(true);
    assert_eq!(
        shuffled.advance().map(|item| item.id),
        Some(PlaylistItemId(3)),
        "One with nothing current starts the permutation walk"
    );
}

/// Repeat `Off`, shuffle on: the walk covers the unplayed set in the
/// deterministic id-hash permutation (ids 1..3 hash to the order
/// [3, 1, 2]), then answers `None` — exhaustion is the end, nothing
/// resets. The LIST itself never reorders.
#[test]
fn fx10_a01_advance_off_shuffle_walks_permutation_then_none() {
    let mut model = three_items();
    model.set_shuffle(true);
    assert_eq!(
        advanced_ids(&mut model, 3),
        vec![3, 1, 2],
        "the id-hash permutation"
    );
    assert_eq!(model.advance(), None, "the walk is exhausted — honest None");
    assert_eq!(
        ids(&model),
        vec![1, 2, 3],
        "shuffle reorders advancement, never the list"
    );
}

/// Repeat `All`, shuffle on: when the unplayed set empties the
/// bookkeeping resets and the walk wraps — cycle two repeats cycle
/// one's exact order.
#[test]
fn fx10_a01_advance_all_shuffle_wraps_same_permutation_twice() {
    let mut model = three_items();
    model.set_shuffle(true);
    model.set_repeat(RepeatMode::All);
    assert_eq!(
        advanced_ids(&mut model, 6),
        vec![3, 1, 2, 3, 1, 2],
        "wrap resets the walk and repeats the same permutation"
    );
    assert_eq!(model.current_id(), Some(PlaylistItemId(2)));
}

/// Determinism: the SAME queue (same enqueues, same flags) walks the
/// SAME order in a fresh model — and the order is a real permutation
/// of the ids, not insertion order wearing a flag.
#[test]
fn fx10_a01_shuffle_order_is_deterministic_same_queue_same_order() {
    let mut first = three_items();
    first.set_shuffle(true);
    let mut second = three_items();
    second.set_shuffle(true);

    let first_walk = advanced_ids(&mut first, 3);
    let second_walk = advanced_ids(&mut second, 3);
    assert_eq!(first_walk, second_walk, "same queue ⇒ same order");
    assert_eq!(first_walk, vec![3, 1, 2]);
    assert_ne!(
        second_walk,
        vec![1, 2, 3],
        "the walk actually shuffles this id set"
    );
}

/// `previous` is restart-then-rewind (the chapters.rs:24-31 jump-prev
/// convention, 10 s threshold): deep elapsed restarts the current
/// item (marker unchanged); at-or-below the threshold rewinds one in
/// insertion order; the first item near-start answers `None` (the
/// marker untouched) — clamping to a restart is the host's call.
#[test]
fn fx10_a01_previous_restart_then_rewind_boundaries() {
    let mut model = three_items();
    assert_eq!(
        model.play_item(PlaylistItemId(3)).map(|item| item.id),
        Some(PlaylistItemId(3))
    );

    // Deep elapsed: restart the current item, marker unchanged.
    assert_eq!(
        model.previous(TEN_SECONDS_NS + 1).map(|item| item.id),
        Some(PlaylistItemId(3))
    );
    assert_eq!(model.current_id(), Some(PlaylistItemId(3)));

    // Exactly at the threshold: rewind (the strict > of chapters.rs:91).
    assert_eq!(
        model.previous(TEN_SECONDS_NS).map(|item| item.id),
        Some(PlaylistItemId(2))
    );
    // Near start: zero (and negative) elapsed is a near-start rewind.
    assert_eq!(
        model.previous(0).map(|item| item.id),
        Some(PlaylistItemId(1))
    );
    assert_eq!(model.current_id(), Some(PlaylistItemId(1)));

    // The first item near-start: nothing to rewind to, marker untouched.
    assert_eq!(model.previous(0), None);
    assert_eq!(model.current_id(), Some(PlaylistItemId(1)));

    // Deep elapsed still restarts the first item too.
    assert_eq!(
        model.previous(TEN_SECONDS_NS * 2).map(|item| item.id),
        Some(PlaylistItemId(1))
    );

    let mut fresh = three_items();
    assert_eq!(
        fresh.play_item(PlaylistItemId(2)).map(|item| item.id),
        Some(PlaylistItemId(2))
    );
    assert_eq!(
        fresh.previous(-1).map(|item| item.id),
        Some(PlaylistItemId(1)),
        "negative elapsed is a near-start rewind"
    );
}

/// `step` is list arithmetic on the current position: `current + n`
/// in insertion order, `n = 0` is the current item itself, negative
/// goes back, out of range is the honest `None` — never a wrap.
#[test]
fn fx10_a01_step_signed_offsets_stay_in_list() {
    let mut model = three_items();
    assert_eq!(model.step(1), None, "nothing current ⇒ nothing to skip to");

    assert_eq!(
        model.play_item(PlaylistItemId(3)).map(|item| item.id),
        Some(PlaylistItemId(3))
    );
    assert_eq!(
        model.step(1),
        None,
        "past the list end — no wrap, honest None"
    );
    assert_eq!(
        model.step(0).map(|item| item.id),
        Some(PlaylistItemId(3)),
        "n = 0 is the current item"
    );
    assert_eq!(model.step(-2).map(|item| item.id), Some(PlaylistItemId(1)));
    assert_eq!(
        model.step(-1),
        None,
        "before the list head — no wrap, honest None"
    );
    assert_eq!(model.current_id(), Some(PlaylistItemId(1)));
    assert_eq!(model.step(1).map(|item| item.id), Some(PlaylistItemId(2)));
    assert_eq!(model.current_id(), Some(PlaylistItemId(2)));
}

/// `set_shuffle(false)` restores insertion-order advancement (from
/// wherever the current sits in the list); the flag read-backs answer
/// what was set.
#[test]
fn fx10_a01_set_shuffle_false_restores_insertion_order() {
    let mut model = three_items();
    model.set_shuffle(true);
    assert_eq!(model.advance().map(|item| item.id), Some(PlaylistItemId(3)));
    assert_eq!(
        model.play_item(PlaylistItemId(1)).map(|item| item.id),
        Some(PlaylistItemId(1))
    );

    model.set_shuffle(false);
    assert!(!model.shuffle(), "the flag read-back answers false");
    assert_eq!(
        model.advance().map(|item| item.id),
        Some(PlaylistItemId(2)),
        "advancement is insertion order again — current(1) + 1"
    );
}

/// `play_item` marks the current and returns the whole item (id +
/// source + title round-trip); an absent id answers `None` and moves
/// nothing.
#[test]
fn fx10_a01_play_item_marks_current_and_refuses_absent() {
    let mut model = three_items();
    assert_eq!(model.play_item(PlaylistItemId(99)), None);
    assert_eq!(model.current_id(), None, "a refusal moves nothing");

    let played = model.play_item(PlaylistItemId(2));
    assert_eq!(played, Some(queue_item(2, "b")));
    assert_eq!(model.current(), Some(queue_item(2, "b")));
    assert_eq!(model.current_id(), Some(PlaylistItemId(2)));
    assert_eq!(
        model.items().get(1).map(|item| item.title.clone()),
        Some(Some("b".to_string()))
    );
}

/// `summary` is the §2.12 read-back (types.rs:746-755): count,
/// current, shuffle, repeat — the flags answered after mutation.
#[test]
fn fx10_a01_summary_read_backs() {
    let mut model = three_items();
    assert_eq!(
        model.summary(),
        PlaylistSummary {
            item_count: 3,
            current: None,
            shuffle: false,
            repeat: RepeatMode::Off,
        }
    );

    assert_eq!(
        model.play_item(PlaylistItemId(1)).map(|item| item.id),
        Some(PlaylistItemId(1))
    );
    model.set_shuffle(true);
    model.set_repeat(RepeatMode::One);
    assert_eq!(
        model.summary(),
        PlaylistSummary {
            item_count: 3,
            current: Some(PlaylistItemId(1)),
            shuffle: true,
            repeat: RepeatMode::One,
        }
    );
}

/// The empty queue answers honest `None`s everywhere and a default
/// summary; remove/move refuse; an empty `enqueue_many` stays empty.
#[test]
fn fx10_a01_empty_queue_answers_honest_none() {
    let mut model = QueueModel::new();
    assert_eq!(model.advance(), None);
    assert_eq!(model.current(), None);
    assert_eq!(model.current_id(), None);
    assert_eq!(model.previous(TEN_SECONDS_NS * 6), None);
    assert_eq!(model.step(-1), None);
    assert!(!model.remove(PlaylistItemId(1)));
    assert!(!model.move_item(PlaylistItemId(1), 0));
    assert!(model.enqueue_many(Vec::new()).is_empty());
    assert_eq!(
        model.summary(),
        PlaylistSummary {
            item_count: 0,
            current: None,
            shuffle: false,
            repeat: RepeatMode::Off,
        }
    );
}
