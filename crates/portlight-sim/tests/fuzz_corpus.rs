//! Deterministic seed-corpus and mutation fuzz regression suite for `portlight-sim`
//! untrusted-input boundaries: script parser/dispatcher, JSON save loader/migrator,
//! slot-filename sanitizer, and custom-captain spec validation.

use std::fs;
use std::path::PathBuf;

use portlight_sim::custom_captain::{build_custom_template, validate_spec, CustomCaptainSpec};
use portlight_sim::duel::resolve_duel;
use portlight_sim::pyrand::PyRandom;
use portlight_sim::save::save_filename;
use portlight_sim::{run_script, Session, SimError};
use serde_json::{json, Value};

/// Simple deterministic SplitMix64 PRNG so mutation runs are 100% reproducible.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }
}

fn scratch_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "portlight-fuzz-corpus-{tag}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("saves")).unwrap();
    dir
}

#[test]
fn fuzz_script_parser_and_extreme_numeric_commands_never_panic() {
    let boundary_numbers = [
        "0",
        "-1",
        "1",
        "-9223372036854775808",
        "9223372036854775807",
        "-170141183460469231731687303715884105728",
        "170141183460469231731687303715884105727",
        "999999999999999999999999999999999999999999",
        "NaN",
        "1e9",
        "",
    ];

    let verbs = [
        "buy grain",
        "sell grain",
        "hire",
        "fire",
        "provision",
        "take_credit merchant",
        "repay_credit",
        "deposit grain",
        "withdraw grain",
        "bank_deposit",
        "bank_withdraw",
        "bank_letter al_manar",
        "capture",
        "repair",
        "wanted",
        "transfer grain",
    ];

    for num in boundary_numbers {
        let seed_script = format!("new merchant Ada {num}\n");
        let _ = run_script(&seed_script);

        let custom_script = format!(
            "custom Ada {num} trade={num} sailing=1 shadow=1 reputation=1 home=porto_novo\n"
        );
        let _ = run_script(&custom_script);

        for verb in verbs {
            let script = format!("new merchant Ada 1\n{verb} {num}\n");
            let snap = run_script(&script);
            assert!(!snap.log.is_empty());
            let shipped = format!("# v0.3.2\nnew merchant Ada 1\n{verb} {num}\n");
            let _ = run_script(&shipped);
        }
    }

    // Malformed quoting, control characters, unicode, deep tokens, and lone verbs.
    let adversarial_scripts = [
        "",
        "   \n\t\r\n# comment only\n",
        "# v0.3.2\n",
        "\"unterminated quote with spaces and \0 null byte",
        "new \"\" \"\" 0 \"\"",
        "new unknown_type Ada -1 unknown_port",
        "custom \"Ada \\\"The Blade\\\"\" 42 trade=7 sailing=1 shadow=1 reputation=1 backstory=\"line1\" extra=bogus",
        "custom Ada 1 trade=-9223372036854775808 sailing=9223372036854775807",
        "load ../../../etc/passwd",
        "new merchant Ada 1\nsave ../..\\../evil\nload ../..\\../evil",
        "new merchant Ada 1\nduel ,,,,thrust,,,parry,,unknown,",
        "new merchant Ada 1\nencounter fight strength:-9223372036854775808\nnaval close\nnaval close\nnaval close\nboard\nfight thrust",
        "new merchant Ada 1\nencounter fight strength:9223372036854775807\nnaval close\nnaval close\nnaval close\nboard\nfight thrust",
        "new merchant Ada 1\nbounty",
        "new merchant Ada 1\nbounty list extra",
        "new merchant Ada 1\nbounty unknown_sub target",
        "new merchant Ada 1\nbuy_insurance hull a b c d",
        "new merchant Ada 1\nbuy_infrastructure warehouse a b c",
        "new merchant Ada 1\nequip_style NONE\nequip_style 🦀",
    ];

    for script in adversarial_scripts {
        let snap = run_script(script);
        assert!(serde_json::to_string(&snap).is_ok());
    }

    // Byte-level deterministic mutations over a multi-command seed script.
    let seed = b"# v0.3.2\nnew merchant Ada 42\nbuy grain 3\ndepart al_manar\nadvance\nsell grain 1\nbank_deposit 50\n";
    let mut rng = Rng::new(0x504f_5254_4c47_4854);
    for _ in 0..250 {
        let mut buf = seed.to_vec();
        let edits = 1 + rng.range(6);
        for _ in 0..edits {
            if buf.is_empty() {
                break;
            }
            let idx = rng.range(buf.len());
            match rng.range(3) {
                0 => buf[idx] = (rng.next_u64() & 0x7f) as u8,
                1 => {
                    buf.remove(idx);
                }
                _ => {
                    let ch = b" \"'\n#09-=_:;,/\\aZ"[rng.range(17)];
                    buf.insert(idx, ch);
                }
            }
        }
        if let Ok(mutated) = std::str::from_utf8(&buf) {
            let _ = run_script(mutated);
        }
    }
}

