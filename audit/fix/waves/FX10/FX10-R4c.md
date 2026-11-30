<!--FIXV1
agent: FX10-R4c
title: track-switch demux-walk starvation — retired/deselected tracks' interleaved packets never park the walk ahead of the newly-selected track's (dropped-by-policy, counted), and the watched limb's decode slice and end-of-stream drain are never parked by the consumer's audio backpressure
verdict: DONE
changed:
- crates/playback-engine/src/pipeline.rs
- crates/playback-engine/tests/fx10_r4c_track_switch_starvation.rs
tests:
- fx10_r4c_track_switch_completes_past_the_retired_limb_packets
evidence_read:
- audit/fix/RULES.md
- audit/fix/waves/FX10/FX10-R4a.md
- audit/fix/waves/FX10/FX10-R4b.md
- audit/fix/waves/FX10/FX10-A05.md
- crates/playback-engine/src/pipeline.rs
- crates/playback-engine/tests/fx10_r4c_track_switch_starvation.rs
- apps/cli/tests/fx10_a05_playback_verbs.rs
-->

# FX10-R4c — the track-switch walk-starvation fix

*Provenance: FX10-R4c landed the pipeline fix and wrote the regression
test but hit its deadline before fixing the test's three compile
errors and writing this report. FX10-R4d finished the leftovers: the
three constructor fixes (`TrackId(3)` → `TrackId::new(3)` at test
:458/:484/:508 — `TrackId`'s field is private, ids.rs:421) and this
report. The verdict below describes the landed R4c work.*

## Approach

R4a/R4b pinned and fixed the seek-shaped half of the walk starvation
(the M10-hold × demux-FIFO-park × eof-gate deadlock). R4c closes the
switch-shaped twin (the A05 shape, reproduced headless): on a
two-audio-track media whose first audio limb A has filled its queue
and parked the demux walk's single FIFO `pending` slot, a switch A → B
(`Pipeline::switch_limbs`, pipeline.rs:1783) retires A and installs
B's fresh limb — but the consumer's audio lane still holds A's staged
frames behind a park threshold only the host's time advance can drain
(a headless test's `ready_for(Audio)` probe stays false through the
verb's whole bounded wait). Two pre-fix gates then starve the switch
window forever:

- **the ring backpressure gate** in `decode_step`'s pop loop (card
  3.B3, doc 03 §8): `limb_kind == Audio && sink.hold.is_none() &&
  !consumer.ready_for(Audio)` parks B's decode slice — B's first
  frame never delivers, the window's watch on B never latches, and
  the `tracks.changed` terminal never fires;
- **the end-of-stream drain gate**: at EOS the same `ready_for(Audio)`
  term skips B's `Drained` flush, so `limb.drained` never latches and
  `can_never_deliver`'s drained term (pipeline.rs:1914-1916) can never
  rescue the window either.

The sibling observability gap: `push_packet` silently dropped the
packets of tracks with no live limb (deselected at open, or retired by
a later switch) — the walk advanced past them, but the bounded loss
was uncounted.

The landed fix (the eight FX10-R4c-marked sites):

1. **The bounded exemption** — an in-flight switch still watching a
   limb's first frame must not be parked by the consumer's audio
   backpressure. The window predicate `switch_watches`
   (:975-993, the FX10-R4c rationale in its doc at :982) is hoisted
   once per limb as `switch_watched` (:2329-2339 — read through the
   `window` field alone, before the sink's scope, so the limbs'
   `iter_mut` borrow stays disjoint and the sink's hold-slot borrow of
   the same window ends before the observation merge) and feeds the
   two gates:
   - the pop loop's ring gate (:2426-2441): the new `!switch_watched`
     conjunct — the watched limb's first delivery IS the switch
     window's completion fact, and a ring parked by the retired
     limb's own delivery would starve it forever;
   - the EOF-drain flush gate (:2540-2556): the new `|| switch_watched`
     disjunct — the drain is the window's completion path at
     end-of-stream (the flush's frames would be the watched limb's
     own first deliveries, else its `Drained` is the provably-never
     proof).
   The exemption is bounded to the window's own life: the watch is
   un-latched only until the first delivered frame, and the window
   ends with the switch's completion — so the consumer's real
   backpressure resumes the moment the window closes.
2. **The counted routing boundary** — the deselected/retired tracks'
   interleaved packets must never park the walk ahead of the
   newly-selected track's:
   - `push_packet` (:2230-2246): a packet for a track with no live
     limb is dropped by policy AND counted (saturating) into
     `seek_flush_stale` — the walk keeps advancing past them to the
     selected limb's packets;
   - the retire step in `switch_limbs` (:1857-1873): the retired
     track's held `pending` packet is counted into the same counter
     and dropped (`self.pending = None`) — it predates the mint (the
     function's own step-4 doc) and the new queue would refuse it as
     stale anyway;
   - the surface: the counter is drained into
     `SwitchOutcome::stale_frames_flushed` at the switch boundary
     (:1896, `take_seek_flush_stale`), which session.rs folds into
     `EngineStats::stale_frames_dropped` at the A/V switch boundary
     (session.rs:2176-2179) — a selection change's bounded, counted
     loss, never silent (the counter also drains at the seek
     boundaries it already served).

## Changes per file

`crates/playback-engine/src/pipeline.rs` (the eight FX10-R4c sites):

1. :783-787 — the `seek_flush_stale` field doc: the counter now also
   covers the demux routing boundary's drops (deselected at open, or
   retired by a later switch) and the retired limb's held `pending`
   packet — a selection change's bounded, counted loss, drained at
   every switch and seek boundary.
2. :975-993 — `switch_watches`' doc: gating a decode slice's audio
   backpressure on the un-latched watch is bounded to the window's own
   life (the FX10-R4c rationale at :982).
3. :1861-1873 — the retire step's held-`pending` count-and-drop.
4. :2230-2246 — `push_packet`'s no-live-limb branch: dropped by
   policy, counted into `seek_flush_stale`.
5. :2280-2295 — the `decode_step` doc: while a switch is in flight
   the slice (and its end-of-stream drain) is never parked by the
   consumer's audio backpressure for the watched limb.
6. :2329-2339 — the hoisted `switch_watched` fact.
7. :2426-2441 — the pop-loop ring gate's `!switch_watched` conjunct
   (with the rationale comment).
8. :2540-2556 — the EOF-drain flush gate's `|| switch_watched`
   disjunct (with the rationale comment).

`crates/playback-engine/tests/fx10_r4c_track_switch_starvation.rs`
(new, R4c): the regression below; FX10-R4d's three constructor fixes
at :458/:484/:508 (`TrackId::new(3)` — the compiler-suggested form;
`RequestId`'s and `Nanoseconds`' fields are public, so their literals
stand).

## Test design

`fx10_r4c_track_switch_completes_past_the_retired_limb_packets` —
engine-level through the real session path (`Engine::poll`), the
`fx10_r4_preroll_hold_starvation.rs` harness conventions copied
self-contained: a scripted non-seekable demuxer over a three-track
media (video id 1, audio A id 2 wired at open, audio B id 3
deselected at open — B's packets drop at the routing boundary while
the walk advances), one-frame-per-packet scripted decoders, a
`GatedCollector` whose `ready_for(Audio)` probe parks for the switch
window, `tiny_queues` (16 packets/queue, high watermark 12) and
`tiny_budget` (12 demux events/tick against 4 pops/limb) so A's dense
interleave (`GROUP = [1,2,2,2,2,3]`) fills its queue and parks the
walk's `pending` slot well before the media ends, and a frozen virtual
clock (`SharedNow` — deterministic, no sleeps).

The flow: prime to `Playing` and pin that the walk stands mid-media;
park the consumer's audio lane (the retired limb's staged frames);
switch A → B through the real class-A flow
(`set_audio_track(RequestId(70), Id { id: TrackId::new(3) })`); then
assert within a bounded 60-poll budget:

