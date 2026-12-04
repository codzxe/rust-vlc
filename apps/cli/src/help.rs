//! `--help` and `--version` generation (card 2.D2).
//!
//! **The card's requirement**: "`--help` generated from settings-schema"
//! (doc 05 §5.3: "`--help` text for settings-derived flags is generated
//! from the settings schema per MP §5"; doc 01 §2.8 apps/cli: "Flags
//! and `--help` are generated from `settings-schema`").
//!
//! The mechanism (honest interpretation, recorded): the settings-schema
//! crate owns generator **G2** (`GenTarget::CliHelp` → the committed
//! golden `schemas/generated/settings-help.txt`), and embeds the
//! authored schema (`schemas/settings.toml`) at compile time
//! (`runtime::embedded`). This module calls G2 over the embedded
//! schema — so the CLI's help is *generated from the same schema
//! source* the xtask golden is, with zero duplication of flag
//! metadata. The committed artifact doubles as the golden: the test
//! suite pins this module's output against it, so schema edits that
//! are not regenerated fail the CLI gate too.
//!
//! The help text follows the G2 artifact's own documented shape: a
//! usage/synopsis header (this module: the command catalog's playing
//! subset), then `lumen --help` lists **areas with counts**;
//! `lumen --help <area>` lists that area's flags — the VLC
//! `--longhelp` pattern, generated (doc 07 §5.3).
//!
//! # What is NOT generated here
//!
//! The subcommand synopsis is rendered from the command catalog *data*
//! (the served subset — see [`crate::dispatch`]), not a second table.
//! Product identity (`product.toml` name/logo) is not wired in v0 —
//! `--version` reports the crate version and says so `[PROPOSAL:
//! product-config joins with the rebrand-propagation card]`.

use commands::CommandId;
use settings_schema::{generate_str, GenTarget};

/// The served subcommand rows: (verb, catalog id, one-line help).
/// Source of truth for both `--help` and the REPL `help` verb; the
/// ids are cross-checked against the dispatch table by test.
pub const SUBCOMMANDS: &[(&str, &str, &str)] = &[
    (
        "open <path> [--start-time T] [--start-paused] [--no-video] [--no-audio]",
        "session.open",
        "open a media file (starts the interactive session)",
    ),
    ("close", "session.close", "close the session"),
    ("play", "playback.play", "play / resume"),
    ("pause", "playback.pause", "pause"),
    ("toggle", "playback.toggle-play-pause", "toggle play/pause"),
    (
        "stop",
        "playback.stop",
        "stop playback (the session survives)",
    ),
    (
        "seek 90s | +10s | -1m | 50% | chapter 3",
        "playback.seek",
        "seek (v0: reopen at the target through the engine's real transitions)",
    ),
    (
        "info",
        "media.get-info",
        "the media snapshot (container, duration, tracks)",
    ),
    ("time", "media.get-current-time", "current position"),
    ("duration", "media.get-duration", "media duration"),
    ("tracks", "tracks.list", "the track list"),
    (
        "volume <level> | mute <on|off> | balance <pos> | eq <dB> (machine mode)",
        "audio.set-volume / audio.get-volume / audio.set-mute / audio.set-balance / audio.set-eq",
        "the session's audio controls (volume, mute, balance + EQ, class S, answered with the applied truth)",
    ),
    (
        "subtitle-add <path> | subtitle-sync <ms> | subtitle-encoding <name> | subtitle-scale <f> (machine mode)",
        "tracks.set-subtitle-track / subtitle.add-file / subtitle.set-sync / subtitle.set-encoding / subtitle.set-scale",
        "the session's subtitle lane (sidecar files, sync/encoding/scale + track selection, class S/A, answered with the applied truth)",
    ),
    (
        "enqueue <path> | enqueue-many <items> | play-item <id> | next | prev | skip <n> | remove <id> | move <id> <i> | clear | set-shuffle <on|off> | set-repeat <off|one|all> | save <path> | load <path> (machine mode)",
        "playlist.enqueue / playlist.enqueue-many / playlist.play-item / playlist.next / playlist.prev / playlist.skip / playlist.remove / playlist.move / playlist.clear / playlist.set-shuffle / playlist.set-repeat / playlist.save / playlist.load",
        "the host's queue (ids from its counter, the applied shuffle/repeat modes, the open lifecycles of play-item/next/prev/skip; save/load through the playlist-file lane)",
    ),
    (
        "chapters | set-chapter <i> | bookmarks | add-bookmark <µs> | remove-bookmark <id> (machine mode)",
        "media.get-chapters / media.set-chapter / media.get-bookmarks / media.add-bookmark / media.remove-bookmark",
        "the session's chapter rows and bookmark list (set-chapter rides the seek lane; remove answers the updated list)",
    ),
    (
        "step-frame <next|previous> | set-video-track <sel> | set-audio-track <sel> | screenshot <path> (machine mode)",
        "playback.step-frame / tracks.set-video-track / tracks.set-audio-track / video.take-screenshot",
        "the frame-step seek, the A/V switch flow, and the renderer readback (class A; the arrival truths stream as wire events)",
    ),
    (
        "set-aspect-ratio <default|16:9> | set-crop <none|ratio|rect> | set-zoom <f> | video-set-delay <ms> | audio-set-delay <ms> (machine mode)",
        "video.set-aspect-ratio / video.set-crop / video.set-zoom / video.set-delay / audio.set-delay",
        "the session's geometry + A/V delay lane (crop/zoom/extent on the decoded frames, the PTS and ring schedule shifts; class S, answered with the applied truth)",
    ),
    (
        "engine-info",
        "system.get-engine-info",
        "engine self-description",
    ),
    (
        "commands",
        "system.list-commands",
        "the full command catalog (introspection)",
    ),
    (
        "setting get <area.key> | setting set <area.key> <value>",
        "config.get-setting / config.set-setting",
        "read/write a settings-schema key",
    ),
    (
        "decode-bench <path>",
        "(host verb)",
        "decode-to-null speed benchmark (ffmpeg parity): one BENCH line, argv-only",
    ),
    (
        "advance [ticks]",
        "(host verb)",
        "pump the engine N ticks — deterministic, no wall clock",
    ),
    ("help", "(host verb)", "this command list"),
    ("quit | q", "(host verb)", "leave the interactive session"),
];

