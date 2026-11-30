<!--FIXV1
agent: FX10-R4b
title: pre-roll hold-full parking starves the sibling limb behind the walk's single pending slot — the parked-walk drain (pop-and-count-discard, surfaced through the pre-roll discard counter) unblocks the seek terminal
verdict: DONE
changed:
- crates/playback-engine/src/pipeline.rs
- crates/playback-engine/tests/fx10_r4_preroll_hold_starvation.rs
tests:
- fx10_r4_two_limb_seek_completes_when_the_audio_hold_fills_first
evidence_read:
- audit/fix/waves/FX10/FX10-R4a.md
- audit/fix/RULES.md
- audit/files/crates/playback-engine/src/pipeline.rs.audit.md
- crates/playback-engine/tests/seek_flow.rs
- apps/cli/tests/fx10_a04_media_navigation_verbs.rs
-->

# FX10-R4b — the pre-roll hold-full parking fix

## Approach

R4a pinned the seam: `Pipeline::decode_step`'s hold-full break
(pipeline.rs:2324-2326, and the EOF-drain twin at :2453-2455) parks a
limb's queue when the M10 seek hold is at capacity. On a two-limb
media, that parking is the deadlock's root: the audio limb's hold
fills (its own delivery, `saw` latched), its queue stops draining, the
demux walk parks its single FIFO `pending` slot on the full audio
queue and never advances, so the video limb's post-reanchor packets
ride forever behind the parked packet, `EndOfStream` is never reached,
`can_never_deliver`'s eof term stays false, `seek_preroll` stays
`NotReady`, and the terminal never fires. Single-limb sessions have no
sibling queue to starve, which is why they succeed.

The fix applies exactly the hold's own documented overflow semantics
("dropped and counted, never buffered unboundedly") to the one state
where parking contradicts them:

- **The pre-pop gate (the true runtime site)** now breaks only when
  the demux walk is **not** parked on this limb's queue — i.e. only
  when parking the slice is harmless to the walk. When the walk's
  `pending` slot holds THIS limb's packet (the exact starvation fact),
  the slice keeps popping: the decoded frames past the hold's cap are
  refused by `PrerollHoldSlot::push`, **dropped and counted** into the
  pre-roll discard counter, and the decode step continues. The queue
  drains, the re-offer next tick succeeds, the walk keeps feeding the
  sibling limb, eof can latch, and the terminal can fire.
- **The EOF-drain twin** no longer breaks at a full hold at all: the
  flush runs through the cap — its frames are refused and counted —
  because parking the drain would leave `limb.drained` unlatched and
  the eof-gated completions (`can_never_deliver`'s rescue,
  end-of-media) dishonest forever (a full hold proves delivery, never
  that the media ended).
- **The count is observable through the existing counters**: the
  refusal branch in `LimbSink::accept` moved from `stale_dropped`
  (which fed `report.stale_frames` — a mislabel) to a new
  `hold_discarded` field, which `decode_step` folds into
  `Pipeline::preroll_discarded`. That counter is the one
  `session.rs` already drains at every seek-path boundary
  (`take_preroll_discarded` / `fold_preroll_discards`, :2590 at the
  terminal), so the discard surfaces in
  `EngineStats::preroll_frames_discarded` with **zero session.rs
  changes** (no ownership drift — the counter wiring the task feared
  forced a session.rs touch was already present).

One deliberate calibration (drift-note, within the seam): the task's
fix text reads as "always pop-and-discard at cap". Applied
unconditionally it would have **broken three green seek_flow oracles**
(`preroll_frames_discarded == 0` on the happy slow-prime path
seek_flow.rs:1601, `== 3` on stop-mid-preroll :1731/:1743, `== 0` on
the damaged pre-roll :1818) because the happy path's second audio
slice pops one frame past the cap before the terminal. The gate is
therefore the precise starvation condition — pop-and-discard **only
while the walk is parked on this limb's queue** — which keeps every
existing count oracle intact (in those fixtures the walk never parks
mid-pre-roll) while fully breaking the deadlock (the pre-fix stall
*requires* the park; wherever it forms, the drain now engages).

