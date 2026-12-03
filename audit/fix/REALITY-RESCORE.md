# REALITY-RESCORE — the FX11 re-score at the Phase-3 exit (Devil-Fix waves FX1–FX11)

| Field | Value |
|---|---|
| Auditor | FX11-A04 (the Phase-3-exit REAL% re-score — row FX11-A01's PHASE 2; FIX-PLAN §7 Phase-3-exit measurement; the FX9-A08 precedent's successor edition — the FX9 PRIME edition's record is preserved in git history + `audit/fix/waves/FX9/FX9-A08.md`, per the precedent's own convention) |
| Date | 2026-11-30 |
| Scope | ALL 252 rows of `docs/feature-matrix.toml`, re-scored with the SAME verdict buckets, denominator and rules as `audit/final/REALITY-SCORE.md` (§1/§2), the FX7 interim (2026-11-26) and the FX9 PRIME edition (2026-11-27) — measuring what the FX10 playlist/queue/chapter/bookmark/verb lane (FX10-A01..A09, 23 reports, all DONE — rg-verified this session), the FX10-A06 persistence keys, the FX10-A07 HEVC keep-refusing decision and the FX11-A01 Phase-3-exit matrix re-statement sweep (22 rows re-stated, dated 2026-11-30, tomllib oracle green after every batch) actually delivered |
| Headline metric | **REAL% = 90 / 252 = 35.71%** (floor 35% — no rounding up) |
| Previous | 71 / 252 = 28.17% (floor 28%, FX9-A08 PRIME, 2026-11-27); 52 / 252 = 20.63% (floor 20%, FX7-A03, 2026-11-26); 49 / 252 = 19.44% (floor 19%, original audit, 2026-11-24) |
| Re-score position | end of **Phase 3** — the FX10/FX11 diffs are committed (through 2272598a) and centrally verified 2026-11-29: `cargo build --workspace` exit 0; full `cargo test --workspace` exit 0 with **363 test-result-ok suites (all `fx10_*` suites included)**; `schema-gen --check` OK (129 entries); the ui settings:check OK; the status-truth gate OK (47 wired verbs) — the orchestrator's central verification, trusted per the FX7 §8.3 parallel-honesty convention (committed + centrally verified, not an in-flight promise) |
| Commands run this session | `python3` bucket arithmetic over the 19-row flip ledger (§4 — snippet + output verbatim) + the FULL verdict-chain script (`/tmp/fx11_a04_rescore.py`: original Appendix A's 252 rows → FX7's 4 flips → FX9's 45 flips → FX11's 19, every step asserted against the published editions — green); `python3 /tmp/fx11_a04_structural.py` (the FX8-A03/FX9-A07/FX11-A01 tomllib structural oracle re-run post-sweep: 252 rows, frozen vocabulary — OK); `bash scripts/quality/status_truth_check.sh` → "status-truth: OK", exit 0; `rg` re-derivation of EVERY flip's evidence anchor against the MOUNTED tree (the SERVED enumeration re-counted by script = 47 ids exactly; the 22 wired booleans re-read from the committed status-truth; queue.rs / playlist_files.rs / media_lane.rs / playback_lane.rs / host.rs / help.rs anchors re-read; all eight `fx10_*` test files' test-fn names rg-enumerated; the UI dispatch surfaces re-read; the 8 seed keys re-located; the events_contract.rs:1681 marker re-read); Read-grounding of the six verdict sources + the FX11-A01 sweep report + the FX10-A04/A05 machine blocks + FX7-A03 |
| Interlock | FX11-A02 (the FIX-PLAN §7 measured trajectory row) and FX11-A03 (the closing report) read THIS headline: **90 / 252 = 35.71% → floor 35%**; the trajectory line is 19.44% → 20.63% (FX7-A03) → 28.17% (FX9-A08) → 35.71% (FX11-A04) |

---

## 1. Method recap — same buckets, same denominator, same rules

The original methodology (`audit/final/REALITY-SCORE.md` §1/§2) is preserved
verbatim — the buckets, their canonical meanings, and the 252-row denominator:

| Verdict | Meaning (canonical, unchanged) |
|---|---|
| **REAL** | Row claims implemented/partial AND the claimed feature was executed working (linux lane; orchestrator baseline, ledger-run, or centrally verified wave evidence) |
| ACCURATE-ABSENT | Row claims not_started/blocked/unsupported and the claim is TRUE — the matrix telling the truth about MISSING features. NOT REAL |
| SHALLOW | Claims a working subset; only a happy-path/data/editor shell works; core refused, unexecuted, or unreachable |
| UNDERSTATED | Row says not_started/"no work yet" while real code has landed (the anti-inflation lie direction) |
| UNREACHABLE | Real, tested library code that NO shipped entry point links/calls |
| FALSE | Status/claim contradicts the code (inflated or misclassified) |
| REAL-UNPROVEN | Genuine code, could not execute (TLS handshake, real-device audio, sandbox/platform blocks) |

Rules that bind this re-score (from the original §2, restated): **R2** truthful
absence is NOT REAL; **R3** real code with no shipped consumer is UNREACHABLE,
never REAL; **R6** an honest-*partial* row whose claimed subset is executed
working counts as REAL; **R7** one verdict per row, linux-executed basis —
hardware/Windows-dependent rows stay REAL-UNPROVEN and never count REAL; win/mac
unproven cells are notes, not extra rows. Honesty rule (FIX-PLAN §7): floor,
never round up, re-measured — not promised.

**The two evidence-standard notes, stated:**

1. The FX10 executions are the orchestrator's **central verification of
   2026-11-29** (all green, the committed wave through 2272598a):
   `apps/cli/tests/fx10_a01_queue_model.rs` (17 `#[test]`), `fx10_a03_playlist_host_verbs.rs`
   (11), `fx10_a04_media_navigation_verbs.rs` (8), `fx10_a05_playback_verbs.rs` (8),
   `fx10_a02_chapter_harvest.rs` (3), `fx10_a08_dispatch_registrar.rs` (3),
   `fx10_a09_playlist_file_load.rs` (2) — all inside the 363 test-result-ok
   workspace suites; `crates/settings-schema/tests/fx10_a06_settings_keys.rs` (5,
   the drift-tie oracle) likewise; schema-gen --check OK (129 entries); the ui
   settings:check OK; the status-truth gate OK (47 wired verbs). Every test-fn
   name cited in §2 was rg-enumerated from the actual files this session.