/// The `--version` line.
#[must_use]
pub fn version_text() -> String {
    // [PROPOSAL: product.toml identity (name/brand) joins with the
    // rebrand-propagation wiring; v0 reports the crate's own version.]
    format!("lumen {}\n", env!("CARGO_PKG_VERSION")) // lumen-allow-literal: CLI argv0/usage prose — identity wiring pending (see help.rs [PROPOSAL])
}

/// The full `--help` text: synopsis + the generated areas index.
///
/// # Errors
/// [`String`] (an honest sentence) when the embedded schema is invalid
/// — a build-breaking state surfaced loudly rather than half-printed.
pub fn help_text() -> Result<String, String> {
    let generated = generated_help()?;
    let mut out = String::new();
    out.push_str(&version_text());
    out.push_str("The Lumen command-line player — headless host of the engine's first\n"); // lumen-allow-literal: CLI argv0/usage prose — identity wiring pending (see help.rs [PROPOSAL])
    out.push_str("vertical, driven through the one command layer (doc 05 §5.3).\n\n");
    out.push_str("Usage:\n");
    out.push_str("  lumen [OPTIONS] <COMMAND> [ARGS]     one-shot / interactive\n"); // lumen-allow-literal: CLI argv0/usage prose — identity wiring pending (see help.rs [PROPOSAL])
    out.push_str("  lumen --control-stdio                NDJSON machine mode\n"); // lumen-allow-literal: CLI argv0/usage prose — identity wiring pending (see help.rs [PROPOSAL])
    out.push_str("  lumen --help [AREA]                  this help / one settings area\n\n"); // lumen-allow-literal: CLI argv0/usage prose — identity wiring pending (see help.rs [PROPOSAL])
    out.push_str("Audio flags (the session's audio path is built at open):\n");
    out.push_str("  --audio-backend <null|auto>  the audio output backend the session's\n");
    out.push_str("      audio path is constructed with. `auto` (the default) prefers a\n");
    out.push_str("      real device backend when this build carries one (the audio-output\n");
    out.push_str("      `backend-cpal` feature) and falls back to the instrumented null\n");
    out.push_str("      backend otherwise; `null` forces the instrumented null backend —\n");
    out.push_str("      samples are counted (the sample counter is the session clock's\n");
    out.push_str("      truth source) and discarded: deterministic, no audio device.\n");
    out.push_str("  --no-audio                   skip the audio path entirely: no audio\n");
    out.push_str("      track selected, no audio pipeline built — the session clock runs\n");
    out.push_str("      on wall time. The argv form rides the `open` command (its own\n");
    out.push_str("      `--no-audio` is the per-command form of the same choice).\n\n");
    out.push_str("Commands (the playing subset of the command catalog):\n");
    for (verb, id, help) in SUBCOMMANDS {
        out.push_str(&format!("  {verb:<58} {id}\n      {help}\n"));
    }
    out.push_str("\nSettings-derived flags (--<area>-<key> <value>):\n");
    out.push_str("  `lumen --help` lists areas with counts; `lumen --help <area>` lists that\n"); // lumen-allow-literal: CLI argv0/usage prose — identity wiring pending (see help.rs [PROPOSAL])
    out.push_str("  area's flags (the VLC --longhelp pattern, generated).\n");
    out.push_str("  Reserved (non-settings) flags: -h/--help, -v/--version, --json,\n");
    out.push_str("  --control-stdio, --audio-backend <null|auto>, --no-audio.\n\n");
    out.push_str(&areas_block(&generated));
    Ok(out)
}