Presentation correctness is preserved: the discarded frames never
reach the consumer (the sink routes them to the hold, which refuses at
cap; nothing presents against the frozen clock — the M10 invariant),
they are pre-roll of a pending seek, not live frames. D-1 preserved:
no new Vec per tick (the hold keeps its pre-allocated capacity; the
discard is a u32 saturating count; the popped packets are consumed by
the decoder as before).

## Changes per file

`crates/playback-engine/src/pipeline.rs` (the only source file
touched):

1. `decode_step`'s pre-pop gate (:2350-2352):
   `if sink.hold_is_full() { break; }` →
   `if sink.hold_is_full() && !self.pending.as_ref().is_some_and(|parked| parked.track == track_id) { break; }`,
   with the FX10-R4 rationale in the preceding comment.
2. `decode_step`'s EOF-drain flush loop (:2483-2484): the
   `if sink.hold_is_full() { break; }` removed — the flush runs
   through the cap; comment updated (the old "The same hold
   backpressure applies" doc line is gone with it).
3. `LimbSink::accept` (:2730-2732): the hold-refusal branch counts
   into the new `hold_discarded` field instead of `stale_dropped`
   (the branch was previously reachable only via a single decode
   call's burst past the whole slice — effectively dead in the suites;
   no existing oracle reads it through `stale_frames`).
4. `LimbSink` struct: new field `hold_discarded: u32` (doc'd); all
   four construction sites (seek_flush live :1281, seek_flush cached
   :1329, switch retire :1800, decode_step :2321) init it to 0.
5. `decode_step` merge (:2533-2536): the hoisted
   `sink_hold_discarded` folds into `self.preroll_discarded`
   (saturating), after `report.stale_frames`.
6. Doc comments kept honest (the task's quoted authority): the hold's
   struct doc (:867-878), the `preroll_discarded` field doc
   (:769-775), the `decode_step` doc (:2240-2248), and
   `PrerollHoldSlot::push`'s reachability doc (:2693-2698).

No public API change; no new dependencies; no TODO/FIXME; no
unwrap/unsafe added; rustfmt clean (edition 2024).

`crates/playback-engine/tests/fx10_r4_preroll_hold_starvation.rs` (new
file): the regression below.

## Test design

`fx10_r4_two_limb_seek_completes_when_the_audio_hold_fills_first` in
`crates/playback-engine/tests/fx10_r4_preroll_hold_starvation.rs` —
engine-level, through the real session path (`Engine::poll`), built on
the seek_flow.rs harness conventions copied self-contained (a
**seekable** scripted demuxer with compute-then-commit reanchor, the
immediate + `DelayedDecoder` scripted decoders, the collecting sink, a
virtual clock, `tiny_queues`/`tiny_budget`) — only already-present
dev-deps.

The fixture reproduces the stall class deterministically: two limbs
(video id 1, audio id 2, interleaved v@a ms), `packets_per_limb = 4`
so the pre-roll hold's cap is 4 (session.rs:2040's
`max(packets_per_limb, 1)`), demux budget 12 events/tick, queue caps
16 — the audio hold fills on the second post-seek slice while the
video limb's `DelayedDecoder` swallows its first **40** post-seek
packets, far more than the parked walk can ever deliver (traced
pre-fix: the walk freezes after ~21-24 video packets — the audio queue
parks the `pending` slot and the video limb starves behind it; the
seek can never ready). Assertions:

- the `Seeked` terminal **arrives** within a bounded poll budget (the
  verb's bounded wait made loud) — this alone fails pre-fix (the
  loop's `unreachable!` fires: the full audio hold starved the video
  limb behind the walk's parked packet);
- zero presentations between accept and terminal (M10 holds), zero
  `SeekFailed` (no fabricated failures);
- the terminal is `(Generation(1), 100 ms requested, 101 ms actual)` —
  the first audio frame's own timestamp, the step-6 landing truth —
  and the clock re-anchored on it (`.anchor().media.ticks`);
- the bounded loss is **observable**: `engine.stats()
  .preroll_frames_discarded > 0` (the cap-overflow drain counted,
  never silent — the task's observability requirement);
- the session drains to `Ended` and playback continues past the
  release (the EOF-drain twin no longer parks either), with exactly
  one terminal, ever.

## Acceptance vs the diagnosis

- **The pinned seam is fixed at both exits**: the pre-pop gate (the
  true runtime site for the M10-hold × demux-FIFO-park × eof-gate
  cycle) and the EOF-drain twin (R4a's "another exit of the same
  cycle" — `drained` unlatching at EOS with a full hold).
- **Pop-and-count-discard, observable**: the discards ride
  `preroll_discarded` → the existing `take_preroll_discarded` /
  `fold_preroll_discards` → `EngineStats::preroll_frames_discarded`
  (surfaced at the terminal, session.rs:2590).
- **Preservation**: presentation (nothing presents against the frozen
  clock — the discarded frames never reach the consumer), D-1 (no new
  per-tick Vec; existing scratch and counters reused), the seek window
  gate / `can_never_deliver` / session emission / demux / host all
  untouched.
- **Why single-limb sessions succeed** (R4a's reasoning) is unchanged
  and now explained end-to-end: with one limb there is no sibling
  queue behind the parked packet, and the eof-rescue path still works.
- R4a's honest caveat is inherited: the static walk of the pinned
  regions *completes* the CLI fixture's seek on the first post-accept
  tick, so the fixture's actual runtime trigger may sit one layer
  outside the pinned regions (accept-pump/terminal surfacing). This
  fix removes the pinned regions' only in-scope never-cycle; whether
  the CLI tests recover can only be confirmed by the orchestrator's
  central run.

## Risks & followups

1. **The CLI fixture's stall may have a second contributor outside the
   pinned regions** (R4a's own discriminator): if both limbs' `saw`
   latch on `mp4_chapters.mp4` at runtime, the terminal loss is at
   the accept-pump/outbox seam and this fix alone will not turn the
   a04 tests green — the central test run is the arbiter; R4a's
   suggested one-line instrumentation (per-limb saw/hold/queue/pending
   at the end of `decode_step` for the first ~4 post-accept ticks)
   remains the fastest discriminator if they stay red.
2. **Happy-path count oracles**: the parked-walk-only gate was chosen
   specifically so seek_flow's `preroll_frames_discarded == 0/== 3`
   oracles and source_swap's `frames_delivered == sink.frames`
   equality stay exact (traced: in those fixtures the walk never parks
   mid-pre-roll, so no discards occur); if a sibling agent edits those
   fixtures' budgets the numbers should be re-derived, not trusted.
3. **Bounded loss semantics**: while the walk is parked on a full-hold
   limb, that limb's pre-roll frames past the cap are dropped (e.g.
   ~30 audio frames in the regression fixture) — observable in the
   discard totals, and the post-terminal presentation resumes from the
   surviving residents (a deliberate gap, the documented overflow
   policy). The EOF-drain twin can likewise discard a decoder's
   flush residue at EOS with a full hold (bounded by
   `flush_calls_per_limb`, counted the same way).
4. `report.frames` still counts refused frames (the pre-existing
   burst-backstop behavior of `LimbSink::accept`), and
   `fold_preroll_discards` subtracts them back out of
   `frames_delivered` — coherent, but a future counter audit should
   keep the two halves together.
5. **R12 bookkeeping** — orchestrator-supervised report fix, not a code
   change: the changed-list originally omitted the regression test
   file; restored (the FX9-R6 precedent).
