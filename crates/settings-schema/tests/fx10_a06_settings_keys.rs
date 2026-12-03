//! FX10-A06 — the engine-side persistence seed keys (FIX-PLAN §5 F3.2,
//! engine-side hooks only; the UI persistence lane is FX11).
//!
//! The seed grew eight `[[setting]]` rows — `audio.eq-low` / `audio.eq-mid`
//! / `audio.eq-high` / `audio.eq-preamp` / `audio.balance` / `audio.mute`
//! / `video.screenshot-dir` / `video.screenshot-template` — all placed on
//! the `engine` screen (`ui = false`, `advanced = true`, the
//! `engine.log-level` precedent). These tests ride the REAL embedded
//! runtime ([`settings_schema::runtime::embedded()`] — `include_str!` of
//! the committed seed) and the committed generated artifacts:
//!
//! * every new key answers [`settings_schema::runtime::schema_meta`]
//!   with the right type / default / range / placement / flag;
//! * [`settings_schema::runtime::validate_value`] accepts in-range
//!   values and refuses out-of-range / bad-type / empty-path writes;
//! * the D3 reserved-flag rule holds (area-prefixed flag bodies never
//!   EQUAL the reserved subcommand words — `mute`/`screenshot` are
//!   reserved, `audio-mute`/`video-screenshot-dir` are not);
//! * the three committed artifacts self-report the new shape (the
//!   integration.rs `seed_shape_is_what_every_committed_artifact_self_reports`
//!   style, extended to the new keys) and are byte-identical to the
//!   embedded schema's own generated output (the c71cd5a drift-tie class:
//!   editing the seed without regenerating fails here AND the xtask
//!   `schema-gen --check`).

use std::fs;
use std::path::PathBuf;

use settings_schema::DefaultValue;
use settings_schema::Domain;
use settings_schema::GenTarget;
use settings_schema::generate_str;
use settings_schema::runtime::embedded;
use settings_schema::runtime::schema_meta;
use settings_schema::runtime::validate_value;
use settings_schema::validate;
use settings_schema::validate::RESERVED_CLI_FLAGS;
use settings_schema::validate::RESERVED_CLI_SUBCOMMANDS;

/// The Lumen workspace root (this file lives in crates/settings-schema/tests).
fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Render a `Result` into a comparable string (no unwraps — lint rule).
fn rendered<T, E: std::fmt::Display>(result: Result<T, E>) -> String {
    match result {
        Ok(_) => String::new(),
        Err(err) => err.to_string(),
    }
}

/// The eight FX10-A06 keys with their expected seed truth:
/// (key, type tag, cli flag, order, expected default, expected range).
fn new_keys() -> Vec<(&'static str, &'static str, &'static str, u32, toml::Value, Option<(f64, f64)>)> {
    vec![
        (
            "audio.eq-low",
            "float",
            "--audio-eq-low",
            70,
            toml::Value::Float(0.0),
            Some((-40.0, 40.0)),
        ),
        (
            "audio.eq-mid",
            "float",
            "--audio-eq-mid",
            80,
            toml::Value::Float(0.0),
            Some((-40.0, 40.0)),
        ),
        (
            "audio.eq-high",
            "float",
            "--audio-eq-high",
            90,
            toml::Value::Float(0.0),
            Some((-40.0, 40.0)),
        ),
        (
            "audio.eq-preamp",
            "float",
            "--audio-eq-preamp",
            100,
            toml::Value::Float(0.0),
            Some((-40.0, 40.0)),
        ),
        (
            "audio.balance",
            "float",
            "--audio-balance",
            110,
            toml::Value::Float(0.0),
            Some((-1.0, 1.0)),
        ),
        (
            "audio.mute",
            "bool",
            "--audio-mute",
            120,
            toml::Value::Boolean(false),
            None,
        ),
        (
            "video.screenshot-dir",
            "path",
            "--video-screenshot-dir",
            130,
            toml::Value::String(String::new()),
            None,
        ),
        (
            "video.screenshot-template",
            "string",
            "--video-screenshot-template",
            140,
            toml::Value::String("lumen-%ts%.png".to_owned()),
            None,
        ),
    ]
}