2. **THIS run has the MOUNTED tree** — the FX9-A08 §8.1 environment note,
   inverted and continued: the FX9 *draft's* degraded run lacked the worktree;
   the FX9 PRIME re-run had it; this run has it too and every anchor cited in
   §2/§3 was re-derived by rg against the tree this session, never inherited
   from the TSV or the sweep's prose. The two quality gates were also re-run
   locally: `status_truth_check.sh` OK (exit 0, re-run by this session) and the
   post-sweep structural oracle OK (252 rows, frozen vocabulary).

Per the FX7 §8.3 parallel-honesty convention the FX11 flips are counted because
the wave is **committed and centrally verified** — not a parallel in-flight
promise — and the FX11-A01 sweep's matrix layer (dated 2026-11-30 markers, 22
rows) is in-tree and tomllib-oracle-green, so the verdict layer and the matrix
layer describe the same tree.

---

## 2. The flip ledger — 19 rows change verdict, ALL of them to REAL

### 2.1 The playlist-format family (077/078/079): UNREACHABLE → REAL (3 rows)

The original UNREACHABLE-4 playlist class, minus cue (082 — §3 below). All three
now have: a real library (the `playlists` crate, finally consumed —
`apps/cli/Cargo.toml:63` `playlists = { path = "../../crates/playlists" }`),
a **shipped consumer lane** (`apps/cli/src/playlist_files.rs:140`
`parse_classified` behind `playlist.load` AND the open lane's playlist-first
branch — `lumen open playlist.m3u` populates the host queue), **served verbs**
(`playlist.load`/`playlist.save` SERVED at `dispatch.rs:51`, wired=true), and
**green end-to-end oracles** (the central verification, 2026-11-29). All anchors
rg-verified in-tree this session.

| Row | id | Old → New | The substance that flipped (evidence anchor, re-derived) |
|---|---|---|---|
| 077 | plfmt-m3u-m3u8 | UNREACHABLE → **REAL** | `parse_classified`'s m3u arm (`playlist_files.rs:155`, `playlists::parse_bytes`) behind the served `playlist.load` + the open lane; the host queue field (`host.rs:218`) + `QueueModel` populate. Oracles: `fx10_a09_machine_mode_open_loads_the_crafted_m3u_into_the_queue` + `fx10_a03_open_playlist_file_lane_plays_item_one`. Row stays honest-partial (media-playlist subset; master playlists `EXT-X-STREAM-INF` Phase 6, KEY/MAP recorded-not-resolved) — R6. |
| 078 | plfmt-pls | UNREACHABLE → **REAL** | The pls arm (`playlist_files.rs:159`, `parse_pls_bytes`) on the same served lane, executed by the same machine-mode suite. Parse is the row's whole claim (status implemented ×3) — the sweep's own reading, re-derived and agreed. |
| 079 | plfmt-xspf | UNREACHABLE → **REAL** | The xspf arm (`playlist_files.rs:163`, `parse_xspf_bytes`) — the PARSE half consumer-served and executed (`fx10_a09_machine_mode_playlist_load_answers_the_typed_refusals` + the load suite). The WRITE half honestly refuses typed: `host.rs:2278` `playlist_save`, the Xspf arm at `:2330-2334` — "no XSPF writer exists (the parse half only…)" — the FX10-A03 do-not-fabricate decision, pinned by `fx10_a03_save_m3u8_and_json_with_the_xspf_refusal`. Honest-partial (the sweep demoted the status implemented→partial for exactly this) — R6. |

### 2.2 The queue family (136/137/138): UNREACHABLE → REAL (3 rows)

