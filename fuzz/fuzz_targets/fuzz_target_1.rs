#![no_main]

use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

use libfuzzer_sys::fuzz_target;
use portlight_sim::custom_captain::{build_custom_template, validate_spec, CustomCaptainSpec};
use portlight_sim::save::save_filename;
use portlight_sim::{run_script, Session};

const MAX_INPUT_BYTES: usize = 16 * 1024;
const MAX_SCRIPT_LINES: usize = 32;

static FUZZ_SEQ: AtomicU64 = AtomicU64::new(0);

fn next_i64(bytes: &[u8], offset: usize) -> i64 {
    let mut buf = [0u8; 8];
    for (i, slot) in buf.iter_mut().enumerate() {
        if let Some(&b) = bytes.get(offset + i) {
            *slot = b;
        }
    }
    i64::from_le_bytes(buf)
}

fuzz_target!(|data: &[u8]| {
    if data.is_empty() || data.len() > MAX_INPUT_BYTES {
        return;
    }

    let mode = data[0] % 3;
    let payload = &data[1..];

    match mode {
        0 => {
            let Ok(script) = std::str::from_utf8(payload) else {
                return;
            };
            if script.lines().count() > MAX_SCRIPT_LINES {
                return;
            }
            let snap = run_script(script);
            let _ = serde_json::to_vec(&snap);
        }
        1 => {
            if let Ok(slot_candidate) = std::str::from_utf8(payload) {
                let sanitized = save_filename(slot_candidate);
                assert!(sanitized.ends_with(".json"));
                assert!(!sanitized.contains('/'));
                assert!(!sanitized.contains('\\'));
            }

            let id = FUZZ_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("portlight-fuzz-save-{}-{id}", std::process::id()));
            let saves = dir.join("saves");
            if fs::create_dir_all(&saves).is_ok() {
                let _ = fs::write(saves.join("fuzz.json"), payload);
                let _ = Session::list_saves(&dir);
                let _ = Session::load(&dir, "fuzz");
                let _ = fs::remove_dir_all(&dir);
            }
        }
        _ => {
            let text = String::from_utf8_lossy(payload);
            let parts: Vec<&str> = text.split('\n').collect();
            let spec = CustomCaptainSpec {
                name: parts.first().copied().unwrap_or("Captain").to_string(),
                title: parts.get(1).copied().unwrap_or("Freelancer").to_string(),
                home_port_id: parts.get(2).copied().unwrap_or("porto_novo").to_string(),
                home_region: parts.get(3).copied().unwrap_or("Mediterranean").to_string(),
                trade_points: next_i64(payload, 0),
                sailing_points: next_i64(payload, 8),
                shadow_points: next_i64(payload, 16),
                reputation_points: next_i64(payload, 24),
                bloc_alignment: parts.get(4).copied().unwrap_or("").to_string(),
                faction_alignment: parts.get(5).copied().unwrap_or("").to_string(),
                mentor_npc_id: parts.get(6).copied().unwrap_or("").to_string(),
                backstory: parts.get(7).copied().unwrap_or("").to_string(),
            };
            let errors = validate_spec(&spec);
            if errors.is_empty() {
                let tpl = build_custom_template(&spec);
                let def = tpl.to_captain_def();
                let _ = serde_json::to_vec(&def);
                let _ = Session::new_custom(&spec, i128::from(next_i64(payload, 32)), None);
            }
        }
    }
});