#[test]
fn fuzz_save_filename_sanitizer_blocks_traversal_and_empty_names() {
    let cases = [
        "",
        ".",
        "..",
        "../secret",
        "..\\..\\Windows\\System32",
        "/etc/passwd",
        "\0\r\n\t /\\",
        "🦀🏴‍☠️",
        "valid-slot_01",
    ];
    for raw in cases {
        let cleaned = save_filename(raw);
        assert!(cleaned.ends_with(".json"), "raw={raw:?} -> {cleaned:?}");
        assert!(!cleaned.contains('/'));
        assert!(!cleaned.contains('\\'));
        assert!(!cleaned.starts_with('.'));
    }

    let mut rng = Rng::new(0x534c_4f54_5f46_555a);
    for _ in 0..500 {
        let len = rng.range(48);
        let bytes: Vec<u8> = (0..len).map(|_| (rng.next_u64() & 0xff) as u8).collect();
        let s = String::from_utf8_lossy(&bytes);
        let cleaned = save_filename(&s);
        assert!(cleaned.ends_with(".json"));
        assert!(cleaned.len() >= "a.json".len());
        assert!(!cleaned.contains('/'));
        assert!(!cleaned.contains('\\'));
    }
}

#[test]
fn fuzz_save_loader_and_schema_migrator_handle_mutated_json_and_raw_bytes() {
    let dir = scratch_dir("save-mutator");
    let slot_file = dir.join("saves").join("fuzz.json");

    // Seed 1: real v13 save with bank account + custom captain template.
    let spec = CustomCaptainSpec {
        trade_points: 7,
        sailing_points: 1,
        shadow_points: 1,
        reputation_points: 1,
        ..CustomCaptainSpec::default()
    };
    let mut session = Session::new_custom(&spec, 1, None).unwrap();
    session.buy("grain", 2).unwrap();
    session.deposit_silver(100).unwrap();
    session.save(&dir, "seed_v13").unwrap();
    let base_bytes = fs::read(dir.join("saves").join("seed_v13.json")).unwrap();
    let base_val: Value = serde_json::from_slice(&base_bytes).unwrap();

    // 1. Structural JSON mutations on every top-level key & version numbers (-1..=20).
    let top_keys: Vec<String> = base_val.as_object().unwrap().keys().cloned().collect();
    let replacements = [
        Value::Null,
        Value::Bool(false),
        json!(0),
        json!(-999_999_999_999i64),
        json!(1.5),
        json!("unexpected_string"),
        json!([]),
        json!({}),
    ];

    for ver in [-1i64, 0, 1, 2, 5, 8, 11, 12, 13, 14, 99, i64::MAX] {
        let mut mutated = base_val.clone();
        mutated["version"] = json!(ver);
        fs::write(&slot_file, serde_json::to_vec(&mutated).unwrap()).unwrap();
        let _ = Session::list_saves(&dir);
        if let Err(err) = Session::load(&dir, "fuzz") {
            assert!(
                matches!(
                    err,
                    SimError::SaveCorrupt
                        | SimError::SaveVersion { .. }
                        | SimError::SaveMigration { .. }
                ),
                "unexpected error variant for version {ver}: {err:?}"
            );
        }
    }

    for key in &top_keys {
        for rep in &replacements {
            let mut mutated = base_val.clone();
            mutated[key] = rep.clone();
            fs::write(&slot_file, serde_json::to_vec(&mutated).unwrap()).unwrap();
            let _ = Session::list_saves(&dir);
            let _ = Session::load(&dir, "fuzz");
        }
    }

    // 2. Arbitrary byte truncations and bit-flips across the serialized save.
    let mut rng = Rng::new(0x5341_5645_4655_5a5a);
    for _ in 0..200 {
        let mut raw = base_bytes.clone();
        match rng.range(3) {
            0 => {
                let cut = rng.range(raw.len());
                raw.truncate(cut);
            }
            1 => {
                let flips = 1 + rng.range(8);
                for _ in 0..flips {
                    let pos = rng.range(raw.len());
                    raw[pos] ^= 1u8 << (rng.range(8) as u32);
                }
            }
            _ => {
                let len = rng.range(256);
                raw = (0..len).map(|_| (rng.next_u64() & 0xff) as u8).collect();
            }
        }
        fs::write(&slot_file, &raw).unwrap();
        let _ = Session::list_saves(&dir);
        let _ = Session::load(&dir, "fuzz");
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn fuzz_custom_captain_validation_guards_overflow_and_unknown_ids() {
    let extreme_points = [i64::MIN, i64::MIN + 1, -7, -1, 0, 3, 7, 8, 10, i64::MAX];
    for &t in &extreme_points {
        for &s in &[i64::MIN, -1, 0, 3, 7, i64::MAX] {
            let spec = CustomCaptainSpec {
                name: "\0\n\"Captain\"".to_string(),
                title: String::new(),
                home_port_id: "nonexistent_port".to_string(),
                home_region: "Nonexistent Region".to_string(),
                trade_points: t,
                sailing_points: s,
                shadow_points: 2,
                reputation_points: 1,
                bloc_alignment: "nonexistent_bloc".to_string(),
                faction_alignment: "nonexistent_faction".to_string(),
                mentor_npc_id: "nonexistent_mentor".to_string(),
                backstory: "x".repeat(512),
            };
            let errs = validate_spec(&spec);
            assert!(!errs.is_empty());
        }
    }

    // Valid point sums with randomized metadata strings either reject cleanly or build a valid Session.
    let mut rng = Rng::new(0x4341_5054_4149_4e53);
    for _ in 0..200 {
        let t = (rng.range(12) as i64) - 2;
        let s = (rng.range(12) as i64) - 2;
        let sh = (rng.range(12) as i64) - 2;
        let r = 10i64.saturating_sub(t).saturating_sub(s).saturating_sub(sh);
        let spec = CustomCaptainSpec {
            trade_points: t,
            sailing_points: s,
            shadow_points: sh,
            reputation_points: r,
            ..CustomCaptainSpec::default()
        };
        if validate_spec(&spec).is_empty() {
            let tpl = build_custom_template(&spec);
            assert_eq!(tpl.id, "custom");
            let seed = i128::from(rng.next_u64());
            assert!(Session::new_custom(&spec, seed, None).is_ok());
        }
    }

    // Extreme duel strength and crew counts (e.g. from crafted pending_duel saves) saturate cleanly.
    let stances = vec![
        "thrust".to_string(),
        "slash".to_string(),
        "parry".to_string(),
        "thrust".to_string(),
        "slash".to_string(),
    ];
    for &(strength, crew) in &[
        (i64::MIN, i64::MIN),
        (i64::MAX, i64::MAX),
        (-50, 0),
        (0, 5),
        (10, 20),
    ] {
        let mut py_rng = PyRandom::from_seed(42);
        let outcome = resolve_duel(
            &stances,
            "fuzz_id",
            "Fuzz Rival",
            "aggressive",
            strength,
            &mut py_rng,
            crew,
        );
        assert!(!outcome.rounds.is_empty());
    }
}