#[test]
fn fx10_a06_schema_meta_answers_every_new_key() {
    // embedded() parses AND self-validates (D2–D6) the committed seed on
    // first use — a seed that breaks any D-rule fails here first.
    assert_eq!(rendered(embedded()), "", "the committed seed must self-validate");

    for (key, ty, flag, order, expected_default, expected_range) in new_keys() {
        let meta = match schema_meta(key) {
            Ok(meta) => meta,
            Err(err) => {
                assert_eq!(String::new(), err.to_string(), "{key} must be a setting");
                return;
            }
        };
        assert_eq!(meta.ty.as_str(), ty, "{key} type");
        assert_eq!(
            meta.default,
            DefaultValue::Literal(expected_default.clone()),
            "{key} default"
        );
        let got_range = match &meta.domain {
            Domain::Range(range) => Some((range.min, range.max)),
            Domain::Enumeration(_) | Domain::Unconstrained => None,
        };
        assert_eq!(got_range, expected_range, "{key} range");
        // The engine.log-level precedent: engine screen, internal section,
        // never rendered (ui = false), D5's advanced = true companion.
        assert_eq!(meta.placement.screen, "engine", "{key} screen");
        assert_eq!(meta.placement.section, "internal", "{key} section");
        assert_eq!(meta.placement.order, order, "{key} order");
        assert!(!meta.placement.ui, "{key} — engine-internal, never rendered");
        assert!(meta.advanced, "{key} — D5: ui = false requires advanced");
        assert_eq!(meta.cli.flag, flag, "{key} cli flag");
        assert!(meta.cli.short.is_empty(), "{key} has no short flag");
        assert!(meta.feature_gate.is_empty(), "{key} is ungated");
        assert!(!meta.restart_required, "{key} applies live, no restart");
        assert_eq!(meta.since, "0.1.0", "{key} since");
    }
}

#[test]
fn fx10_a06_validate_value_accepts_in_range_and_refuses_violations() {
    // In-range writes pass the real runtime seam (the config.set-setting
    // surface — runtime.rs:73).
    assert!(validate_value("audio.eq-low", &0.0.into()).is_ok());
    assert!(validate_value("audio.eq-low", &(-40.0).into()).is_ok());
    assert!(validate_value("audio.eq-low", &40.0.into()).is_ok());
    assert!(validate_value("audio.eq-mid", &(-6.5).into()).is_ok());
    assert!(validate_value("audio.eq-high", &12.25.into()).is_ok());
    assert!(validate_value("audio.eq-preamp", &3.0.into()).is_ok());
    assert!(validate_value("audio.balance", &(-1.0).into()).is_ok());
    assert!(validate_value("audio.balance", &0.5.into()).is_ok());
    assert!(validate_value("audio.balance", &1.0.into()).is_ok());
    assert!(validate_value("audio.mute", &true.into()).is_ok());
    assert!(validate_value("audio.mute", &false.into()).is_ok());
    assert!(
        validate_value("video.screenshot-dir", &"/tmp/lumen-shots".into()).is_ok(),
        "a configured screenshot directory is a valid write"
    );
    assert!(
        validate_value("video.screenshot-template", &"lumen-%n%.png".into()).is_ok(),
        "any non-empty template string is a valid write"
    );

    // Out-of-range writes refuse with V-RANGE — never clamped (MP §5).
    let msg = rendered(validate_value("audio.eq-low", &40.5.into()));
    assert!(msg.contains("V-RANGE") && msg.contains("-40..=40"), "{msg}");
    let msg = rendered(validate_value("audio.eq-low", &(-40.5).into()));
    assert!(msg.contains("V-RANGE") && msg.contains("-40..=40"), "{msg}");
    let msg = rendered(validate_value("audio.eq-preamp", &100.0.into()));
    assert!(msg.contains("V-RANGE") && msg.contains("-40..=40"), "{msg}");
    let msg = rendered(validate_value("audio.balance", &1.5.into()));
    assert!(msg.contains("V-RANGE") && msg.contains("-1..=1"), "{msg}");
    let msg = rendered(validate_value("audio.balance", &(-1.01).into()));
    assert!(msg.contains("V-RANGE") && msg.contains("-1..=1"), "{msg}");

    // Bad types refuse with V-TYPE.
    let msg = rendered(validate_value("audio.eq-low", &"0".into()));
    assert!(msg.contains("V-TYPE"), "{msg}");
    let msg = rendered(validate_value("audio.balance", &"center".into()));
    assert!(msg.contains("V-TYPE"), "{msg}");
    let msg = rendered(validate_value("audio.mute", &"no".into()));
    assert!(msg.contains("V-TYPE"), "{msg}");
    let msg = rendered(validate_value("audio.mute", &1.into()));
    assert!(msg.contains("V-TYPE"), "{msg}");
    let msg = rendered(validate_value("video.screenshot-template", &false.into()));
    assert!(msg.contains("V-TYPE"), "{msg}");
    let msg = rendered(validate_value("video.screenshot-dir", &42.into()));
    assert!(msg.contains("V-TYPE"), "{msg}");

    // The seed's EMPTY path default is the documented "unconfigured" state
    // (parse.rs's w26 Lead exception); the runtime write seam stays strict
    // (G4): an empty path write is refused, never silently accepted.
    let msg = rendered(validate_value("video.screenshot-dir", &"".into()));
    assert!(msg.contains("V-FORMAT") && msg.contains("paths cannot be empty"), "{msg}");
}

