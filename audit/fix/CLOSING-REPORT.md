<!--FIXV1
agent: FX11-A03
title: the Devil-Fix closing report — the engagement endgame (FIX-PLAN §8): the measured 19.44%→35.71% arc, the per-wave ledger FX1–FX11, the honest deferred list, the governance hand-off, the §8.5 token-hygiene duty; ZERO new claims — every line cites a wave report, the landed REALITY-RESCORE, or the FIX-PLAN
verdict: DONE
changed:
- audit/fix/CLOSING-REPORT.md
tests:
- (EMPTY-with-structural-oracle — doc-only; the report's own post-checks, all python/bash/rg, run and recorded in audit/fix/waves/FX11/FX11-A03.md) bash scripts/quality/status_truth_check.sh → "status-truth: OK — committed status truth matches the source-derived truth", exit 0 (re-run this session)
- python3 tomllib structural oracle over docs/feature-matrix.toml → 252 rows, 252 unique ids, frozen status vocabulary {blocked, implemented, not_started, partial, unsupported} OK (re-run this session)
- bash test -f over every cited wave-report path → all 122 in-tree FX*.md reports present at run time
- the headline interlock → "90 / 252 = 35.71%" byte-equal in audit/fix/CLOSING-REPORT.md and audit/fix/REALITY-RESCORE.md (rg, both files)
- the forbidden work-item markers (the audit's three-word marker trio) = 0 occurrences in the changed file; the GitHub-token prefix pattern = 0 hits over the changed file (rg, both checked at author time)
evidence_read:
- audit/fix/RULES.md
- audit/fix/wave-FX11.tsv (rows FX11-A01 / FX11-A02 / FX11-A03 — the closing-report scope, the number interlock, the deferred-ledger pointer)
- audit/fix/REALITY-RESCORE.md (the landed Phase-3-exit edition, FX11-A04, 2026-11-30 — full read; the final number's home)
- audit/fix/FIX-PLAN.md (§0 the six facts, §5 Phase-3 items, §6 the roadmap, §7 the trajectory, §8 the five endgame duties incl. §8.5 token hygiene)
- audit/final/DEVIL-AUDIT-REPORT.md (§1–§7 + Appendix A/B — the engagement's origin)
- audit/final/CONTRADICTIONS.md (the register header — Entries 46; the six Tier-1 user-facing lies)
- audit/fix/waves/FX11/FX11-A01.md + FX11-A04.md (this wave's sweep + re-score reports)
- the FX1..FX10 + FX11 report ledger: rg over audit/fix/waves/*/FX*.md title lines (122 files) + verdict lines (120 DONE / 2 PARTIAL — FX1-A10, FX6-R3)
- docs/generated/status-truth.toml (the [summary] block + the generator header) + scripts/quality/status_truth_check.sh + .github/workflows/ci.yml (the status-truth lane :463-470)
- docs/feature-matrix.toml (the post-sweep state — tomllib oracle re-run green this session)
-->

# Devil-Fix Closing Report — the engagement endgame

| Field | Value |
|---|---|
| Document | The Devil-Fix program's closing record — FIX-PLAN §8's endgame duties (the definition-of-done ledger, REAL% as a release gate, the contradiction register, no parallel status layers, token hygiene), consolidated: what the program delivered, what remains honestly deferred, and which gates guard it |
| Date | 2026-11-30 |
| Agent | FX11-A03 (wave FX11 — the closeout) |
| Repo / branch | /home/z/my-project/audit-workspace (Lumen / rust-vlc) @ `audit/devil-20261124` |
| Program | Devil-Fix — 11 waves, FX1–FX11. 123 report files in-tree at close (FX1–FX10: 120 — 14/11/11/11/10/10/4/12/14/23 per wave; FX11: FX11-A01, FX11-A04, this report); of the 122 prior reports, 120 verdict DONE and 2 verdict PARTIAL, each residual disclosed in its own report (FX1-A10, FX6-R3 — §2) |
| Final headline | **REAL 90 / 252 = 35.71% (floor 35%)** — carried verbatim from `audit/fix/REALITY-RESCORE.md`, the Phase-3-exit edition (FX11-A04, 2026-11-30). The interlock: this report and the re-score doc carry the SAME number |
| Central verification | committed through `2272598a`, centrally verified 2026-11-29: `cargo build --workspace` exit 0; full `cargo test --workspace` exit 0 (363 test-result-ok suites, all `fx10_*` included); `schema-gen --check` OK (129 entries); the ui settings:check OK; the status-truth gate OK (47 wired verbs) — the orchestrator's verification, trusted per the FX7 §8.3 parallel-honesty convention |
| Zero-new-claims rule | per RULES.md's honesty contract applied to the whole program: every fact below cites a wave report, the landed REALITY-RESCORE, or the FIX-PLAN; what no report carries does not appear |

---

## 1. Where we started — the 2026-11-24 ground truth

The Devil Audit (`audit/final/DEVIL-AUDIT-REPORT.md`) measured **REAL 49/252 =
19.44%** (floor 19%; `audit/final/REALITY-SCORE.md`) and registered **46
contradictions** (`audit/final/CONTRADICTIONS.md` — "Entries | 46 — S0: 15 ·
S1: 0 · S2: 26 · S3: 5"; Tier 1 = the six user-facing lies). The six facts
FIX-PLAN §0 froze as the program's non-negotiable starting point, one line each:

1. **The engine is real.** H.264 (rust_h264 0.6.1) + AAC (symphonia) decode to
   100% end-of-media in the shipped release binary; MP4 demux
   (moov-at-end and faststart), avcC/esds harvest, I420→RGBA all execute
   (FIX-PLAN §0 fact 1; DEVIL-AUDIT-REPORT §2 — the `advance` verb drove the
   same binary to end-of-media with both decodes live).
2. **The product is not.** The shipped GUI could not compile on any host —
   E0425, `app.rs:301` called `spawn_session_pump`, defined nowhere; every
   shipped host rendered audio into `NullBackend`; no window existed anywhere
   in the shipped lane (FIX-PLAN §0 fact 2; DEVIL-AUDIT-REPORT §2/§3).
3. **The instruments lie.** Four decoder registries in one binary answered
   2 / 16 / 12 / "none" for the same question (engine-info, bench,
   landed-string, dispatch); `decode-bench` reported zero frames for the file
   the same binary just played (FIX-PLAN §0 fact 3; DEVIL-AUDIT-REPORT §3.3;
   CONTRADICTIONS C-002).
4. **The paperwork lies both directions.** 14 rows overstate (asf
   "implemented", seek "partial"), 24 rows call shipped, tested code
   `not_started`, 18 rows hold real code no shipped binary can reach — the
   25k-LOC subtitles crate the flagship case (FIX-PLAN §0 fact 4;
   DEVIL-AUDIT-REPORT §2 / §4.5).
5. **The gates cannot fail.** alloc-budget's `sys.exit(1)` was swallowed by
   trailing `say`s (executed repro, exit 0); clippy ran
   `continue-on-error: true`; the complexity ratchet baseline was never
   committed (FIX-PLAN §0 fact 5; DEVIL-AUDIT-REPORT §4.1).
6. **The goal hierarchy.** G1 — an MP4 plays with picture and sound on
   Windows, seek included (the only goal that mattered; open no new feature
   lane until it closes); G2 — the status layer trusted again; G3 — the
   stranded inventory ships (FIX-PLAN §0).

Against that ground truth, the fix program ran five phases:
**P0** stop-the-bleed (FX1 + FX2's F0.2/F0.3/F0.6 tail); **P1** code-side
picture/sound/seek/frame-lane (FX3–FX6, exit measured by FX7);
**P2** trust restoration (FX8); **P3** stranded inventory (FX9–FX10);
**closeout** (FX11 — this wave).

---

## 2. What landed — the per-wave ledger

One line per wave; every line's evidence is the wave's own reports under
`audit/fix/waves/<WAVE>/` (title lines + verdicts re-read this session —
120 DONE / 2 PARTIAL across the 122 prior reports).

- **FX1 — P0 stop-the-bleed (14 reports).** The E0425 GUI-compile fix, the
  merge-blocking CI lane that truly builds the full tauri crate, the
  INFRA-BLOCKED compile claim made honest (`FX1-A01.md`); the F0.4
  hostile-input panic-guard cluster — TS-188 probe OOB (`FX1-A02.md`), MP4
  stts/ctts clamps (`FX1-A03.md`), MKV lacing + window-slide (`FX1-A04.md`),
  ADTS + argv non-UTF8 (`FX1-A05.md`), DASH/HLS/timestamp overflow refusals
  (`FX1-A06.md`), ASS + ASF checked adds (`FX1-A07.md`), mp3 VBRI +
  ogg-flac (`FX1-A08.md`), PS/PGS/DVB/CC-PAC (`FX1-A09.md`); the F0.5
  fail-closed gates (`FX1-A10.md` — verdict PARTIAL: five gate classes closed;
  the `18_ub_checks.sh` exit-propagation residual honestly deferred to F2.3's
  lane, disclosed in its own report); remedials `FX1-R1..R4.md`.
- **FX2 — P0 tail: one registry, truthful docs (11 reports).** Registry
  single-sourcing — `engine-info`, `decode-bench` and the landed-refusal
  string derive from the dispatch registry (`FX2-A01.md`, `FX2-A02.md`,
  `FX2-A03.md`; F0.2); CLI `info` seekable answers the engine (F0.3, in
  `FX2-A01.md`); the Windows ABI pair — PropVariant 16→24 bytes
  (`FX2-A05.md`) + the dxgi vtable slots (`FX2-A06.md`); the CoreAudio
  element pin (`FX2-A07.md`); three of the six user-facing doc lies killed —
  C-001/C-005/C-004 (`FX2-A08.md`) and the C-003 seek triple-lie + the
  four-registry story docs (`FX2-A09.md`, F0.6).
- **FX3 — P1 code-side, the audio engine half (11 reports).** cpal admitted
  behind `backend-cpal` — F1.1 Route A (`FX3-A01.md`) + the ADR-005 amendment
  (`FX3-A02.md`); the audio-engine controls surface activated — runtime
  volume/mute/balance/3-band EQ (`FX3-A03.md`); the real track-rate resampler
  (`FX3-A04.md`); the null-backend SinkStats instrumentation (`FX3-A05.md`);
  the media-clock truth source (`FX3-A06.md`); the windows-latest
  `audio-cpal-check` compile oracle (`FX3-A07.md`); the audio docs truth pass
  (`FX3-A08.md`).
- **FX4 — P1 code-side, the host audio verbs (11 reports).** The backend
  factory at the session seam (`FX4-A01.md`); `audio.set-volume`/`get-volume`/
  `set-mute` no longer refused (`FX4-A02.md`); the desktop host chain verified
  inherited through CliHost (`FX4-A03.md`); the argv-level audio flags
  (`FX4-A06.md`); the end-to-end `fx4_audio_path` integration suite
  (`FX4-A05.md`); the UI audio controls real — the EQ panel cut to the
  engine's 3-band truth (`FX4-A08.md`); the audio docs truth pass
  (`FX4-A07.md`).
- **FX5 — P1 code-side, in-session MP4 seek (10 reports).** The
  `Mp4Demuxer` reanchor on the existing index machinery — F1.3's S0 closed
  (`FX5-A01.md`); the CLI-level seek acceptance oracle — `seek 1s` flips the
  executed F-001 shape into `TimingSeekCompleted` at ~1.0 s (`FX5-A04.md`);
  the engine seek lane verified end-to-end (`FX5-A07.md`); the audio balance/EQ
  catalog verbs (`FX5-A02.md`, `FX5-A03.md`); the UI/dispatch seam reconcile
  (`FX5-A05.md`); the seek docs truth pass — the C-003 triple-lie closed from
  the code side (`FX5-A06.md`).
- **FX6 — P1 code-side, the frame-lane guards (10 reports).** The frame
  mailbox hardened — explicit drop policy, timestamp passthrough,
  produced-vs-dropped counters (`FX6-A01.md`); the 10 ms ticker
  counter-observable (`FX6-A02.md`); the bounded tauri channel with overflow
  counters (`FX6-A03.md`); the F1.2 acceptance proven in-process
  (`FX6-A04.md`); the MediaSurface putImageData lane verified + the webview's
  own counters (`FX6-A05.md`); the frame-lane docs truth pass (`FX6-A06.md`);
  remedials `FX6-R1..R4.md` (`FX6-R3.md` verdict PARTIAL — its own residual,
  disclosed in its report).
- **FX7 — the Phase-1 code-side exit + the first re-score (4 reports).** The
  W1-06 window-full hold defect closed — held I420 frames present
  (`FX7-A01.md`); the 60/60 frame-counter acceptance restored (`FX7-A02.md`);
  **the interim re-score: REAL 52/252 = 20.63% (floor 20%)** — 4 rows flip,
  below the plan's ~30–35% band with the decomposition stated honestly
  (`FX7-A03.md`); the docs governance refresh + the trajectory interim row
  (`FX7-A04.md`).
- **FX8 — P2 trust restoration (12 reports).** The status-truth generator —
  ONE machine-readable status layer parsed from source (`FX8-A01.md`, F2.1);
  the CI status-truth drift lane + the F2.3 fail-closed tail (`FX8-A02.md`);
  the matrix sweep to truth — 25 UNDERSTATED + 12 FALSE rows re-stated to
  rg-verified code truth (`FX8-A03.md`); the 88 ffmpeg-authored fixtures
  hash-pinned + the CORPUS provenance corrected (`FX8-A04.md`); the
  `resolve_w2_scheduler.py` booby trap deleted, the stale-green gate logs
  purged, the backdated signature corrected (`FX8-A05.md`); the w26 evidence
  regen harness + the VTA vp9 record re-runnable (`FX8-A06.md`); the visual
  lane per-PR + the WCAG ledger (`FX8-A07.md`); transcript honesty
  (`FX8-A08.md`); the fuzz gate fail-closed + the gate-proofs harness
  (`FX8-A09.md`); the nine-layer demotion — every parallel status layer
  pointed at the one truth (`FX8-A10.md`).
- **FX9 — P3 start: the subtitle lane + the second re-score (14 reports).**
  The five subtitle verbs routed (`FX9-A01.md`); the real font stack — swash
  over the bundled DejaVu face (`FX9-A02.md`); the CLI session compositing
  lane (`FX9-A03.md`); the embedded PGS subtitle track lane (`FX9-A04.md`);
  the real-glyph render threading (`FX9-A05.md`); the GUI subtitle track
  picker (`FX9-A06.md`); the matrix sweep (`FX9-A07.md`); **the PRIME
  re-score: REAL 71/252 = 28.17% (floor 28%)** (`FX9-A08.md`) — REAL 52→71 on
  the wave's subtitle lane.
- **FX10 — P3: the playlist/queue/chapter/verb lane (23 reports, all DONE —
  rg-verified by FX11-A04).** The pure queue model — QueueModel/QueueItem +
  the 17-test suite (`FX10-A01.md`); the chapter harvest — MediaFacts.chapters
  (`FX10-A02.md`); the host playlist lane — the 13 playlist.* handlers, the
  queue field, the file-open lane, the Ended-edge auto-advance
  (`FX10-A03.md`); the media navigation lane — the chapter/bookmark verbs
  (`FX10-A04.md`); the playback verbs — step-frame, the A/V track switches,
  take-screenshot (`FX10-A05.md`); the engine-side persistence seed keys
  (`FX10-A06.md`); the HEVC keep-refusing decision — one dated-truth record
  (`FX10-A07.md`); the 22 routed verbs — SERVED 25→47 (`FX10-A08.md`); the
  playlist FILE loader — crates/playlists finally consumed (`FX10-A09.md`);
  remedials `FX10-R1..R12.md` (incl. R4a/R4b/R4c).
- **FX11 — the closeout (this wave).** The Phase-3-exit matrix re-statement
  sweep — 22 rows re-stated to the FX10-served truth, dated 2026-11-30,
  tomllib oracle green after every batch (`FX11-A01.md`); **the Phase-3-exit
  re-score: REAL 90/252 = 35.71% (floor 35%)** — landed as row FX11-A01's
  PHASE 2, authored `FX11-A04.md`, rewritten into
  `audit/fix/REALITY-RESCORE.md`; this closing report (`FX11-A03.md`).
  Row FX11-A02 (the FIX-PLAN §7 measured-trajectory re-stamping) held the run
  slot after A01 — its report was not in the tree at this writing; the
  measured numbers' authoritative home is the re-score series either way
  (§3 below).

**The aggregate instruments the program leaves behind** (from
`docs/generated/status-truth.toml` [summary], re-read this session; the drift
gate re-run OK): **47 wired catalog commands of 69; 15 shipped decoder
families of 15; 39 host verbs, 35 wired.** The four-registry lie of
2026-11-24 — four answers to one question — is now one generated table with
a gate over it.

---

## 3. The final measured state — REAL 90/252 = 35.71%, floor 35%

Carried verbatim from the landed `audit/fix/REALITY-RESCORE.md` (the
Phase-3-exit edition, FX11-A04, 2026-11-30) — the interlock: this report and
the re-score doc carry the SAME number.

The bucket table, before/after (both columns total 252; 19 rows flip, ALL to
REAL — REALITY-RESCORE §4):

| Verdict | FX9 exit (2026-11-27) | Phase-3 exit (2026-11-30) |
|---|---|---|
| **REAL** | 71 | **90** (+19) |
| ACCURATE-ABSENT | 110 | 110 |
| SHALLOW | 40 | 28 (−12) |
| UNDERSTATED | 1 | **0** (−1) |
| UNREACHABLE | 20 | 14 (−6) |
| FALSE | 0 | 0 |
| REAL-UNPROVEN | 10 | 10 |
| **TOTAL** | **252** | **252** (0 net row movement) |

**The first zero-lie state in the repo's measured history: FALSE = 0 (since
FX9) and UNDERSTATED = 0 (first time)** — no row overstates the code and no
row hides landed work, in either the verdict layer or the matrix layer
(REALITY-RESCORE §5). The +19 single-wave movement ties FX9's +19 as the
equal-largest in the repo's history, all on committed, centrally-verified,
regenerable oracles.

The trajectory, measured at every phase exit with the same buckets, the same
252-row denominator and the same rules:

| Milestone | Measured |
|---|---|
| 2026-11-24 — the Devil Audit | 19.44% (49/252, floor 19%) |
| 2026-11-26 — Phase-1 code-side exit (FX7-A03) | 20.63% (52/252, floor 20%) |
| 2026-11-27 — Phase-2 exit (FX9-A08 PRIME) | 28.17% (71/252, floor 28%) |
| 2026-11-30 — Phase-3 exit (FX11-A04) | **35.71% (90/252, floor 35%)** |

**The honest note the trajectory requires:** FIX-PLAN §7's optimistic bands —
~40–45% at the Phase-2 exit, ~55–60% at the Phase-3 exit — were NOT met. Per
the re-score's own gap decomposition (REALITY-RESCORE §7): the bands' clauses
assumed hardware verification (G1's Windows runs converting the
REAL-UNPROVEN rows) and UI lanes (the hotkey/GUI halves of F3.2/F3.3) that
this sandbox could not execute; the Phase-3 band's upper edge (60% = 152 rows)
exceeds the 142/252 = 56.35% arithmetic ceiling on the current feature
scope, and the measured 90 sits 49–62 rows below the band. What held instead
was the plan's own honesty rule — "floor, never round up, and re-measured —
not promised — at each gate" (FIX-PLAN §7): every number above is a
measurement, never a promise. (The plan doc's own §7 table rows for the
Phase-2/Phase-3 exits still carried the projections at this writing — the
measured-trajectory re-stamping duty is FX11-A02's assignment in this wave's
TSV; the authoritative numbers live in the re-score series this report
carries.)

---

## 4. The honest deferred list

Unchanged from the plan and the landed re-score (REALITY-RESCORE §6 — the
[VERIFY] list at the Phase-3 exit):

1. **G1's four hardware [VERIFY] items** — none executable in this sandbox;
   the desktop-tauri crate does not compile here (the standing limitation —
   the E0425 itself was cured by FX1-A01; the gdk-sys environment failure of
   DEVIL-AUDIT-REPORT §4.6 stands). Until these close, the 10 REAL-UNPROVEN
   rows never count REAL (R7):
   - audible AAC on Windows hardware — `lumen open sample.mp4` audible,
     volume/mute in-session (row 169's hardware half);
   - the first green run of the `audio-cpal-check` windows-latest CI lane
     (FX3-A07's compile oracle);
   - a Windows release smoke with an in-session seek (FX5-A06's [VERIFY]);
   - a user-watched end-to-end GUI run — frames seen, smoothness, 4K
     starvation at the 10 ms cadence (FX6-A06's held [VERIFY] family).
2. **The UI-persistence half of F3.2 and the GUI hotkeys of F3.3** — the
   same standing compile limitation; the engine halves landed (FX10-A06's 8
   seed keys; the served verbs), the GUI halves remain unscheduled. 143 of
   150 seeded keys are unbound (FIX-PLAN §5 F3.3); the 14-row hotkey family
   is now the single largest SHALLOW block (REALITY-RESCORE §3).
3. **The CUE Phase-4 refusal (row 082)** — the parser is real and tested;
   the shipped lane refuses typed (the music-file lane owns the future
   consumer; UNREACHABLE per R3 — REALITY-RESCORE §3).
4. **The HEVC keep-refusing decision (rows 024/025)** — FX10-A07's decision
   record `docs/formats/video-hevc.md`: the ADR-001 young-crate conformance
   gate and the ADR-010 distribution legality gate both stand; the Phase-6/7
   follow-ups are the decision's own recorded positions.
5. **The Phase-4 roadmap — unscheduled by design** (FIX-PLAN §6 :241–249):
   HLS/DASH real wiring, the ASF probe-or-delete, the web lane honesty
   (browser wasm has zero decoders), the hardware H.264 decode path (row
   022), the renderer-wgpu rename, the f32 tolerance failures vs VLC.
6. **The `events_contract.rs:1681` stale `#[ignore]` marker** — its wording
   is stale against FX10-A05's landed screenshot lane; un-ignoring it is a
   one-line `.rs` change a future CODE wave owns (never a doc wave's —
   REALITY-RESCORE §8.2).
7. **Row 180's browser-load receipt** — dates from the 2026-11-23 baseline;
   a post-FX11 web-load re-run re-dates the evidence.

---

## 5. The governance hand-off — the standing guards

What a future maintainer runs, and what a failing gate means:

1. **The ONE status layer + its drift gate (Principle 1 / §8.4).**
   `python3 scripts/quality/status_truth.py > docs/generated/status-truth.toml`
   regenerates the truth from source (the decoder dispatch, the host verb
   handlers, the SERVED wiring, the command catalog and its stable-id twin —
   parsed from source, cross-checked);
   `bash scripts/quality/status_truth_check.sh` gates it (wired into CI as
   the status-truth lane — `ci.yml`, FX8-A01/FX8-A02). **Exit 0** = the
   committed truth matches the source-derived truth; **exit 1 = drift** —
   regenerate and commit, never hand-edit; **exit 2 = source-shape failure** —
   the generator refuses to guess rather than understate; fix the source or
   teach the parser. Re-run by this authoring session: "status-truth: OK",
   exit 0. Never hand-edit `docs/generated/status-truth.toml` (its own header
   says so) and never resurrect any of the nine demoted parallel layers
   (FX8-A10's demotion).
2. **The settings drift gates (central-only — they invoke the toolchain).**
   `cargo xtask schema-gen --check` — the generated settings artifacts must
   match `schemas/settings.toml` (129 entries at the FX10/FX11 central
   verification); the ui `settings:check` likewise, with
   `crates/settings-schema/tests/fx10_a06_settings_keys.rs` as the committed
   drift-tie oracle (FX10-A06). Failing = the generated layer has drifted
   from the schema source: regenerate, never hand-patch.
3. **The matrix structural oracle (python3 tomllib, stdlib only).** 252 rows,
   unique ids, the frozen status vocabulary {not_started, blocked, partial,
   implemented, unsupported} and the R1–R6 conditionals — the FX8-A03 /
   FX9-A07 / FX11-A01 oracle, run after every feature-matrix edit batch.
   Re-run by this session: OK. A hand-edit that breaks the row count or the
   vocabulary goes red before any verdict is argued.
4. **The contradiction register discipline (§8.3).**
   `audit/final/CONTRADICTIONS.md` carries the 46 entries; any PR that
   introduces a doc-vs-code contradiction — auditable by the same sed/rg
   checks the audit used — is rejected in review.
5. **REAL% re-scored at every phase exit (Principle 6 / §7).** The same
   buckets, the same 252-row denominator, the same rules as
   `audit/final/REALITY-SCORE.md` §1/§2; **floor, never round up, re-measured
   — not promised.** The series so far: 19.44% → 20.63% → 28.17% → 35.71%.
6. **The FIXV1 wave-gate machine verification (RULES.md).** Every agent
   report starts with the machine block; the gate re-derives every claim via
   rg / git diff — fabricated file lists or fabricated test names void the
   wave. And the definition of done for every fix (§8.1 / Principle 4): code
   + the test that would have caught the finding + the regenerated status
   artifact — a fix without the test is a claim.

---

## 6. Token hygiene (FIX-PLAN §8.5 — the standing operator duty)

The GitHub token used for this engagement's pushes was exposed in chat during
the engagement. **Revoke it and issue a scoped one per integration. Treat
chat history as public.** This report deliberately reproduces no token text —
the token-prefix pattern was rg-checked over this file at author time: 0 hits.

---

Report integrity: the post-checks (every cited wave-report path exists at run
time; the headline number is byte-equal to REALITY-RESCORE.md's; the marker
trio = 0 occurrences; no token patterns) were run at author time and are
recorded in `audit/fix/waves/FX11/FX11-A03.md`.

---

## 7. Post-close addendum — residual closeout wave FX12 (2026-11-30)

Appended 2026-11-30 by agent FX12-A03 (DOC-SYNC, wave FX12's last agent per
the run order). Append-only: the whole prior text above is byte-intact and
this addendum section is the ONLY change to this file.

**Frame.** Wave FX12 (2026-11-30) closed the last two sandbox-executable
deferred items from REALITY-RESCORE §6 and this report's §4 — §6 item 9 /
§4 item 6 (the events_contract.rs:1681 marker, resolved by FX12-A01) and §6
item 8 / §4 item 7 (row 180's browser-load receipt, resolved by FX12-A02) —
both sibling verdicts DONE in `audit/fix/waves/FX12/FX12-A01.md` and
`audit/fix/waves/FX12/FX12-A02.md`; REALITY-RESCORE §6 items 1-7 remain the
non-sandbox-executable remainder (hardware-[VERIFY] / desktop-tauri compile /
CUE Phase-4 / HEVC decision-gated).

**§4 item 6 / REALITY-RESCORE §6 item 9 — resolved by FX12-A01 (the wording
cure; the engine half is the named standing remainder).** The stale wording
is cured in-tree — the marker/prose/owner strings re-dated at
`crates/playback-engine/tests/events_contract.rs:1681`/`:1685` and
`crates/playback-engine/src/events.rs:721` to the FX10-A05 truth: the host
half landed — `video.take-screenshot` serves, the PNG lands, and the
completion rides the HOST wire via `CliHost::record_wire_event` at
`apps/cli/src/host.rs:1850-1853` (per `audit/fix/waves/FX10/FX10-A05.md:93-97`
and `docs/feature-matrix.toml:1604`). The honest reframe the record now
carries: the test REMAINS `#[ignore]`d and the map row remains `WiredLater`
because handoff H-5's ENGINE half does not exist — the un-ignored assert
cannot pass on an engine-only session (the derivation is in FX12-A01.md and
the wave TSV row). The "un-ignoring it is a one-line `.rs` change" phrasing
this report's §4 item 6 (and REALITY-RESCORE §8.2) carried is thereby
corrected — the resolution is the wording cure, and the engine half is the
named standing remainder. The suite's green evidence is the orchestrator's
central verification gate (recorded here per the FX7 §8.3 parallel-honesty
convention this report itself uses): at HEAD with the FX12-A01 diff,
`cargo test -p playback-engine --test events_contract` ran green 2026-11-30 —
22 tests total, 11 passed, 0 failed, 11 ignored; the cured marker wording
shows verbatim in the ignored line for `gap_video_screenshot_saved`; the
bijection and stay-silent guard tests passed. Disclosed residual (FX12-A01's
own report): the adjacent pre-existing header drift "twelve emitted rows" at
`events_contract.rs:41-43` (actually 15) was left byte-intact per assignment.

**§4 item 7 / REALITY-RESCORE §6 item 8 — resolved by FX12-A02 (the
evidence re-date).** The web build + browser-load evidence class was re-run
on the FX11-swept tree and the receipts re-dated
(`audit/fix/waves/FX12/FX12-A02.md`): `audit/runs/fx12/ui-npm-ci.txt` (npm ci,
259 packages, 2026-11-30T14:57:54Z), `audit/runs/fx12/ui-build.txt`
(`tsc --noEmit && vite build`, 345 modules transformed, built green,
2026-11-30T14:58:44Z), and `audit/runs/fx12/rc-smoke.txt` (browser-load by
the baseline rc-smoke §8 method: loaded `http://127.0.0.1:4173/`, level-1
heading "Player", chromium 143.0.7499.4, 0 page errors, exit 0; the receipt's
scope line states honestly that only the WEB evidence class was re-run — the
engine sections stand as 2026-11-23 history). Row 180 `platform-web-target`'s
evidence field (`docs/feature-matrix.toml:2506`) now cites the fx12 receipts
with the 2026-11-23 baseline kept as history, the dated marker appended to
its notes, status UNCHANGED `partial`, and the tomllib structural oracle green
post-edit (252 rows, R1-R6 green).

**No movement.** NO row flips, NO status changes, NO REAL% movement — the
headline stays REAL 90/252 = 35.71% (floor 35%, `audit/fix/REALITY-RESCORE.md:8`
— the interlock number this report's §3 carries). FX12 is evidence re-dating
+ a stale-wording cure + this ledger sync — nothing that moves a verdict.
`audit/fix/REALITY-RESCORE.md` and `audit/fix/FIX-PLAN.md` are untouched by
FX12-A03 (this agent changes exactly one file: this addendum).

**Zero new claims.** Every line above cites FX12-A01.md / FX12-A02.md / the
fx12 receipts / in-tree files — rg re-derivable per the RULES.md honesty
contract applied to this addendum; every cited path was bash-test-f-checked
to exist at run time.

Addendum integrity: the FX12 post-checks (every cited path exists; the
task-marker trio scan = 0 occurrences and the forbidden GitHub-token
prefix-pattern scan = 0 hits over this file; the section-header count = 7,
was 6; the prior "Report integrity:" footer still present verbatim; the
frozen REALITY-RESCORE.md §6 items 8/9 at :305-308 still in place) were run
at run time and are recorded in `audit/fix/waves/FX12/FX12-A03.md`.

**Postscript (2026-12-01, wave FX13 — the final verification stamp).** The
final central verification was re-run green post-sandbox-restore at HEAD
072169e8 by FX13-A02 (RECORD, runs LAST in wave FX13) and recorded at
`audit/runs/fx13/final-verification.txt` — the receipt carries the four
gates' real outputs: (1) `bash scripts/quality/status_truth_check.sh` →
"status-truth: OK — committed status truth matches the source-derived truth",
exit 0; (2) `cargo xtask schema-gen --check` → "no drift — outputs match
…/schemas/settings.toml (129 entries)" + "129 entries across 11 screen(s) of
14 known areas", exit 0; (3) the tomllib structural oracle over
`docs/feature-matrix.toml` → 252 rows parse, R1-R6 green, ids unique, the
priority prefixes P0-P3, the frozen five-value status vocabulary {blocked,
implemented, not_started, partial, unsupported}, meta.schema_version = 1,
phase_target range 2..8, exit 0; (4) `cargo test -p playback-engine --test
events_contract` → 22 tests, "11 passed; 0 failed; 11 ignored", exit 0 — the
§7 :398-400 shape exactly, now running on the tree with FX13-A01's landed
comment-only header cure (rg-verified in the receipt's scope line: "fifteen
emitted" at events_contract.rs:42, "twelve emitted" gone). The sandbox was
reclaimed between sessions and restored from origin at 072169e8 with the
toolchain (cargo 1.100.0 + rustc 1.100.0 + rust-std) reinstalled from the
official rust-lang.org dist — operator-supplied context, recorded as such in
the receipt; the orchestrator's central verification also independently
re-ran the gates this session with identical results.

FX13-A01's cure closes this §7 addendum's disclosed residual at :401-403:
the "twelve emitted rows" header drift at `events_contract.rs:41-43` is
cured — the :36-43 "Rows proven here:" list now names the real FIFTEEN
Emitted rows in map-table order (the card-7.C1 rows at their positions) and
the count word reads "fifteen"; a comment-only diff in one file, the gate
re-run green 22/11/0/11 with the bijection test proving the 15/11/26 oracles
untouched (`audit/fix/waves/FX13/FX13-A01.md`, verdict DONE). The adjacent
:10-16 "the 23 catalog rows" / "all 23 sample payloads" drift remains the
disclosed standing residual per that report.

Token hygiene — the §6 duty :349-355 in action: the previously-exposed
GitHub token was probed 2026-11-30 and found REVOKED (authenticated REST API
and git receive-pack probes both returned 401; anonymous public read still
works — operator-supplied state, recorded as such in the receipt). FX13
therefore lands LOCALLY; the push is pending a new scoped operator token. No
token text is reproduced here (§6's own rule; the forbidden token-prefix
pattern was scanned = 0 hits over this file and over the receipt).

The FX13 registry line: `audit/fix/wave-FX13.tsv` — FX13-P (planning/TSV),
FX13-A01 (the header cure), FX13-A02 (this record) — with the reports at
`audit/fix/waves/FX13/FX13-A01.md` + `FX13-A02.md` (the registry convention
the FX12 wave's own landing commit 072169e8 established).

Zero new claims — every line above cites the receipt, a wave report, or an
in-tree file, rg re-derivable per the RULES.md honesty contract. NO REAL%
movement: the headline stays REAL 90/252 = 35.71% (floor 35%,
`audit/fix/REALITY-RESCORE.md:8`); `audit/fix/REALITY-RESCORE.md` and
`audit/fix/FIX-PLAN.md` are untouched by FX13-A02 (it changes exactly two
files: the receipt + this postscript).
