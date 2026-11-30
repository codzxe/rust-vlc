# Codec record — H.265/HEVC (decode) — current truth (2026-11-29)

<!--FX10-A07 amendment (Devil-Fix wave FX10, 2026-11-29; FIX-PLAN §5
F3.5 — the HEVC decision). This section supersedes BOTH 2026-10
records preserved verbatim below (Record A, card 5.G2, dated
2026-10-25; Record B, card 5.REC-2, dated 2026-10-24). History is
kept — never deleted — under the dated markers in the History
section.-->

## FX10-A07 amendment (2026-11-29) — one dated truth

### What the shipped binary does (rg-verified 2026-11-29)

**An HEVC track is refused — typed, never silent.** The shipped
decoder registry's dispatch (`HostDecoderProvider::decoder_for`,
`apps/cli/src/pipeline_host.rs:255`) has **no `hevc` arm** — an HEVC
descriptor falls to the catch-all `other` arm (`:405-409`), which
answers `cli.codec_unavailable` with the source-derived refusal
string (`codec_unavailable_message`, `:540-549`, over
`LANDED_DECODER_FAMILIES`, `:453-529` — 15 families, `hevc` absent;
the wave-13 F-003 single-sourcing, so the list cannot drift from the
dispatch). `ErrorCode::Unsupported` maps to exit **65** (`EX_DATAERR`,
`apps/cli/src/exit.rs:49-51`, pinned by the exit-table test at
`:152`). Executed evidence, re-cited:

- `audit/verify/W20-A02-reverification.md:103` — `lumen open
  samples/sample-hevc.mp4` → `error: [decode.unsupported]:
  unsupported (cli.codec_unavailable): no decoder for 'hevc' in this
  build (landed: mjpeg, pcm, flac, mp3, mp2, vorbis, opus, aac-lc,
  alac, adpcm, av1, h264)`, exit 65.
- `audit/final/MP4-REALITY-TRACE.md:33` + `:68` — the same lane:
  open exit **65**, state walk `Idle→Opening→Error→Idle`.

(The audit-run refusal lists the 12 families that binary carried;
the current source-derived list is 15 — vp9/dnxhd/pgssub landed after
that run. The refusal itself is unchanged in kind: no hevc, exit 65.)

### What the tree carries — and what never consumes it

**The hardware seam is in-tree with ZERO shipped consumers.**

- `crates/codecs/src/video/hevc/hw.rs` — 403 lines: the adapter
  surface Record A describes (`HevcHwDecoder` trait `:248`,
  `HevcHwBridge` `:290`, `HevcHwPath` `:335`), exported by
  `hevc/mod.rs:52-53`.
- `crates/codecs/src/video/hevc/decode.rs` — `HevcDecoder` (`:159`),
  the codec-api `Decoder` (`impl Decoder` at `:537`) wrapping the
  hw path.
- `crates/codecs/tests/hevc_hw_path.rs` — the 17-test packetization
  suite (fake adapter, no hardware needed; green per
  `audit/fix/REALITY-RESCORE.md` §2.2 row 175 — the central wave
  gate re-runs them; this doc-only agent runs no cargo).
- Consumers: `rg 'HevcHw|HevcDecoder'` over `apps/` = **0 hits**;
  zero hits anywhere outside `crates/codecs` (the only in-crate
  mentions are `hevc/{mod,hw,decode}.rs` + the test suite). No
  shipped host ever constructs a `HevcDecoder`, so the
  `hevc.hw.*` configure-time refusal vocabulary Record A tables
  below is unreachable from shipped entry — the refusal a user
  actually receives is the registry catch-all above, not
  `hevc.hw.*`.

Reality classes (standing, unchanged): matrix row
`platform-hwdecode-hevc` = **UNREACHABLE** — library real +
linux-runnable tests, no per-OS adapter wired, no policy consumer
(`audit/fix/REALITY-RESCORE.md` §2.2 row 175; the row's own dated
note, `docs/feature-matrix.toml:2443`); `codec-video-hevc` =
**SHALLOW** — honest partial: parse real, decode absent, refused
exit 65 (`audit/final/REALITY-SCORE.md:321`);
`codec-video-hevc-software` = **ACCURATE-ABSENT** (`:322`);
`container-hevc-annexb` = **REAL** (`:313` — the 5.G1 parser +
HVCC lane Record B evidences).

### The contradiction this amendment closes (date-stamped)

The record as shipped carried two mutually exclusive status claims in
one file:

| Half | Date | Claim | True at its own date? |
|---|---|---|---|
| Record A (card 5.G2, `:1-27` below) | 2026-10-25 | "hw decode-path seam delivered (card 5.G2)" — feeds every picture through `HevcHwDecoder::decode` | Yes for the **library tree** — 5.G2's code (hw.rs + decode.rs + the test suite) is in-tree today. No for any **shipped binary** — no host has ever constructed the decoder, before or since. |
| Record B (card 5.REC-2, `:141-163` below) | 2026-10-24 | "The 5.G2 decode-path integration card is NOT landed ... no decode-path seam exists for HEVC yet" | Yes at 2026-10-24 (the wave-7 close still listed 5.G2 among the remaining cards); stale from 2026-10-25 onward. |

Record B (2026-10-24) was consolidated first and was true then; one
day later Record A (2026-10-25) was **prepended** when 5.G2 landed,
without superseding B — leaving one file asserting both "seam
delivered" and "no seam exists". Neither half ever stated the shipped
truth above. This amendment is the supersession that should have
landed with A; both records below are history, kept verbatim.

### The decision (FIX-PLAN §5 F3.5): KEEP REFUSING

F3.5 posed the either/or — "implement (large: new codec lane) or
keep refusing and fix the matrix row's expectations (decide and
document)". **The decision: keep refusing.** No new codec lane.

1. **The hw seam stays Phase-7 adapter work.** Cards 7.B1/7.B2/7.B3
   (VA-API / VideoToolbox / Media Foundation) plug into the in-tree
   seam without touching this crate — the bridge list is the only
   wiring; ADR-013 (the Linux VA-API lane) stays `[proposed]`. The
   H.264 hw lane is in exactly the same shape (row 174, UNREACHABLE
   from shipped entry) — no adapter is wired for either codec yet.
2. **Software stays blocked on the two standing gates:** ADR-001's
   young-crate conformance gate (rusty_h265 0.6.2 / rust_h265 0.1.0
   unaudited — row 025's `blocked_reason`; the audit framework
   `docs/dependencies/records/h264-software-decoder-audits.md` is the
   recorded next step, R-02, doc 14 §2.2) + ADR-010 distribution
   legality (`[proposed]`, decision deferred to user + counsel — the
   §14 item for *distributing an HEVC decoder at all*).
3. **Rationale.** FIX-PLAN §0: "Open no new feature lane until G1
   closes" (G1 — an MP4 plays with picture and sound — is still
   open); the typed refusal IS ADR-001's honest fallback and it
   already ships (executed above); the matrix rows already carry the
   honest classes (024 partial = parse-real/decode-absent; 025
   blocked) — this amendment reconciles the record to the matrix,
   not the reverse. **Zero status-column changes, either direction**;
   matrix rows 024/025 gained only dated FX10 evidence/notes
   pointing here (the FX8-A03 convention).

### Next steps (updated 2026-11-29; Phase-6/Phase-7 positions unchanged)

1. **Phase-7 adapters (7.B1–7.B3)** — the only decode path: wire the
   per-OS bridges into the shipped registry (the bridge list is the
   only wiring; conditional on the H.264 hw path landing, the
   row-174/175 pairing). When one lands, regenerate this record
   (dated) and re-score rows 024/175.
2. **Phase-6 software decision point — unchanged:** run the
   software-decoder audit framework over the HEVC candidates
   (R-02, doc 14 §2.2); ADR-010 gates any distribution.
3. **C-V6 acquisition for Main-10/4:4:4 lanes** (Record B's honest
   corpus gap) — unchanged; own-demuxer entry forms likewise.
4. Until then: every HEVC track on every machine answers the typed
   refusal above — doc 04 §4.3 verbatim: the format is listed with
   its real status, not smuggled in as "sometimes works".

---

# History — the two superseded records (kept verbatim, date-stamped)

<!--Record A: card 5.G2, dated 2026-10-25. Superseded 2026-11-29 by
the FX10-A07 amendment above. Kept verbatim — history is not
deleted.-->

## Record A — card 5.G2 (2026-10-25): claimed the hw seam delivered

# Codec record — H.265/HEVC (decode)