#[test]
fn fx10_a06_flags_stay_disjoint_from_the_reserved_words() {
    for flag in [
        "--audio-eq-low",
        "--audio-eq-mid",
        "--audio-eq-high",
        "--audio-eq-preamp",
        "--audio-balance",
        "--audio-mute",
        "--video-screenshot-dir",
        "--video-screenshot-template",
    ] {
        assert!(!RESERVED_CLI_FLAGS.contains(&flag), "{flag} is not reserved");
        let body = flag.trim_start_matches('-');
        assert!(
            !RESERVED_CLI_SUBCOMMANDS.contains(&body),
            "{flag}'s body `{body}` must not EQUAL a reserved subcommand word \
             (rule D3): `mute` and `screenshot` are reserved, the area-prefixed \
             `audio-mute` / `video-screenshot-dir` bodies are not"
        );
    }
    // And the grown seed as a whole still carries zero D-rule findings.
    let schema = match embedded() {
        Ok(schema) => schema,
        Err(err) => {
            assert_eq!(String::new(), err.to_string(), "the seed must self-validate");
            return;
        }
    };
    let diags = validate(schema, None);
    assert!(
        diags.is_empty(),
        "D2–D6 (sans the product join) must hold for the grown seed: {diags:?}"
    );
}

#[test]
fn fx10_a06_committed_artifacts_self_report_the_new_shape() {
    let root = repo_root();
    let seed_text = fs::read_to_string(root.join("schemas/settings.toml")).unwrap_or_default();
    assert!(!seed_text.is_empty(), "the committed seed is missing");
    let seed = match toml::from_str::<toml::Table>(&seed_text) {
        Ok(table) => table,
        Err(err) => {
            assert_eq!(String::new(), err.to_string(), "the seed must parse");
            return;
        }
    };
    let entries = seed
        .get("setting")
        .and_then(toml::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let known_areas = seed
        .get("areas")
        .and_then(toml::Value::as_table)
        .and_then(|areas| areas.get("known"))
        .and_then(toml::Value::as_array)
        .cloned()
        .unwrap_or_default();

    fn screen_of(entry: &toml::Value) -> &str {
        entry
            .get("placement")
            .and_then(toml::Value::as_table)
            .and_then(|placement| placement.get("screen"))
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
    }

    // The eight FX10-A06 keys ride the ENGINE screen in the raw seed itself
    // (independent of the crate under test — the integration.rs:151 rule
    // that the raw TOML, not the library, answers shape questions).
    let new_keys = [
        "audio.eq-low",
        "audio.eq-mid",
        "audio.eq-high",
        "audio.eq-preamp",
        "audio.balance",
        "audio.mute",
        "video.screenshot-dir",
        "video.screenshot-template",
    ];
    let mut on_engine_screen = 0;
    for new_key in new_keys {
        let hits = entries
            .iter()
            .filter(|entry| {
                entry.get("key").and_then(toml::Value::as_str) == Some(new_key)
            })
            .count();
        assert_eq!(hits, 1, "`{new_key}` must be exactly one [[setting]] row");
        let placed = entries
            .iter()
            .find(|entry| entry.get("key").and_then(toml::Value::as_str) == Some(new_key));
        if let Some(entry) = placed {
            assert_eq!(screen_of(entry), "engine", "`{new_key}` rides the engine screen");
            let placement = entry.get("placement").and_then(toml::Value::as_table);
            let ui = placement
                .and_then(|placement| placement.get("ui"))
                .and_then(toml::Value::as_bool);
            assert_eq!(ui, Some(false), "`{new_key}` is engine-internal (ui = false)");
            let advanced = entry.get("advanced").and_then(toml::Value::as_bool);
            assert_eq!(advanced, Some(true), "`{new_key}` sets advanced (D5)");
            on_engine_screen += 1;
        }
    }
    assert_eq!(on_engine_screen, new_keys.len());

    let mut screens: Vec<&str> = entries.iter().map(screen_of).collect();
    screens.sort_unstable();
    screens.dedup();
    let engine_count = entries
        .iter()
        .filter(|entry| screen_of(entry) == "engine")
        .count();
    // 6 pre-existing engine-internal rows + the 8 new keys (14 this wave;
    // derived, never pinned — the seed is the single source of truth).
    assert!(engine_count >= 14, "engine screen lost rows: {engine_count}");

    // G1 header self-reports the seed's shape (integration.rs:151 style).
    let types = fs::read_to_string(root.join("schemas/generated/settings.d.ts"))
        .unwrap_or_default();
    assert!(
        types.contains(&format!(
            "// {} entries across {} screen(s) ({} known areas).",
            entries.len(),
            screens.len(),
            known_areas.len()
        )),
        "settings.d.ts must self-report {} entries / {} screens / {} areas",
        entries.len(),
        screens.len(),
        known_areas.len()
    );
    for key in new_keys {
        assert!(types.contains(&format!("  | '{key}'")), "G1 key row {key}");
    }

    // G2: the Areas index row and the eight new flag blocks.
    let help = fs::read_to_string(root.join("schemas/generated/settings-help.txt"))
        .unwrap_or_default();
    assert!(
        help.contains(&format!(
            "  {:<14} {} options  (engine-internal: ui = false)",
            "engine", engine_count
        )),
        "the engine Areas row must count all {engine_count} engine-screen options"
    );
    for block in [
        "  --audio-eq-low <-40..40>  [advanced]\n      settings.audio.eq-low\n      default: 0.0",
        "  --audio-eq-mid <-40..40>  [advanced]\n      settings.audio.eq-mid\n      default: 0.0",
        "  --audio-eq-high <-40..40>  [advanced]\n      settings.audio.eq-high\n      default: 0.0",
        "  --audio-eq-preamp <-40..40>  [advanced]\n      settings.audio.eq-preamp\n      default: 0.0",
        "  --audio-balance <-1..1>  [advanced]\n      settings.audio.balance\n      default: 0.0",
        "  --audio-mute <on|off>  [advanced]\n      settings.audio.mute\n      default: false",
        "  --video-screenshot-dir <path>  [advanced]\n      settings.video.screenshot-dir\n      default: \"\"",
        "  --video-screenshot-template <string>  [advanced]\n      settings.video.screenshot-template\n      default: \"lumen-%ts%.png\"",
    ] {
        assert!(help.contains(block), "G2 flag block missing:\n{block}");
    }

    // G3: the header and the eight new per-key table rows.
    let docs = fs::read_to_string(root.join("schemas/generated/settings-docs.md"))
        .unwrap_or_default();
    assert!(
        docs.contains(&format!(
            "{} entries across {} screen(s) of {} known areas.",
            entries.len(),
            screens.len(),
            known_areas.len()
        )),
        "settings-docs.md must self-report {} entries / {} screens / {} areas",
        entries.len(),
        screens.len(),
        known_areas.len()
    );
    for row in [
        "| `audio.eq-low` (advanced) | `float` | `0.0` | -40..40 | 0.1.0 | — | `--audio-eq-low` | — |",
        "| `audio.eq-mid` (advanced) | `float` | `0.0` | -40..40 | 0.1.0 | — | `--audio-eq-mid` | — |",
        "| `audio.eq-high` (advanced) | `float` | `0.0` | -40..40 | 0.1.0 | — | `--audio-eq-high` | — |",
        "| `audio.eq-preamp` (advanced) | `float` | `0.0` | -40..40 | 0.1.0 | — | `--audio-eq-preamp` | — |",
        "| `audio.balance` (advanced) | `float` | `0.0` | -1..1 | 0.1.0 | — | `--audio-balance` | — |",
        "| `audio.mute` (advanced) | `bool` | `false` | — | 0.1.0 | — | `--audio-mute` | — |",
        "| `video.screenshot-dir` (advanced) | `path` | `\"\"` | — | 0.1.0 | — | `--video-screenshot-dir` | — |",
        "| `video.screenshot-template` (advanced) | `string` | `\"lumen-%ts%.png\"` | — | 0.1.0 | — | `--video-screenshot-template` | — |",
    ] {
        assert!(docs.contains(row), "G3 table row missing:\n{row}");
    }
}

/// The drift-tie (the c71cd5a class, apps/cli/src/help.rs:333-345's golden
/// extended to all three artifacts): the committed artifacts must be
/// byte-identical to what the embedded seed's own generators produce. The
/// artifacts were hand-applied from emit.rs's format rules in this wave
/// (cargo is central-only) — this test is the proof they landed byte-exact,
/// and the central `cargo xtask schema-gen --check` re-run is the second,
/// independent gate.
#[test]
fn fx10_a06_generated_artifacts_match_the_committed_bytes() {
    let schema = match embedded() {
        Ok(schema) => schema,
        Err(err) => {
            assert_eq!(String::new(), err.to_string(), "the seed must self-validate");
            return;
        }
    };
    let root = repo_root();
    for (target, path) in [
        (GenTarget::TsTypes, "schemas/generated/settings.d.ts"),
        (GenTarget::CliHelp, "schemas/generated/settings-help.txt"),
        (GenTarget::Docs, "schemas/generated/settings-docs.md"),
    ] {
        let committed = fs::read_to_string(root.join(path)).unwrap_or_default();
        assert!(!committed.is_empty(), "missing committed artifact {path}");
        assert_eq!(
            generate_str(schema, target),
            committed,
            "{path} must be byte-identical to the embedded seed's generated output — \
             regenerate with `cargo xtask schema-gen` and commit the refreshed file"
        );
    }
}
