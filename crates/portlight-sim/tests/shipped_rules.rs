//! Golden snapshots for the rules the game ships with.
//!
//! `tests/parity.rs` runs `parity/scripts` in Python-compatible mode and checks
//! them against the Python game. The game itself runs with that mode off, and
//! nothing there says what the shipped rules do. The scripts in
//! `parity/shipped/scripts` carry the shipped-rules marker and are checked
//! against snapshots this port wrote (`parity/shipped/golden`).
//!
//! These goldens come from Rust, not from Python. They do not show the rules
//! are right. They show when the rules change, in a diff a reviewer can read.
//!
//! To accept a change, run this test with `PORTLIGHT_BLESS_SHIPPED=1` and
//! review the golden diff. CI never sets that variable.
//!
//! The shipped rules include the Rust tuning, so this file is compiled out of
//! a `python-base` build.
#![cfg(not(feature = "python-base"))]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use portlight_sim::script::SHIPPED_RULES_MARKER;
use serde_json::{Map, Value};

/// What every golden in `parity/shipped/golden` says about where it came from.
const SOURCE: &str = "rust-shipped-rules";
const BLESS: &str = "PORTLIGHT_BLESS_SHIPPED";

fn shipped_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../parity/shipped")
}

fn names(dir: &Path, extension: &str) -> BTreeSet<String> {
    fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("{}: {err}", dir.display()))
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some(extension))
        .filter_map(|path| {
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .map(str::to_string)
        })
        .collect()
}

fn snapshot(script: &str) -> Value {
    serde_json::to_value(portlight_sim::run_script(script)).expect("snapshot")
}

/// The golden text for a snapshot: the source label first, then the snapshot.
fn golden_text(snapshot: &Value) -> String {
    let mut map = Map::new();
    map.insert("_source".to_string(), Value::from(SOURCE));
    for (key, value) in snapshot.as_object().expect("snapshot object") {
        map.insert(key.clone(), value.clone());
    }
    let mut text = serde_json::to_string_pretty(&Value::Object(map)).expect("golden text");
    text.push('\n');
    text
}

/// Paths where two JSON values differ, at most `limit` of them.
fn differences(golden: &Value, actual: &Value, path: &str, out: &mut Vec<String>, limit: usize) {
    if out.len() >= limit {
        return;
    }
    match (golden, actual) {
        (Value::Object(left), Value::Object(right)) => {
            let keys: BTreeSet<&String> = left.keys().chain(right.keys()).collect();
            for key in keys {
                let here = format!("{path}.{key}");
                match (left.get(key), right.get(key)) {
                    (Some(a), Some(b)) => differences(a, b, &here, out, limit),
                    (Some(_), None) => out.push(format!("{here}: in the golden only")),
                    (None, Some(_)) => out.push(format!("{here}: not in the golden")),
                    (None, None) => {}
                }
            }
        }
        (Value::Array(left), Value::Array(right)) => {
            if left.len() != right.len() {
                out.push(format!(
                    "{path}: golden has {} items, the run has {}",
                    left.len(),
                    right.len()
                ));
            }
            for (index, (a, b)) in left.iter().zip(right).enumerate() {
                differences(a, b, &format!("{path}[{index}]"), out, limit);
            }
        }
        (a, b) if a != b && !same_number(a, b) => {
            out.push(format!("{path}: golden {a}, the run {b}"));
        }
        _ => {}
    }
}

/// Two floats that are one rounding step apart count as the same number.
///
/// A float such as `0.39999999999999997` is written to the golden in full and
/// read back by `serde_json` as `0.4`: its default float parser is not exact
/// to the last bit. `tests/parity.rs` allows for the same thing. Integers must
/// match exactly.
fn same_number(golden: &Value, actual: &Value) -> bool {
    let (Value::Number(a), Value::Number(b)) = (golden, actual) else {
        return false;
    };
    if !a.is_f64() && !b.is_f64() {
        return false;
    }
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => (x - y).abs() <= 1e-12 * x.abs().max(y.abs()).max(1.0),
        _ => false,
    }
}

#[test]
fn every_shipped_script_matches_its_golden() {
    let root = shipped_root();
    let scripts_dir = root.join("scripts");
    let golden_dir = root.join("golden");
    let scripts = names(&scripts_dir, "txt");
    assert!(
        scripts.len() >= 13,
        "expected the shipped-rules scripts, found {}",
        scripts.len()
    );
    let bless = std::env::var(BLESS).ok().as_deref() == Some("1");

    let mut failures = Vec::new();
    for name in &scripts {
        let script = fs::read_to_string(scripts_dir.join(format!("{name}.txt"))).unwrap();
        // The marker is what turns the shipped rules on. A script without it
        // would run Python-compatible rules and pin the wrong thing.
        assert!(
            script
                .lines()
                .any(|line| line.trim() == SHIPPED_RULES_MARKER),
            "{name}.txt has no `{SHIPPED_RULES_MARKER}` line"
        );
        let actual = snapshot(&script);
        let golden_path = golden_dir.join(format!("{name}.json"));
        if bless {
            fs::create_dir_all(&golden_dir).unwrap();
            fs::write(&golden_path, golden_text(&actual)).unwrap();
            continue;
        }
        let Ok(text) = fs::read_to_string(&golden_path) else {
            failures.push(format!(
                "{name}: no golden. Run with {BLESS}=1 to write it."
            ));
            continue;
        };
        let mut golden: Value = serde_json::from_str(&text).expect("golden JSON");
        let map = golden.as_object_mut().expect("golden object");
        if map.get("_source").and_then(Value::as_str) != Some(SOURCE) {
            failures.push(format!("{name}: the golden is not labelled `{SOURCE}`"));
        }
        map.retain(|key, _| !key.starts_with('_'));
        let mut diff = Vec::new();
        differences(&golden, &actual, "$", &mut diff, 12);
        if !diff.is_empty() {
            failures.push(format!(
                "{name}: the run differs from the golden\n    {}",
                diff.join("\n    ")
            ));
        }
    }

    // A golden with no script would pin nothing and still look like coverage.
    for name in names(&golden_dir, "json").difference(&scripts) {
        failures.push(format!("{name}.json has no script"));
    }

    assert!(
        failures.is_empty(),
        "{} shipped-rules check(s) failed. If the change is meant, run this test with {BLESS}=1 and review the golden diff.\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
}

/// The same script without the marker runs the Python-compatible rules and
/// ends somewhere else. If this ever passes with equal snapshots, the script
/// no longer exercises a shipped rule and its golden pins nothing new.
#[test]
fn each_shipped_script_differs_from_its_python_compatible_run() {
    let scripts_dir = shipped_root().join("scripts");
    let mut same = Vec::new();
    for name in names(&scripts_dir, "txt") {
        let script = fs::read_to_string(scripts_dir.join(format!("{name}.txt"))).unwrap();
        let compatible: String = script
            .lines()
            .filter(|line| line.trim() != SHIPPED_RULES_MARKER)
            .map(|line| format!("{line}\n"))
            .collect();
        if snapshot(&script) == snapshot(&compatible) {
            same.push(name);
        }
    }
    assert!(
        same.is_empty(),
        "these scripts end the same under both rule sets, so they pin no shipped rule: {same:?}"
    );
}