- the `tracks.changed` audio terminal arrives and carries
  `Some(TrackId::new(3))` — pre-fix this alone fails (the bounded
  loop ends with `terminal == None` and the test's `unreachable!`
  fires: the parked ring starved B's first delivery behind the
  retired limb's packets);
- the bounded loss is OBSERVABLE: `engine.stats().stale_frames_dropped
  > 0` (B's open-time routing drops plus the retired limb's held
  `pending` packet — pre-fix a silent drop, the count read zero);
- the demux cursor advanced past the retired track's interleaved
  packets, and B's frames delivered through the parked consumer.

Then the symmetric deselect (B → none, `RequestId(71)`) completes
immediately with a `None` terminal; the consumer un-parks (the host's
advance stand-in), the session drains to `Ended` within 400 polls, the
cursor reaches the media's end (the walk passed the two deselected
tracks' remaining packets all the way to end-of-stream), the drop
count grew past the switch-boundary reading, and the video limb kept
delivering throughout both switches.

## Acceptance vs FIX-PLAN

The R4 chain is the orchestrator's remedial continuation of R4a's
diagnosis (no FIX-PLAN row names R4c); acceptance is against the
assigned scope, and the pinned seam is closed at both exits:

- **the walk starvation** — the ring gate that parks the watched
  limb's decode slice and the EOS-drain gate that parks its `Drained`
  flush are both exempted for the watched limb, bounded to the
  window's own life (the exact two sites the A05-shape stall needs);
- **the observability requirement** — the deselected/retired tracks'
  interleaved packets never park the walk ahead of the
  newly-selected track's (dropped-by-policy at `push_packet`), and
  the bounded loss is counted and surfaced through the existing
  `seek_flush_stale` → `SwitchOutcome::stale_frames_flushed` →
  `EngineStats::stale_frames_dropped` wiring (zero session.rs
  changes — the fold at :2176-2179 was already there);
- **no public API change, no new dependencies, no TODO/FIXME, no
  unwrap/unsafe**; D-1 preserved (the `switch_watched` fact is a
  borrow of the window, the counts are saturating integer adds);
- the fix composes with R4b's parked-walk hold exemption in the same
  `decode_step` (the two starvation classes share the walk's single
  `pending` slot, not the gates).

## Risks & followups

1. **The exemption feeds a parked ring during the switch window**: a
   genuinely slow consumer takes the watched limb's first-frame burst
   (bounded by `packets_per_limb` pops and `flush_calls_per_limb`
   flush calls per tick) through a ring it would otherwise
   backpressure — the frames land in the consumer's own bounded ring,
   and the window's completion restores the gate; the alternative
   (parking) was the forever-stall.
2. **One counter, three drop families**: `stale_frames_dropped` now
   folds the seek/switch flush stales, the routing-boundary packet
   drops, and the retired limb's held `pending` packet — coarse but
   never silent; a future observability pass could split them (the
   field's doc at :777-787 already names the three).
3. **The compile fixes are R4d's, not R4c's**: the central run is
   the arbiter that the test now builds and passes — the constructor
   form was the compiler's own suggestion, and `RequestId`'s field is
   public (envelope.rs:27), so no other literal in the file needed
   the same treatment.
4. **Headless geometry**: the parked `ready_for` stand-in models the
   null device ring's park threshold; a real host's pump drains the
   ring on its own advance, so the fixture accelerates what a stalled
   host could still do — the fix removes the forever-term either way.