| Row | id | Old → New | The substance that flipped (evidence anchor, re-derived) |
|---|---|---|---|
| 136 | plfeat-queue-model | UNREACHABLE → **REAL** | `queue.rs:84-330` — `QueueItem` (:84) / `QueueModel` (:97), one-based never-reused ids, enqueue (:131) / enqueue-many (:148) / remove / move_item / clear / play_item (:219), the repeat-one + shuffle-walk semantics; the host queue field (`host.rs:218`) + the Ended-edge auto-advance (`ended_edge_advanced` :227, `auto_advance_at_end` :2476, the advance calls :505/:583); the 13 SERVED playlist verbs (all wired=true in the committed status-truth — re-read this session); the UI drag-reorder + play-next/later ride the served `playlist.move` (`PlaylistPanel.tsx:164/:357/:362`). Oracles: `fx10_a01_queue_model.rs` 17/17 (ids/reuse, remove-succession, shuffle determinism, repeat-one both flags, step offsets, summary read-backs) + `fx10_a03` 11/11 (incl. `fx10_a03_auto_advance_at_the_ended_edge`, `fx10_a03_clear_empties_the_queue_and_the_ended_edge_stops`). R7's cells-as-notes (win/mac = same pure-Rust code, linux-executed, CI 3-OS pending). |
| 137 | plfeat-repeat-loop-shuffle | UNREACHABLE → **REAL** | `set_shuffle` (`queue.rs:195`) / `set_repeat` (:206, RepeatMode off/one/all); the served `playlist.set-shuffle`/`set-repeat`; the canvas Playback ▸ + panel toggles dispatch them; executed by the fx10_a01 repeat/shuffle-walk tests + `fx10_a03_machine_mode_playlist_chain`. NO argv `--shuffle` exists (rg over `apps/cli/src` = 0 — the sweep's false-claim catch, re-verified) — the settings seeds `playback.shuffle`/`playback.repeat-mode` are the honest carriers. The r/l GUI hotkey seeds stay seed-only — the standing desktop-tauri limitation. |
| 138 | plfeat-save-load | UNREACHABLE → **REAL** | SAVE: m3u8/m3u + json via `playlist_save` (`host.rs:2278`, round-tripped in-test through a real `playlist.load`); LOAD: m3u/pls/xspf via `playlist_files.rs`; both verbs wired=true, executed (`fx10_a03_save_m3u8_and_json_with_the_xspf_refusal`, `fx10_a03_load_appends_or_replaces`, `fx10_a09`). Honest delimits, the anti-inflation reading (the sweep's call, re-derived and agreed): the XSPF write half REFUSES typed (079's own honest-partial), CUE refuses typed (the Phase-4 music-file lane), HTML export not claimed — partial status, R6 REAL on the executed save/load subset. |

### 2.3 The playback verb families (105/106/108/109/110): SHALLOW → REAL (5 rows)

Every FX9/FX8-era SHALLOW's cited cause was the same: the verb the surface
dispatches was `wired=false` in every shipped host. FX10-A04/A05/A08 served
them (SERVED at `dispatch.rs:51` — the 47-id enumeration re-counted by script
this session; the wired booleans re-read from the committed, gate-green
status-truth), and the machine-mode oracles ran green in the central
verification.

| Row | id | Old → New | The substance that flipped (evidence anchor, re-derived) |
|---|---|---|---|
| 105 | playback-frame-step | SHALLOW → **REAL** | `playback_step_frame` (`playback_lane.rs:131` — auto-pause first, the real frame period from TrackFact.frame_ns with the 24 fps fallback, the signed Relative seek through `dispatch_seek`); `playback.step-frame` SERVED. Oracles: `fx10_a05_step_frame_auto_pauses_and_parks_at_the_keyframe_safe_landing` + `fx10_a05_step_frame_moves_one_frame_period_on_a_fine_keyframe_grid` + machine mode (both directions, previous negated). Delimits: keyframe-safe landing, ms-granularity quantization, the ,/. seeds seed-only — partial status, R6. |
| 106 | playback-track-switch | SHALLOW → **REAL** | The FX9 §3 note's own cure condition, re-derived and MET: all three track-select kinds serve — subtitle (FX9, `tracks.set-subtitle-track`), A/V (FX10-A05: `tracks_set_video_track` `playback_lane.rs:163` / `tracks_set_audio_track` :181, the seven-step SelectVideo/SelectAudio switch flows with the engine's typed TrackNotFound, deselect/disable included), the registrar arms (FX10-A08). Oracle: `fx10_a05_track_selection_switches_through_the_real_engine_flow` + machine mode. Delimits: the b/v cycles stay keymap recipes (seed-only in the GUI); the drain-side tracks.list flag mirror exists for the subtitle kind alone. The one lane (FX9's "claim surface is track switching generally") objection is cured — the whole claim surface serves. |
| 108 | playback-chapter-title | SHALLOW → **REAL** | The FX10-A02 harvest (facts.chapters — the MP4/MKV harvests through ONE shared wire conversion, the other nine families answer the honest empty list; `host.rs:1186-1212` the set-chapter resolution via `playback_engine::chapter_target` to the absolute ns) + the served `media.get/set-chapter` (`media_lane.rs:111/:136`) + the argv seek-chapter grammar. Oracles: `fx10_a02_mp4_chapters_fixture_flows_three_titled_chapters_in_movie_order` + `fx10_a02_mkv_crafted_chapters_flow_through_the_real_open_path` + `fx10_a04_get_chapters_answers_the_three_titled_chapters` + `fx10_a04_set_chapter_seeks_with_the_completed_terminal_at_the_chapter_start`. Delimits: no one-shot next/prev verb (composes through set-chapter + the seek grammar); title/SID disc-gated (Q6) — partial status, R6. |
| 109 | playback-bookmarks | SHALLOW → **REAL** | The served `media.get/add/remove-bookmark` (`media_lane.rs:173/:190/:214` — add answers the created BookmarkAdded row with the assigned id; remove answers the UPDATED list; negative time typed InvalidArgument; the per-media lifetime reset) + the MediaLane. Oracles: `fx10_a04_bookmark_crud_reads_back_ids_and_the_updated_list` + `fx10_a04_bookmark_lifetime_resets_on_close_and_reopen` + machine-mode payloads. Delimits: the set/play-bookmark-N slot hotkeys (1–10) remain the row's open half; no clear verb — partial status, R6. |
| 110 | playback-snapshot | SHALLOW → **REAL** | `video_take_screenshot` (`playback_lane.rs:207` — the session/video-limb gates, the explicit path or the `video.screenshot-dir` setting (typed refusal when unset), the bounded wait for a presented frame, the renderer's byte-stable stored-deflate PNG) + the completion event `EventKind::VideoScreenshotSaved` (:282). Oracles: `fx10_a05_take_screenshot_writes_the_png_and_records_the_event` (PNG signature, IHDR dims, exactly one event) + the two refusal tests + the NDJSON machine-mode event. The FX8-era "[PROPOSAL] no-pixel-readback-seam" claim is DOUBLY disproven in-tree (the renderer readback seam AND the written file) — re-derived. Delimits: v1 PNG only (jpg/tiff refuse typed); Shift+S seed-only. The stale `events_contract.rs:1681` #[ignore] marker wording vs this landed lane is recorded as a §8.3-style tension — a doc note, NEVER a .rs edit. |

### 2.4 The dialog + menu family (210/221/222/223/224/225/233): SHALLOW → REAL (7 rows)

Each FX9 verdict's own cited cause — an unserved playlist/bookmark/track verb
the surface dispatches — is cured by SERVED. Row 210 is this run's own
re-derivation beyond the assignment's ~18-row checklist (the FX9-A08 §8.4
pre-committed-check style: the re-score resolves it with its arithmetic, §8.3).

| Row | id | Old → New | The substance that flipped (evidence anchor, re-derived) |
|---|---|---|---|
| 210 | ui-dialog-bookmarks | SHALLOW → **REAL** | The FX9 SHALLOW's cited cause — "media.*-bookmark unserved in every shipped host; jump-only" — is CURED: the dialog dispatches the full CRUD wire flow (`BookmarksDialog.tsx:5-13`: mount → `media.get-bookmarks`, create → `media.add-bookmark` with the engine-reported position, delete → `media.remove-bookmark`; jump → `playback.seek`), the three verbs are SERVED and wired=true, and the backend is linux-executed (`fx10_a04_bookmark_crud_reads_back_ids_and_the_updated_list` + machine mode). The dialog's own vitest asserts the CRUD dispatches (BookmarksDialog.test.tsx — green in the FX9 central UI run 143 files/1744 tests; the file is FX10-untouched, rg-verified — no fx10 marker, no FX10 report lists it). Delimits: no clear verb; the slot-hotkey remainder rides row 109 — partial-class honest subset, R6. |
| 221 | menu-playback-transport | SHALLOW → **REAL** | The transport rows' `playlist.prev`/`playlist.next` and the Playback ▸ shuffle/repeat verbs are SERVED and linux-executed (`fx10_a03_prev_skip_and_their_boundaries` + `fx10_a03_machine_mode_playlist_chain`); the canvas menu's Prev/Next rows dispatch them gated only on the empty queue — `PlayerScreen.tsx:307` `canvasMenuEntries`, `:328` `queueEmpty`, `:357-367` the rows. The FX8-era AppShell-menubar citation was stale (the menubar is gone — `AppShell.tsx:35`); the sweep corrected the evidence. Delimit: the Speed ▸ submenu remains absent — partial status, R6. |
| 222 | menu-playback-navigation | SHALLOW → **REAL** | The chapter verbs behind the tab are SERVED and the harvest is real (§2.3's 108 anchors); machine mode answers the three titled rows, zero unsupported-for-host. Delimits: no Title ▸/Program ▸/Navigation ▸ entries exist (disc-gated, Q6) — partial status, R6. |
| 223 | menu-playback-bookmarks | SHALLOW → **REAL** | The bookmark verbs the dialog family dispatches are SERVED and linux-executed (the CRUD read-backs, the typed refusals, the per-media lifetime; FX10-A04) — the FX9 §8.3-recorded "status implemented vs verdict SHALLOW" tension resolves in the honest direction now. The slot-hotkey remainder stays row 109's open half. |
| 224 | menu-audio | SHALLOW → **REAL** | The dispatched `tracks.set-audio-track` is SERVED and linux-executed (FX10-A05; §2.3's 106 anchors). Delimits unchanged: Audio Device ▸ / Stereo Mode ▸ / Visualizations ▸ remain absent (their own rows); the b/Shift+A cycles stay seed-only — partial status, R6. |
| 225 | menu-video-display | SHALLOW → **REAL** | The dispatched `tracks.set-video-track` is SERVED and linux-executed (FX10-A05, the switch + deselect). Delimits unchanged: Always on Top / Zoom ▸ remain absent; the f hotkey stays seed-only — partial status, R6. |
| 233 | menu-context-playlist | SHALLOW → **REAL** | The FX9-A08 §8.4c demotion's cited cause is CURED: the queue-row menu's headline Play dispatches the SERVED `playlist.play-item` and its Shuffle/Repeat the SERVED `set-shuffle`/`set-repeat` (`PlaylistPanel.tsx:20` doc + :398-409), all linux-executed (FX10-A03/A08); the file-row Play remains the honest-disabled pattern (`PlaylistScreen.tsx:573` — the file-row class's own gate). Status implemented ×3. |

### 2.5 The picker (211): UNDERSTATED → REAL (1 row)

| Row | id | Old → New | The substance that flipped (evidence anchor, re-derived) |
|---|---|---|---|
| 211 | ui-dialog-subtitle-add | UNDERSTATED → **REAL** | The FX9 §6 pending item resolved: the sweep re-stated the row implemented ×3 — FX9-A06's picker in-tree and green (the 8 test fns enumerated in the row: the add-file dispatch with the catalog payload, the sidecar rows, the selection radio, the typed-refusal surfacing, the no-context degradation, the canvas submenu) and the dispatched `subtitle.add-file` SERVED (the FX9 lane). The FX9's own "substance is REAL-grade the moment the row is re-stated" reading, re-derived and landed. |

---

## 3. Substance-improved or re-checked rows that do NOT flip (no inflation)

| Row(s) | Verdict (unchanged) | Why it does not flip |
|---|---|---|
| 082 plfmt-cue | UNREACHABLE | **The deliberate judgment, both readings recorded, resolved per R3's letter:** (a) the parser is real and tested (cue.rs, the 5.O2 card: 3 handcrafted AC sheets, zero-gap joins, 13 typed warnings, 4600-track stress — the library half); (b) the SHIPPED lane refuses typed CUE (`playlist_files.rs:245-252` `cue_refusal` — "cue sheets are the music-file lane (Phase-4)", the early refusal before any further read; executed as the typed-refusal oracle of `fx10_a09_machine_mode_playlist_load_answers_the_typed_refusals`). R3's letter: real code with NO shipped consumer → UNREACHABLE; the parser has zero non-test callers through the shipped surface. R7: one verdict per row — no parse-half-REAL split. The status-vs-verdict tension (implemented status for the parser, UNREACHABLE verdict for the row) is recorded in §8.3. |
| 115/116 afeat-volume/afeat-equalizer | REAL | **Unchanged — the honest verdict per R6/R7:** REAL since FX7-A03 (the served volume/mute/EQ verb lanes + the executed sample-level oracles — FX3-A03/FX4-A01/A02/A05/FX5-A02/A03). FX10-A06's persistence seed keys (`settings.toml:1420-1509` — audio.eq-low/mid/high/preamp :1420/:1433/:1446/:1459, balance :1472, mute :1485, video.screenshot-dir :1497/template :1509, all re-located this session) are the ENGINE-side half only, a dated note in the matrix — the UI persistence half of F3.2 stays deferred (desktop-tauri does not compile in this sandbox — the standing limitation). No verdict motion: the claimed verb subsets were already served and executed; the keys add substance, not a new claim surface. |
| 024/025 codec-video-hevc / -software | SHALLOW / ACCURATE-ABSENT | Exactly as FX10-A07 recorded (the 2026-11-29 dated notes re-read this session): KEEP REFUSING — no new codec lane; the ADR-001 young-crate conformance gate + the ADR-010 distribution legality gate both stand; the decision record `docs/formats/video-hevc.md` carries the amendment (verified in-tree). 024's honest-partial SHALLOW (the parser + hw seam subset, decode refused) and 025's honest blocked absence are the same verdicts the original audit carried. |
| 232 menu-context-surface | REAL | REAL since FX9 (the surface claim, executed). The sweep's 232 correction re-derived and agreed: the FX9-era standing truth "real-session queues can never populate … hence Prev/Next honestly disabled" is SUPERSEDED — the open lane + `playlist.load` populate the QueueModel (`lumen open playlist.m3u` live), Prev/Next dispatch the SERVED verbs gated only on the empty queue (`PlayerScreen.tsx:328` — the queueEmpty gate, never a dead click). Record/Hide UI/Quit remain the honestly-disabled rows. No double-penalty: its unserved-verbed rows belong to 221/224/225, scored there. |
| 235–246, 248, 249 hotkey family (14 rows) | SHALLOW | No GUI hotkey was bound — the standing desktop-tauri compile limitation (143 of 150 seeded keys unbound stands). The engine halves being now SERVED (step-frame 239, the bookmark verbs 245, take-screenshot 248's snapshot half) does not serve the rows' own claim surface — a seed row in the editor is not a bound key. Re-derived: no `Shift+S` handler exists in `ui/src` (rg = 0); the seeds ride `keymaps/default.toml`. |
| 227 menu-video-snapshot | ACCURATE-ABSENT | The claimed Take Snapshot menu item does not exist anywhere (rg over the canvas menu + the UI = 0 — re-derived); the landed `video.take-screenshot` CLI verb is row 110's claim surface, not a menu item. Truthful absence per R2 — the row's own not_started claim is TRUE. |
| 111/112, 155/158/160/161/162, 169/170/171 (10 REAL-UNPROVEN rows) | REAL-UNPROVEN | The G1 Windows run remains open (§6); R7: hardware/Windows-dependent rows never count REAL on a promise. Re-checked: no G1 evidence landed in FX10/FX11 (the [VERIFY] list is unchanged). |
| 035 dnxhd, 065 dvb-subs, 067 cc-608-708, 129 colors-adjust | UNREACHABLE | No demuxer mints `dnxhd`; no carriage lane wired for dvb/cc (rg re-sweeps = 0, per FX9-A07's re-verification — unchanged this wave); no `video.set-adjust` consumer. R3. |
| 007 asf, 099/100/101 network, 172 pipewire, 174/175 hwdecode, 187 directory-watch, 189 upnp | UNREACHABLE | The FX9-exit rulings re-derived and unchanged: real tested code, zero shipped consumers (the hwdecode policy key parsed but never consulted for decode routing — the sole `apps/` mention is still the comment at `pipeline_host.rs:361`). No FX10/FX11 lane wired them. |
| 097/098 hls/dash, 107 av-sync, 120 resampler, 133 deinterlace, 139 sort-search, 173 vout-wgpu, 204 open-file, 226 video-adjust, 229/230/231 tools/view/help | SHALLOW | Each row's own delimit stands: the hls/dash lanes have no session/opener (Phase-4 roadmap); subtitle sync is not audio-video sync; no shipped surface drives a rate mismatch; the settings-UI sub-claim; search absent; the GPU half of the wgpu row; the open-file description overclaim (native pickers/clipboard/DnD — not cured by the open lane); no `video.set-adjust` id; no Tools/View/Help menu exists. |
| 153/220 library/convert-quit | ACCURATE-ABSENT | Truthful absences since the FX8 demotions — no substance landed this wave. |
| 001-004/012/013 container REAL rows, the audio/video-codec REAL lanes, 084/086/095/096/102-104/114, 142, the config-area REAL rows, 193-202/205/209/219/228, 180 | REAL | Unchanged — no substance motion this wave; the FX7/FX9 evidence chains stand (re-read, not re-counted). |

---

## 4. The arithmetic — buckets before/after (must total 252 both times)

| Verdict | Before (FX9 PRIME exit, 2026-11-27) | Flips | Now (2026-11-30, this re-score) |
|---|---|---|---|
| **REAL** | **71** | +19 (§2.1 ×3; §2.2 ×3; §2.3 ×5; §2.4 ×7; §2.5 ×1) | **90** |
| ACCURATE-ABSENT | 110 | 0 | 110 |
| SHALLOW | 40 | −12 (105/106/108/109/110 + 210/221/222/223/224/225/233) | 28 |
| UNDERSTATED | 1 | −1 (211 — the last one) | **0** |
| UNREACHABLE | 20 | −6 (077/078/079/136/137/138) | 14 |
| FALSE | 0 | 0 | 0 |
| REAL-UNPROVEN | 10 | 0 | 10 |
| **TOTAL** | **252** | 0 net row movement (19 rows change verdict) | **252** |

Per-category deltas (the five categories that moved): playlist-format REAL
0→3 (UNREACHABLE 4→1); playback-op REAL 4→9 (SHALLOW 6→1); playlist-feature
REAL 1→4 (UNREACHABLE 3→0); ui-dialog REAL 2→4 (SHALLOW 2→1, UNDERSTATED
1→0); menu-item REAL 3→9 (SHALLOW 10→4). Every other category is unchanged.

Old-verdict re-derivation — stronger than the FX9 PRIME run's: the Before
column was **machine-derived, not inherited**. The full verdict chain was
encoded and executed this session
(`/tmp/fx11_a04_rescore.py`, scratch only per RULES):
`audit/final/REALITY-SCORE.md` Appendix A's all-252 original verdicts → FX7's
4 flips (103/115/116/120) → FX9's 45 flips → the FX9-exit buckets asserted
EQUAL to the published FX9 edition's §4 after-table ({71, 110, 40, 1, 20, 0,
10}) → this run's 19 flips → the Now buckets. Every intermediate asserts
against the published edition it reproduces (original {49, 110, 29, 24, 18,
14, 8}; FX7 {52, 109, 28, 25, 18, 12, 8}).

Re-derivation (the command the machine gate can re-run verbatim — this is the
snippet actually executed this session, output below):

```
python3 /tmp/fx11_a04_doc_snippet.py
```

```python
before = {'REAL':71,'ACCURATE-ABSENT':110,'SHALLOW':40,'UNDERSTATED':1,
          'UNREACHABLE':20,'FALSE':0,'REAL-UNPROVEN':10}
assert sum(before.values()) == 252
flips = [
 ('077','UNREACHABLE','REAL'),('078','UNREACHABLE','REAL'),('079','UNREACHABLE','REAL'),
 ('136','UNREACHABLE','REAL'),('137','UNREACHABLE','REAL'),('138','UNREACHABLE','REAL'),
 ('105','SHALLOW','REAL'),('106','SHALLOW','REAL'),('108','SHALLOW','REAL'),
 ('109','SHALLOW','REAL'),('110','SHALLOW','REAL'),
 ('210','SHALLOW','REAL'),('221','SHALLOW','REAL'),('222','SHALLOW','REAL'),
 ('223','SHALLOW','REAL'),('224','SHALLOW','REAL'),('225','SHALLOW','REAL'),
 ('233','SHALLOW','REAL'),
 ('211','UNDERSTATED','REAL'),
]
after = dict(before)
for row, old, new in flips:
    assert after[old] > 0, (row, old)
    after[old] -= 1; after[new] += 1
assert sum(after.values()) == 252, after

print('flips:', len(flips), '| rows moved:', len({r for r,_,_ in flips}))
print('before:', before)
print('after :', after)
print('deltas:', {k: after[k]-before[k] for k in before if after[k]!=before[k]})
real, n = after['REAL'], 252
print('REAL%% = %d/%d = %.4f%% -> floor %d%%' % (real, n, real*100/n, int(real*100//n)))
print('REAL+REAL-UNPROVEN = %d/%d = %.2f%%' % (real+after['REAL-UNPROVEN'], n, (real+after['REAL-UNPROVEN'])*100/n))
print('+UNREACHABLE super-metric = %d/%d = %.2f%%' % (real+after['REAL-UNPROVEN']+after['UNREACHABLE'], n, (real+after['REAL-UNPROVEN']+after['UNREACHABLE'])*100/n))
ceil = n - after['ACCURATE-ABSENT']
print('structural ceiling (all non-absent rows REAL) = %d/%d = %.2f%%' % (ceil, n, ceil*100/n))
print('Phase-3 band 55-60%% needs %d-%d REAL rows; measured %d; gap %d-%d rows'
      % (int(.55*n)+1, int(.60*n)+1, real, int(.55*n)+1-real, int(.60*n)+1-real))
print('non-absent non-REAL pool = %d rows' % (after['SHALLOW']+after['UNREACHABLE']+after['REAL-UNPROVEN']+after['UNDERSTATED']))
```

Output (verbatim):

```
flips: 19 | rows moved: 19
before: {'REAL': 71, 'ACCURATE-ABSENT': 110, 'SHALLOW': 40, 'UNDERSTATED': 1, 'UNREACHABLE': 20, 'FALSE': 0, 'REAL-UNPROVEN': 10}
after : {'REAL': 90, 'ACCURATE-ABSENT': 110, 'SHALLOW': 28, 'UNDERSTATED': 0, 'UNREACHABLE': 14, 'FALSE': 0, 'REAL-UNPROVEN': 10}
deltas: {'REAL': 19, 'SHALLOW': -12, 'UNDERSTATED': -1, 'UNREACHABLE': -6}
REAL% = 90/252 = 35.7143% -> floor 35%
REAL+REAL-UNPROVEN = 100/252 = 39.68%
+UNREACHABLE super-metric = 114/252 = 45.24%
structural ceiling (all non-absent rows REAL) = 142/252 = 56.35%
Phase-3 band 55-60% needs 139-152 REAL rows; measured 90; gap 49-62 rows
non-absent non-REAL pool = 52 rows
```

(The band line's endpoints are ceil-truncated in the script's print; exact:
55–60% of 252 = 139–152 rows, so the measured 90 sits 49–62 rows below the
band.)

Checklist honesty (the assignment's own words: "a CHECKLIST, NOT a promise"):
the TSV's candidate pool was ~+18 REAL → ~89/252 ≈ 35.3% (floor 35%). This
re-derivation lands **+19 → 90/252 = 35.71% → floor 35%** — one row MORE than
the checklist, and it is row 210 (§2.4), this run's own resolution of a cured
FX9-cited cause, documented with its evidence chain and its caveat in §8.3. The
floor is 35% either way (35.71% vs 35.32%) — the extra row changes the count,
not the floor.

---

## 5. The re-measured REAL%

**REAL% = 90 / 252 = 35.71% → floor 35% (no rounding up).**

The same contrast super-metrics as the series, updated: REAL + REAL-UNPROVEN
= 100/252 = 39.68% (was 32.14% at FX9); add UNREACHABLE = 114/252 = 45.24%
(was 40.08%). **Note what crosses 45% and what does not:** the
"code-exists-that-works-somewhere" super-metric (114/252) crosses the
Phase-2 band's old lower edge; the headline REAL% (90/252) does not approach
the Phase-3 band (55–60%) — the band is met only by counting unproven
hardware rows and unconsumed libraries, which the methodology forbids. The
headline is 35%.

What moved: **+19 REAL in one wave — tying FX9's +19 as the equal-largest
single-wave movement in the repo's history** (FX7 was +3), driven by the FX10
playlist/queue lane (6 rows), the served verb families (5), the cured dialog +
menu causes (7), and the picker re-statement (1). **UNDERSTATED = 0 and
FALSE = 0 — the first re-score with zero lie modes in EITHER direction, in
either layer:** every matrix status matches its code (FALSE 0 since FX9), and
the verdict layer now carries no understatement either — the last
UNDERSTATED row (211) was cured by the sweep's re-statement, not by a verdict
fudge. The playlist-format category goes 0→3 REAL and playlist-feature 1→4;
the playback-op category nearly doubles (REAL 4→9).

---

## 6. The [VERIFY]-pending list (updated at the Phase-3 exit)

1. **Audible AAC on Windows hardware** — `lumen open sample.mp4` audible,
   volume/mute in-session on the real device (row 169's hardware half). Until
   then 169 (and 170/171, the 10 REAL-UNPROVEN rows total) never count REAL
   (R7).
2. **First green run of the `audio-cpal-check` windows-latest CI lane** — the
   compile oracle for the admitted cpal adapter.
3. **A Windows release smoke with an in-session seek** — the GUI-lane seek
   posture stays pending verification.
4. **A user-watched end-to-end Windows GUI run** — frames seen, smoothness,
   4K starvation at the 10 ms cadence.
5. **The UI-persistence half of F3.2 and the GUI hotkeys of F3.3** — the
   standing desktop-tauri compile limitation (this sandbox cannot build the
   GUI shell); the engine halves landed (the FX10-A06 seed keys; the served
   verbs), the GUI halves REMAIN UNSCHEDULED. This is now the single largest
   SHALLOW block (the 14 hotkey rows).
6. **The CUE Phase-4 refusal (row 082)** — the music-file lane owns the
   consumer side; the parser stands UNREACHABLE until then.
7. **The HEVC keep-refusing decision (rows 024/025)** — the ADR-001
   young-crate conformance gate + the ADR-010 distribution legality gate,
   Phase-6/7 positions (`docs/formats/video-hevc.md`, the FX10-A07
   amendment).
8. **Row 180's browser-load receipt** dates from the 2026-11-23 baseline; a
   post-FX11 web-load re-run re-dates the evidence.
9. **The `events_contract.rs:1681` #[ignore] marker's stale wording** — §8.2
   below; a future CODE wave's item, never a doc wave's.

---

## 7. Trajectory position vs FIX-PLAN §7 — the Phase-3 exit is BELOW the band

| Milestone | Expected | Re-measured |
|---|---|---|
| Audit (2026-11-24) | — | 19.44% (49/252) |
| Phase-0/1 code-side exit (FX7, 2026-11-26) | ~30-35% (re-projected ~20-22% by FX7-A03) | 20.63% (52/252) |
| Phase-2 exit (FX9-A08, 2026-11-27) | ~40-45% | 28.17% (71/252) — below the band by 30-42 rows |
| **Phase-3 exit (this re-score, 2026-11-30)** | **~55-60%** | **35.71% → floor 35% (90/252) — BELOW the band by 49-62 rows** |

**The honesty rule overrides the target band: the measured number is 35%.**
The gap decomposition (why the band was missed — and why it was never
reachable on this scope):

1. **The FX9 §7 ceiling finding stands, unchanged:** the non-absent non-REAL
   pool is now 52 rows (28 SHALLOW + 14 UNREACHABLE + 10 REAL-UNPROVEN + 0
   UNDERSTATED), so flipping ALL of them yields 142/252 = **56.35% — the
   arithmetic ceiling on the current feature scope is exactly what it was at
   FX9** (the flips happened INSIDE the pool; the ceiling cannot move without
   new feature work). The Phase-3 band's lower edge (55% = 139 rows) needs 49
   more REAL rows than the 90 landed — i.e. essentially the whole remaining
   pool minus three rows; its upper edge (60% = 152 rows) **exceeds the
   ceiling by 10 rows and is unreachable without implementing features the
   matrix truthfully records as absent.**
2. **The standing blockers own the pool:** (a) the desktop-tauri compile
   limitation freezes the 14-row hotkey family + the UI halves of F3.2/F3.3 —
   the single largest SHALLOW block, and it is an environment limit, not a
   code gap; (b) G1 stays open — the 10 REAL-UNPROVEN rows never count REAL
   per R7, and closing G1 would convert at most 10 rows (100/252 = 39.68%);
   (c) the Phase-4+ roadmap items (HLS/DASH wiring, asf, the web lane,
   hwdecode adapters, the network wirings — 097/098/007/099/100/101/172/174/
   175) are post-phase scope by the plan's own §6; (d) the honest absences
   (110 rows, 43.7%) can never count REAL per R2 — the structural floor
   GREW at FX9 and did not shrink this wave.
3. **What the band implicitly assumed, restated:** that Phase 3 would flip
   ~18 of the ~20 UNREACHABLE rows AND wire the hotkey/GUI halves AND close
   G1. What Phase 3 actually shipped: the playlist/queue lane + the verb
   families + the persistence keys' engine half + the picker — the F3.3
   playlist half, F3.4's verbs, F3.5's decision, and F3.2's engine half of
   FIX-PLAN §5, all landed and verified; the GUI hotkey half and the UI
   persistence half were never scheduled to land in this sandbox (the plan's
   own G-1/G-3 gating).
4. **The honest Phase-4 re-projection, floor-ruled:** ~36-40% on current
   scope + G1 (the hardware runs convert up to 10 REAL-UNPROVEN → 100/252 =
   39.68%); the ceiling analysis says the plan's later bands need re-banding
   — exactly the instruction FX9 §7 left standing ("the plan's §7 table
   should be re-banded at the next trajectory refresh — floor, never round
   up, applied to the plan's own estimates, per the FX7 precedent"), which
   FX11-A02 executes against THIS number.

What this phase DID deliver, on the positive side: +19 REAL — tying the
largest honest single-wave jump in the repo's history (FX9's +19), all on
committed, centrally-verified, regenerable oracles with every anchor
rg-re-derived in-tree by this run; the first FALSE-free AND
UNDERSTATED-free state (zero lie modes in both layers); the
playlist/queue/chapter/bookmark/track/screenshot verb surface served end to
end (SERVED 25→47, the drift gate green, re-run by this session); and the
matrix layer machine-checked against the code (FX2's registries → FX8's
generated status layer → FX9's drift gate → FX11-A01's dated sweep — the
sweep and this re-score agree on every row, no contradiction found).

---

## 8. Method notes and known drift (recorded, not absorbed)

1. **The environment note — the FX9-A08 §8.1 inverted, continued:** the FX9
   *draft* could not mount the tree (rg → ENOENT over `apps/`, `crates/`,
   `ui/`, `docs/`); the FX9 PRIME re-run had it; THIS run has the mounted
   worktree too, and went further: the Before column was machine-derived
   through the full verdict chain (original Appendix A → FX7 → FX9, asserted
   against every published edition — §4), not read off the prior doc's table.
   Every anchor in §2/§3 was re-derived by rg this session: the SERVED
   enumeration re-counted by script (47 ids exactly — the 13 playlist verbs +
   MediaGetChapters/SetChapter/GetBookmarks/AddBookmark/RemoveBookmark/
   PlaybackStepFrame/TracksSetVideoTrack/TracksSetAudioTrack/
   VideoTakeScreenshot all present); the 22 wired booleans re-read from the
   committed, gate-green `docs/generated/status-truth.toml`; the queue/
   playlist_files/media_lane/playback_lane/host/help anchors re-read at the
   cited lines; all eight `fx10_*` test files' fn names rg-enumerated
   (17/3/11/8/8/3/2 + 5 in settings-schema); the UI dispatch surfaces
   re-read; the 8 seed keys re-located; the events_contract marker re-read.
   The two quality gates re-ran locally: `status_truth_check.sh` OK (exit 0)
   and the post-sweep structural oracle OK. No verdict in this document rests
   on an un-rg-verified anchor.
2. **The `events_contract.rs:1681` #[ignore] marker — a standing tension,
   recorded, never a .rs edit (this wave is doc-only):** the marker's wording
   ("gap: video.screenshot-saved not wired — handoff H-5 (renderer/host
   work; the sink seam never writes files)" and the assert prose "the engine
   cannot take screenshots yet") is now STALE against FX10-A05's landed lane —
   `playback_lane.rs:207/:282` serve `video.take-screenshot` with the
   `EventKind::VideoScreenshotSaved` completion streaming as a wire event,
   machine-mode asserted (`fx10_a05_take_screenshot_writes_the_png_and_records_the_event`
   + the NDJSON event oracle), and the renderer's byte-stable readback seam
   exists in-tree. The TEST remains ignored (its resolution is a future CODE
   wave's item — un-ignoring it against the now-wired event is a one-line
   .rs change this wave is forbidden to make); the sweep's report named it
   first; this re-score records it as the honest tension it is. It does not
   affect any verdict: row 110's flip rests on the landed lane's own green
   oracles, not on the ignored marker's wording.
3. **The row-210 resolution (the one row beyond the TSV's ~18-row
   checklist), evidence chain stated:** the FX9 SHALLOW's cited cause
   ("media.*-bookmark unserved in every shipped host; jump-only") is cured by
   SERVED — the same cure class as 221-225/233. The dialog dispatches the
   three verbs (source-verified: `BookmarksDialog.tsx:5-13` + the test's
   CRUD-dispatch asserts), the verbs are SERVED and linux-executed
   (`fx10_a04_bookmark_crud_reads_back_ids_and_the_updated_list`). The honest
   caveat: the dialog's own vitest receipt dates from the FX9 central UI run
   (2026-11-27, 143 files/1744 tests) — the FX10 central verification
   (2026-11-29) re-ran the Rust side, not the UI suite — but the dialog file
   is FX10-untouched (rg: no fx10 marker in it; no FX10 report lists it), so
   the FX9 receipt still describes the current file. The floor is 35% with or
   without this row; it is recorded so the next re-score can re-derive either
   way (89 vs 90 — every anchor needed is in this §).
4. **Status-vs-verdict tensions (recorded, all directions):** 082 (status
   implemented for the PARSER, verdict UNREACHABLE per R3 — the shipped lane
   refuses typed; the matrix itself makes no claim either way beyond the
   parser, per the sweep's both-readings note); 108/109/221/222/224/225
   (status partial, verdict REAL — R6 honest-partials whose working subsets
   are delimited in the matrix notes); 079/138 (status partial ×3 — the
   sweep's own anti-inflation DEMOTIONS — verdict REAL per R6: the demotion
   and the verdict agree, the anti-inflation calls stand, re-derived); 223
   (status implemented, verdict REAL — the FX9 §8.3 tension resolves in the
   honest direction now that the verbs serve).
5. **Line-number drifts, re-anchored this session:** the 8 seed keys occupy
   `settings.toml:1420-1509` (the assignment's `:1420-1512` spans the
   section's comment head + trailing lines; the sweep's rows cite
   `:1419-1517` with per-key lines); `cue_refusal` sits at
   `playlist_files.rs:245-252` (the assignment's `:245-251`; the fn head is
   :245, the with_detail tail :252); the "129 entries across 11 screen(s)"
   string sits at `schemas/generated/settings.d.ts:5` (wraps to :6). Every
   `:NNN` cited in this document was rg-verified on the current tree.
6. **Same-floor discipline:** 90/252 = 35.7143…% — the headline floors to
   **35%**, matching the series' convention (19.44% → 19; 20.63% → 20;
   28.17% → 28). R7 held: no hardware row counted REAL; win/mac unproven
   cells are notes, never extra rows. The edition convention held: the FX9
   PRIME edition's record is preserved in git history +
   `audit/fix/waves/FX9/FX9-A08.md`; this file now carries only the
   Phase-3-exit edition.