Status: **hw decode-path seam delivered (card 5.G2); playback
`hw-only` pending Phase-7 adapters**. The 5.G1 clean-room parser
(2-byte NAL header, Annex-B/length-prefixed/`hvcC` framing, VPS/SPS/
PPS, slice-segment header prefix, conformance-window crop) is LANDED
and corpus-verified (3/3 lanes, live-ffprobe differential). 5.G2 adds
the **hardware consumption point**: `codecs::video::hevc::hw` (the
adapter seam) + `codecs::video::hevc::decode` (the codec-api
`Decoder`) — the mirror of the H.264 5.F1/5.F2 shape, one spec
generation later. **There is no software HEVC decode, and none is
scheduled before ADR-001's conformance-gated software track produces
a validated decoder** (doc 04 §4.3: "ADR-001 hw-only, parser
self-build M, software decode `blocked` with next-step recorded").
Doc 04 §4.3 also carries the heavier-patent note: licensing
assessment for *distributing an HEVC decoder at all* is a §14 item
(doc 11 / ADR-010 territory) — the hw-first posture keeps that
decision with the OS adapters, not this crate.

- Date of evidence: **2026-10-25** (card 5.G2; parser evidence per
  5.G1, same date window).
- Governing decision: **ADR-001** (hw-first for H.264/HEVC, E2
  OS-ABI exception, truthful active-decoder reporting).
- Feature-matrix proposal (for the Lead's matrix pass):
  `codec-video-hevc` = `hw-only`: `probe`/`parse` done, `decode`
  behind the hw seam, `software_decode = blocked` on every platform,
  wasm32 = `blocked` (no OS decoder; WebCodecs is ADR-008 territory).

## Parse / Decode / Encode

- **Parse (done, 5.G1):** Annex-B + length-prefixed splitting,
  `hvcC` records (ISO/IEC 14496-15 §8.3.3.1), VPS/SPS/PPS
  (field-exact vs ffmpeg `trace_headers`/ffprobe on corpus lanes
  0044/0091/0100), slice-segment header prefix (the honest recorded
  subset: everything from short-term RPS on is deliberately
  unparsed — slice *data* is opaque bytes to an adapter anyway).
  Fuzz contract: total, typed, no panics.
- **Decode (5.G2, the seam):** `HevcDecoder` configures from `hvcC`
  or Annex-B extradata or in-band parameter sets (VPS **and** SPS/PPS
  — HEVC's outermost parameter set is part of the session offer),
  assembles access units per §7.4.2.4.4 (picture keys:
  `slice_pic_parameter_set_id`, `slice_pic_order_cnt_lsb` (absent for
  IDR — §7.4.8 pins POC 0), NAL type, layer/temporal ids,
  `pic_output_flag`, `no_output_of_prior_pics_flag`; AUD/EOS/EOB
  delimiters; end-of-packet closes an AU under length-prefixed
  framing per ISO/IEC 14496-15 §5.3.4.2), and feeds every picture —
  raw NAL bytes **plus** the parsed slice-segment facts — to a
  hardware session through `HevcHwDecoder::decode`. The spec's
  "previous NAL unit was not a VCL NAL unit" boundary condition is
  what separates an all-IDR stream's identical-header pictures
  (HEVC has no `idr_pic_id`; corpus 0044 is exactly that shape —
  56/56 AUs assembled). Output is `FrameStorage::OpaqueHandle`
  surfaces; the frame's `PixelFormat` is the SPS-derived presentation
  view (4:2:0/monochrome 8-bit → Nv12 with neutral chroma, 4:2:2 →
  Yuyv422; 4:4:4 and >8-bit — **Main 10, a real HEVC population** —
  are a typed `hevc.hw.surface_format` refusal: an honest vocabulary
  gap, `[PROPOSAL]`: media-types opaque-surface format extension).
- **Encode:** not planned (out of scope through Phase 7).

## The hardware seam (what 7.B1–7.B3 implement)

`crates/codecs/src/video/hevc/hw.rs` defines, and this card commits
as the stable adapter surface:

- `HevcHwDecoder` — one session: `configure(HevcHwStreamInfo)`
  (VPS + SPS + PPS lists, framing, conformance-window surface size),
  `decode(&HevcHwAccessUnit)` (one picture per call: NALs in stream
  order, VCL units carrying the parsed `SliceSegmentHeader` — which
  itself retains the NAL-header projection, unit type/layer/temporal
  ids), `flush` (drain), `backend_id` (ADR-001's active-decoder
  label). Synchronous, bounded-work, typed `HevcHwError`
  (Configure/Decode/DeviceLost).
- `HevcHwBridge` — the plug: adapter crates ship one bridge type
  that downcasts the negotiated `Arc<dyn HwAccelerator>` (the
  codec-api `as_any` seam) to their own concrete type and mints the
  session. `HevcHwPath::open` walks the installed bridges.
- `HevcHwFrame` carries no `interlaced` flag — HEVC has no field
  pictures (§7.4.2.4: interlaced sources are coded as frame pictures
  with VUI signalling); every emitted picture is a frame.
- The in-tree proof is the integration suite's **fake adapter**
  (accelerator + session + bridge) feeding real corpus bytes
  end-to-end — Annex-B in-band, `hvcC` + length-prefixed samples,
  pipeline-lag + flush, failure injection, and the full 0044 stream
  (every VCL unit reaches exactly one AU). No VA-API/VideoToolbox/
  Media Foundation code exists yet — that is exactly cards
  7.B1/7.B2/7.B3, which plug in without touching this crate (the
  bridge list is the only wiring).

## The honest fallback (typed, never silent)

ADR-001: machines without OS-decoder support get an honest typed
error, never a fake success. Implemented as **typed configure-time
refusals** (the engine learns before the first packet):

| Situation | Error kind | Context code |
|---|---|---|
| No accelerator negotiated | `Unsupported` | `hevc.hw.required` |
| Accelerator negotiated, no bridge claims it (the v0 in-tree state) | `Unsupported` | `hevc.hw.no_bridge` |
| Active SPS sampling has no PixelFormat vocabulary (4:4:4, >8-bit) | `Unsupported` | `hevc.hw.surface_format` |
| Session configure refused (device profile, surfaces) | `Unsupported` | `hevc.hw.configure` |
| Session decode failure / device lost | `Decoder{Bitstream}` / `Decoder{HardwareLost}` | `hevc.hw.decode` |

In-stream damage (truncated NALs, forbidden bits, emulation
violations, unparsable or context-ambiguous slices, orphan
continuation segments, truncated length prefixes) is skipped,
**counted**, and reported as `DecodeOutcome::Recovered{CorruptInput,
skipped}` — the decoder stays usable (bounded `MAX_PENDING_UNITS`
accumulator; MP §12). A NAL that parses under two PPS contexts
round-trip-matching both is refused as ambiguous rather than guessed.

## Known limitations (recorded, not hidden)

- The slice-segment header is the 5.G1 honest prefix: short-term
  RPS, SAO, deblocking and entry-point syntax are unparsed — the
  session receives raw NAL bytes for those, which is the form every
  OS decoder wants anyway; a full-header parser is a follow-up card
  if an adapter ever needs it.
- Main 10 / Rext >8-bit and 4:4:4 streams configure-refuse
  (`hevc.hw.surface_format`) — an honest media-types vocabulary gap
  (corpus has no such lane; C-V6 acquisition note per 5.G1).
- The "active SPS" for surface negotiation is the lowest-id
  PPS-referenced one; multi-parameter-set streams re-sync on their
  in-band activations (single-PS is the whole-corpus reality).
- The pts attached to an AU is its first VCL's packet pts; hw
  pipeline reorder is the session's `flush` contract (pinned by the
  fake-adapter lag test).
- Identical parameter-set re-activations are no-ops (streams that
  repeat VPS/SPS/PPS before every picture negotiate the session
  exactly once — pinned on the full 0044 run); a *changed* parameter
  set re-offers the stream view.

## VLC parity (the honest ceiling)

VLC decodes HEVC via `avcodec` (hardware priority; VLC's own build
notes call HEVC software decode "very slow"). Our mirror of that
posture is the seam + truthful matrix rows above; actual decode
arrives with the Phase-7 per-OS adapters. Until then an HEVC track
on any machine surfaces the typed `hevc.hw.*` refusal — doc 04
§4.3's requirement verbatim: the format is listed with its real
status, not smuggled in as "sometimes works".

<!--Record B: card 5.REC-2, dated 2026-10-24 (one day before Record
A). Superseded 2026-11-29 by the FX10-A07 amendment above. Kept
verbatim — history is not deleted.-->

## Record B — card 5.REC-2 (2026-10-24): claimed the seam not landed

# Video record — HEVC/H.265 (parser; decode blocked)

Records-consolidation entry (card 5.REC-2; evidence from card 5.G1,
finisher P5-G1F — the clean-room parser. The 5.G2 decode-path
integration card is NOT landed: wave-7 close lists it among the
remaining cards, so no decode-path seam exists for HEVC yet, unlike
H.264's 5.F2). Front-matter keys per doc 04 §6:

- id = `codec-video-hevc` (hw row `not_started`, software row
  `blocked` — both consistent with this record; evidence backfill
  proposed)
- status = **parser implemented; decode blocked** (roadmap §1.1: hw
  track `not_started` pending 7.B adapters; software `blocked` on the
  rusty_h265-class young-crate gate + ADR-010)
- phase = 5 (parser landed)
- fuzz_target = `fuzz_codec_hevc` (planned name; fuzz-lite in-tree
  today)
- crates = [] — none admitted
- self_built = [`codecs::video::hevc` (parser: nal/vps/sps/pps/hvcc/
  slice — ITU-T H.265 v4 clean-room per the 5.F1 pattern)]
- last_audit = 2026-10-24 (this consolidation; parser evidence
  2026-10-2x per 5.G1)

## Parse / Decode / Encode

- **Parser (landed 5.G1):** 2-byte NAL header (fzb/layer/tid +
  Table 7-1 classification incl. is_vcl/is_irap); Annex-B 3/4-byte
  start codes + length-prefixed AV walk; emulation-prevention removal
  (chained overlapping escapes, pinned on the real 0100 VPS); hvcC
  record (ISO 14496-15 §8.3.3.1); VPS (shared profile_tier_level +
  HRD walker); SPS (chroma/bit-depths/geometry/conformance-window/
  sub-layer ordering/CTB+transform sizes/VUI); PPS (ids/tile grid/
  loop-filter/QP); **slice-segment header prefix** — first-slice/
  IRAP no-output/pps-id/dependent+CTB address/type/output-flag/
  colour-plane/POC-lsb. Everything from short-term RPS on is
  deliberately unparsed (the honest recorded subset).
- **Decode: none.** No `Decoder` impl, no hw seam (that was 5.G2,
  un-landed); HEVC tracks refuse typed at the codec registry today.

## Evidence (Task 5.G1)

- **Corpus differential (live ffprobe 7.1.5):** 3/3 lanes PASS —
  profile/tier/level/resolution/chroma/depth all agree:

  | lane | entry form | verdict |
  |---|---|---|
  | 0044-raw-video.265 | raw Annex-B | Rext/Main/63, 360×640 (coded 368×640 + conf-win), 8-bit, poc_bits 8 — PASS |
  | 0091-bframe-storm.ts | ffmpeg `-c copy -f hevc` extraction | Main/Main/63, 480×360 — PASS |
  | 0100-mp4-video.mp4 | real hvcC via ffprobe extradata hex | Main/Main/93, 1024×768; 4 arrays (VPS/SPS/PPS/prefix-SEI) byte-verified vs the live record — PASS |

- **Independent cross-check:** the parser was verified against a
  from-scratch Python bit-level SPS walk (spec order) — every field
  agrees; the core was right where the inherited test expectations
  were wrong (8 failures fixed by correcting the tests, incl. a
  builder that omitted per-array `numNalus`).
- **Fuzz-lite:** 10k random buffers framed as VPS/SPS/PPS +
  annexb/hvcC walks; 5k mutations of the real 0100 parameter sets +
  hvcC; 2 000 whole-stream mutations of 0044 — no panics, no hangs,
  all failures typed `HevcError`.
- **Tests at card gate:** 479 passed / 0 failed (19 new hevc lib
  tests + 3 corpus integration tests); fmt + clippy clean.

## Honest gaps

- **No decode** (above) — 5.G2 un-landed; hw adapters are the Phase-7
  7.B cards, software blocked (rusty_h265 0.6.2 / rust_h265 0.1.0
  young/unproven + ADR-010 distribution legality — matrix
  `codec-video-hevc-software` blocked_reason).
- **Full slice-segment header unparsed** (RPS/SAO/deblocking/
  entry-points — out of the honest subset by design).
- **Main-10/Rext >8-bit and 4:4:4 depth lanes:** corpus has none
  (C-V6 acquisition note).
- **Sub-layer streams** (max_sub_layers>1): walked, no corpus lane.
- **TS/MP4 entry through our own demuxers:** the corpus lanes used
  ffmpeg extraction + ffprobe-hex seams (sibling cards own the real
  paths); 0038/0099 hevc-in-AVI SKIP — ffprobe itself reports codec
  unknown (AVI fourcc hack), no oracle to differ against.

## Next steps

1. 5.G2 decode-path integration (the H.264 5.F2 analog: hw seam +
   typed fallback) when scheduled; then 7.B adapters.
2. Phase-6 software decision point: rusty_h265-class candidates stay
   behind the conformance gate (the rusty_vp9/ruopus
   validate-then-admit pattern would apply).
3. C-V6 acquisition for Main-10/4:4:4 lanes; own-demuxer entry forms.