/// The `--help <area>` text: the synopsis header + that area's
/// generated flag section.
///
/// # Errors
/// [`String`] naming the known areas when `area` is not one of them.
pub fn help_for_area(area: &str) -> Result<String, String> {
    let generated = generated_help()?;
    let Some(section) = area_section(&generated, area) else {
        let known = known_areas(&generated).join(", ");
        return Err(format!(
            "unknown settings area `{area}` — known areas: {known}"
        ));
    };
    let mut out = String::new();
    out.push_str(&version_text());
    out.push_str("Settings area `");
    out.push_str(area);
    out.push_str("` (generated from schemas/settings.toml — the G2 golden text).\n\n");
    out.push_str(&section);
    Ok(out)
}

/// The G2 generator over the embedded schema (the single call every
/// help path funnels through).
fn generated_help() -> Result<String, String> {
    let schema = settings_schema::runtime::embedded()
        .map_err(|err| format!("the embedded settings schema is invalid: {err}"))?;
    Ok(generate_str(schema, GenTarget::CliHelp))
}

/// The `Areas:` index block of the generated text (from the `Areas:`
/// marker to the blank line that ends the block).
#[must_use]
pub fn areas_block(generated: &str) -> String {
    let mut out = String::from("Areas:\n");
    let mut in_block = false;
    for line in generated.lines() {
        if !in_block {
            in_block = line == "Areas:";
            continue;
        }
        if line.is_empty() {
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// One area's flag section: from the area's header line (the bare
/// `screen` or `screen (annotation)` line) to the next area header or
/// the end — the G2 emitter's own section shape.
#[must_use]
pub fn area_section(generated: &str, area: &str) -> Option<String> {
    let areas = known_areas(generated);
    if !areas.iter().any(|known| known == area) {
        return None;
    }
    let header_exact = format!("{area}\n");
    let header_annotated = format!("{area} (");
    let mut out = String::new();
    let mut collecting = false;
    for line in generated.lines() {
        let is_header =
            line == area || (line.starts_with(&header_annotated) && line.ends_with(')'));
        if collecting {
            // The next area's header ends this section.
            if areas.iter().any(|other| {
                other != area
                    && (line == other.as_str()
                        || (line.starts_with(&format!("{other} (")) && line.ends_with(')')))
            }) {
                break;
            }
            out.push_str(line);
            out.push('\n');
        } else if is_header || format!("{line}\n") == header_exact {
            collecting = true;
            out.push_str(line);
            out.push('\n');
        }
    }
    if collecting {
        while out.ends_with("\n\n") {
            out.pop();
        }
        Some(out)
    } else {
        None
    }
}

/// The known area ids, parsed from the generated `Areas:` block.
#[must_use]
pub fn known_areas(generated: &str) -> Vec<String> {
    let mut areas = Vec::new();
    let mut in_block = false;
    for line in generated.lines() {
        if !in_block {
            in_block = line == "Areas:";
            continue;
        }
        if line.is_empty() {
            break;
        }
        // Rows: "  <area>  <count> options[  (annotation)]".
        let trimmed = line.trim_start();
        if let Some((name, _rest)) = trimmed.split_once(char::is_whitespace) {
            areas.push(name.to_string());
        }
    }
    areas
}

/// The catalog ids the synopsis claims — the dispatch table's served
/// set is tested against this (see `dispatch::SERVED`). Shared
/// synopsis lines name several ids (the settings row: get + set; the
/// audio row: set-volume + get-volume + set-mute + set-balance +
/// set-eq).
#[must_use]
pub fn synopsis_catalog_ids() -> Vec<CommandId> {
    SUBCOMMANDS
        .iter()
        .flat_map(|(_, id, _)| catalog_ids(id))
        .collect()
}

/// Parse a synopsis id string into the catalog enum(s) it names.
fn catalog_ids(id: &str) -> Vec<CommandId> {
    match id {
        "session.open" => vec![CommandId::SessionOpen],
        "session.close" => vec![CommandId::SessionClose],
        "playback.play" => vec![CommandId::PlaybackPlay],
        "playback.pause" => vec![CommandId::PlaybackPause],
        "playback.toggle-play-pause" => vec![CommandId::PlaybackTogglePlayPause],
        "playback.stop" => vec![CommandId::PlaybackStop],
        "playback.seek" => vec![CommandId::PlaybackSeek],
        "media.get-info" => vec![CommandId::MediaGetInfo],
        "media.get-current-time" => vec![CommandId::MediaGetCurrentTime],
        "media.get-duration" => vec![CommandId::MediaGetDuration],
        "tracks.list" => vec![CommandId::TracksList],
        "audio.set-volume / audio.get-volume / audio.set-mute / audio.set-balance / audio.set-eq" =>
        {
            vec![
                CommandId::AudioSetVolume,
                CommandId::AudioGetVolume,
                CommandId::AudioSetMute,
                CommandId::AudioSetBalance,
                CommandId::AudioSetEq,
            ]
        }
        "tracks.set-subtitle-track / subtitle.add-file / subtitle.set-sync / subtitle.set-encoding / subtitle.set-scale" =>
        {
            vec![
                CommandId::TracksSetSubtitleTrack,
                CommandId::SubtitleAddFile,
                CommandId::SubtitleSetSync,
                CommandId::SubtitleSetEncoding,
                CommandId::SubtitleSetScale,
            ]
        }
        "playlist.enqueue / playlist.enqueue-many / playlist.play-item / playlist.next / playlist.prev / playlist.skip / playlist.remove / playlist.move / playlist.clear / playlist.set-shuffle / playlist.set-repeat / playlist.save / playlist.load" =>
        {
            vec![
                CommandId::PlaylistEnqueue,
                CommandId::PlaylistEnqueueMany,
                CommandId::PlaylistPlayItem,
                CommandId::PlaylistNext,
                CommandId::PlaylistPrev,
                CommandId::PlaylistSkip,
                CommandId::PlaylistRemove,
                CommandId::PlaylistMove,
                CommandId::PlaylistClear,
                CommandId::PlaylistSetShuffle,
                CommandId::PlaylistSetRepeat,
                CommandId::PlaylistSave,
                CommandId::PlaylistLoad,
            ]
        }
        "media.get-chapters / media.set-chapter / media.get-bookmarks / media.add-bookmark / media.remove-bookmark" =>
        {
            vec![
                CommandId::MediaGetChapters,
                CommandId::MediaSetChapter,
                CommandId::MediaGetBookmarks,
                CommandId::MediaAddBookmark,
                CommandId::MediaRemoveBookmark,
            ]
        }
        "playback.step-frame / tracks.set-video-track / tracks.set-audio-track / video.take-screenshot" =>
        {
            vec![
                CommandId::PlaybackStepFrame,
                CommandId::TracksSetVideoTrack,
                CommandId::TracksSetAudioTrack,
                CommandId::VideoTakeScreenshot,
            ]
        }
        "video.set-aspect-ratio / video.set-crop / video.set-zoom / video.set-delay / audio.set-delay" =>
        {
            vec![
                CommandId::VideoSetAspectRatio,
                CommandId::VideoSetCrop,
                CommandId::VideoSetZoom,
                CommandId::VideoSetDelay,
                CommandId::AudioSetDelay,
            ]
        }
        "system.get-engine-info" => vec![CommandId::SystemGetEngineInfo],
        "system.list-commands" => vec![CommandId::SystemListCommands],
        "config.get-setting / config.set-setting" => {
            vec![CommandId::ConfigGetSetting, CommandId::ConfigSetSetting]
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The embedded schema's G2 output IS the committed golden's byte
    /// stream (drift-tie: editing settings.toml without regenerating
    /// fails here AND the xtask `schema-gen --check`).
    #[test]
    fn generated_help_matches_the_committed_artifact() {
        let artifact = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../schemas/generated/settings-help.txt"
        ))
        .unwrap_or_default();
        assert!(!artifact.is_empty(), "the committed G2 artifact is missing");
        let generated = match generated_help() {
            Ok(text) => text,
            Err(err) => unreachable!("{err}"),
        };
        assert_eq!(generated, artifact);
    }

    /// The Areas index lists exactly the screens the seed's `[[setting]]`
    /// rows place themselves on — with true per-screen counts and the
    /// engine-internal annotation. The expectation is DERIVED from
    /// `schemas/settings.toml` (the single source of truth) by an
    /// independent raw-TOML read, never pinned as a second literal: a
    /// seed that legitimately grows (c71cd5a grew it 27 entries / 6→7
    /// screens) can never strand this test stale again — only a real
    /// seed→schema→G2 pipeline defect can fail it (phase-7 gate OF-2).
    #[test]
    fn areas_block_lists_every_screen_the_seed_declares() {
        let generated = match generated_help() {
            Ok(text) => text,
            Err(err) => unreachable!("{err}"),
        };
        let seed_path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas/settings.toml");
        let seed_text = std::fs::read_to_string(&seed_path).unwrap_or_else(|err| {
            unreachable!(
                "reading the committed seed ({}): {err}",
                seed_path.display()
            )
        });
        let seed = toml::from_str::<toml::Table>(&seed_text)
            .unwrap_or_else(|err| unreachable!("parsing the committed seed: {err}"));
        let entries = seed
            .get("setting")
            .and_then(toml::Value::as_array)
            .unwrap_or_else(|| unreachable!("the seed carries no [[setting]] rows"));
        fn placement_of(entry: &toml::Value) -> Option<&toml::Table> {
            entry.get("placement").and_then(toml::Value::as_table)
        }
        fn screen_of(entry: &toml::Value) -> &str {
            placement_of(entry)
                .and_then(|placement| placement.get("screen"))
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
        }
        // The G2 emitter's own rule: sorted, deduped `placement.screen`.
        let mut screens: Vec<&str> = entries.iter().map(screen_of).collect();
        screens.sort_unstable();
        screens.dedup();

        // Rebuild the whole expected block (mirrors the emitter's row
        // shape: `  <screen> <count> options[  (engine-internal…)]`).
        let mut expected = String::from("Areas:\n");
        for screen in &screens {
            let on_screen: Vec<&toml::Value> = entries
                .iter()
                .filter(|entry| screen_of(entry) == *screen)
                .collect();
            let count = on_screen.len();
            let plural = if count == 1 { "option" } else { "options" };
            let internal = on_screen.iter().all(|entry| {
                placement_of(entry)
                    .and_then(|placement| placement.get("ui"))
                    .and_then(toml::Value::as_bool)
                    .is_some_and(|ui| !ui)
            });
            let annotation = if internal {
                "  (engine-internal: ui = false)"
            } else {
                ""
            };
            expected.push_str(&format!("  {screen:<14} {count} {plural}{annotation}\n"));
        }
        assert_eq!(
            areas_block(&generated),
            expected,
            "the Areas index must mirror the seed: its screens (sorted), \
             per-screen option counts and engine-internal annotations"
        );
        assert_eq!(known_areas(&generated), screens);
    }

    #[test]
    fn area_section_slices_engine_and_rejects_unknown() {
        let generated = match generated_help() {
            Ok(text) => text,
            Err(err) => unreachable!("{err}"),
        };
        let section = match area_section(&generated, "engine") {
            Some(text) => text,
            None => unreachable!("engine section missing"),
        };
        assert!(section.starts_with("engine (engine-internal: ui = false)"));
        assert!(section.contains("--engine-log-level <error|warn|info|debug|trace>"));
        assert!(section.contains("settings.engine.log-level"));
        // The section ends before the next area header.
        assert!(!section.contains("--global-language"));
        assert!(area_section(&generated, "no-such-area").is_none());
        // An area whose name prefixes another still slices exactly.
        let playback = match area_section(&generated, "playback") {
            Some(text) => text,
            None => unreachable!("playback section missing"),
        };
        assert!(playback.starts_with("playback\n"));
    }

    #[test]
    fn help_for_area_names_known_areas_on_error() {
        match help_for_area("bogus") {
            Err(message) => assert!(message.contains("playback"), "{message}"),
            Ok(_) => unreachable!("bogus area must be refused"),
        }
        let text = match help_for_area("global") {
            Ok(text) => text,
            Err(err) => unreachable!("{err}"),
        };
        assert!(text.contains("--global-language <en-US>"));
    }

    #[test]
    fn synopsis_ids_parse_and_cover_the_served_set() {
        let ids = synopsis_catalog_ids();
        assert_eq!(
            ids.len(),
            52,
            "one per catalog-serving synopsis row (the settings row counts twice, the audio and subtitle rows five times each, the FX10 rows thirteen + five + four, the FX14-A04 geometry row five)"
        );
        // Distinct by construction of the table; spot-pin two.
        assert!(ids.contains(&CommandId::SessionOpen));
        assert!(ids.contains(&CommandId::PlaybackSeek));
        assert!(ids.contains(&CommandId::ConfigSetSetting));
        // The F1.1c audio-control row parses to its five catalog ids.
        assert!(ids.contains(&CommandId::AudioSetVolume));
        assert!(ids.contains(&CommandId::AudioGetVolume));
        assert!(ids.contains(&CommandId::AudioSetMute));
        assert!(ids.contains(&CommandId::AudioSetBalance));
        assert!(ids.contains(&CommandId::AudioSetEq));
        // The FX9-A01 subtitle row parses to its five catalog ids.
        assert!(ids.contains(&CommandId::TracksSetSubtitleTrack));
        assert!(ids.contains(&CommandId::SubtitleAddFile));
        assert!(ids.contains(&CommandId::SubtitleSetSync));
        assert!(ids.contains(&CommandId::SubtitleSetEncoding));
        assert!(ids.contains(&CommandId::SubtitleSetScale));
        // The FX10-A08 playlist row parses to its thirteen catalog ids.
        assert!(ids.contains(&CommandId::PlaylistEnqueue));
        assert!(ids.contains(&CommandId::PlaylistEnqueueMany));
        assert!(ids.contains(&CommandId::PlaylistPlayItem));
        assert!(ids.contains(&CommandId::PlaylistNext));
        assert!(ids.contains(&CommandId::PlaylistPrev));
        assert!(ids.contains(&CommandId::PlaylistSkip));
        assert!(ids.contains(&CommandId::PlaylistRemove));
        assert!(ids.contains(&CommandId::PlaylistMove));
        assert!(ids.contains(&CommandId::PlaylistClear));
        assert!(ids.contains(&CommandId::PlaylistSetShuffle));
        assert!(ids.contains(&CommandId::PlaylistSetRepeat));
        assert!(ids.contains(&CommandId::PlaylistSave));
        assert!(ids.contains(&CommandId::PlaylistLoad));
        // The FX10-A08 chapters/bookmarks row parses to its five ids.
        assert!(ids.contains(&CommandId::MediaGetChapters));
        assert!(ids.contains(&CommandId::MediaSetChapter));
        assert!(ids.contains(&CommandId::MediaGetBookmarks));
        assert!(ids.contains(&CommandId::MediaAddBookmark));
        assert!(ids.contains(&CommandId::MediaRemoveBookmark));
        // The FX10-A08 step-frame/track-select/screenshot row parses to
        // its four ids.
        assert!(ids.contains(&CommandId::PlaybackStepFrame));
        assert!(ids.contains(&CommandId::TracksSetVideoTrack));
        assert!(ids.contains(&CommandId::TracksSetAudioTrack));
        assert!(ids.contains(&CommandId::VideoTakeScreenshot));
        // The FX14-A04 geometry/delay row parses to its five catalog ids.
        assert!(ids.contains(&CommandId::VideoSetAspectRatio));
        assert!(ids.contains(&CommandId::VideoSetCrop));
        assert!(ids.contains(&CommandId::VideoSetZoom));
        assert!(ids.contains(&CommandId::VideoSetDelay));
        assert!(ids.contains(&CommandId::AudioSetDelay));
    }
}
