//! Save safety: the backup, a damaged slot, and the custom captain's template.
//!
//! None of this is in the Python game, so there is no golden for it. These
//! tests are the contract.

use std::fs;
use std::path::{Path, PathBuf};
use std::process;

use portlight_sim::content::CaptainDef;
use portlight_sim::custom_captain::{self, CustomCaptainSpec};
use portlight_sim::{Session, SimError};
use serde_json::Value;

const SLOT: &str = "voyage";

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("portlight-recovery-{name}-{}", process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn slot_path(dir: &Path) -> PathBuf {
    dir.join("saves").join(format!("{SLOT}.json"))
}

fn backup_path(dir: &Path) -> PathBuf {
    dir.join("saves").join(format!("{SLOT}.json.bak"))
}

fn merchant() -> Session {
    Session::new("Ada", "merchant", 42, None).unwrap()
}

/// Two saves of one game: the backup holds the first, the slot the second.
/// Returns the silver in each.
fn two_saves(dir: &Path) -> (i64, i64) {
    let mut session = merchant();
    session.buy("grain", 5).unwrap();
    session.save(dir, SLOT).unwrap();
    let first = session.world().captain.silver;
    session.buy("grain", 4).unwrap();
    session.save(dir, SLOT).unwrap();
    let second = session.world().captain.silver;
    assert_ne!(first, second);
    (first, second)
}

/// Cut the slot file in half, the way an interrupted write would leave it.
fn cut_in_half(path: &Path) {
    let bytes = fs::read(path).unwrap();
    fs::write(path, &bytes[..bytes.len() / 2]).unwrap();
}

fn load(dir: &Path) -> Result<Option<Session>, SimError> {
    Session::load(dir, SLOT)
}

fn custom_spec() -> CustomCaptainSpec {
    CustomCaptainSpec {
        trade_points: 7,
        sailing_points: 1,
        shadow_points: 1,
        reputation_points: 1,
        ..CustomCaptainSpec::default()
    }
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn write_json(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_string_pretty(value).unwrap()).unwrap();
}

#[test]
fn a_sound_slot_is_kept_as_the_backup_of_the_next_save() {
    let dir = scratch("rotate");
    let mut session = merchant();
    session.save(&dir, SLOT).unwrap();
    assert!(
        !backup_path(&dir).exists(),
        "a first save has nothing to back up"
    );
    let first = fs::read(slot_path(&dir)).unwrap();

    session.buy("grain", 5).unwrap();
    session.save(&dir, SLOT).unwrap();
    assert_eq!(fs::read(backup_path(&dir)).unwrap(), first);
    let second = fs::read(slot_path(&dir)).unwrap();
    assert_ne!(first, second);

    session.buy("grain", 1).unwrap();
    session.save(&dir, SLOT).unwrap();
    assert_eq!(fs::read(backup_path(&dir)).unwrap(), second);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_damaged_slot_loads_from_its_backup_and_says_so() {
    let dir = scratch("fallback");
    let (first, second) = two_saves(&dir);

    let sound = load(&dir).unwrap().unwrap();
    assert_eq!(sound.world().captain.silver, second);
    assert!(!sound.loaded_from_backup());

    cut_in_half(&slot_path(&dir));
    let recovered = load(&dir).unwrap().unwrap();
    assert_eq!(recovered.world().captain.silver, first);
    assert!(recovered.loaded_from_backup());

    // The slot is still listed, because loading it still gives a game.
    let rows = Session::list_saves(&dir);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].slot, SLOT);
    assert_eq!(rows[0].captain, "Ada");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_damaged_slot_with_no_backup_is_an_error_not_an_empty_slot() {
    let dir = scratch("corrupt");
    assert!(load(&dir).unwrap().is_none(), "no file is no save");

    let mut session = merchant();
    session.save(&dir, SLOT).unwrap();
    let good = read_json(&slot_path(&dir));

    let mut no_captain = good.clone();
    no_captain.as_object_mut().unwrap().remove("captain");
    // The last column: does the slot list still show the file? The list is a
    // peek at the captain and the day, as in Python. It does not decode, so a
    // file that is JSON with a readable day is listed even though it cannot load.
    let damaged: [(&str, Vec<u8>, bool); 5] = [
        (
            "half a file",
            {
                let bytes = fs::read(slot_path(&dir)).unwrap();
                bytes[..bytes.len() / 2].to_vec()
            },
            false,
        ),
        ("not JSON", b"{not json".to_vec(), false),
        ("not UTF-8", vec![0xff, 0xfe, 0x00, 0x9f], false),
        ("an empty file", Vec::new(), false),
        (
            "JSON with no captain",
            serde_json::to_vec(&no_captain).unwrap(),
            true,
        ),
    ];
    for (what, bytes, listed) in damaged {
        fs::write(slot_path(&dir), bytes).unwrap();
        let err = load(&dir).expect_err(what);
        assert!(matches!(err, SimError::SaveCorrupt), "{what}: {err}");
        assert_eq!(err.to_string(), "Save file is corrupt", "{what}");
        assert_eq!(
            Session::list_saves(&dir).len(),
            usize::from(listed),
            "{what}"
        );
    }

    // A damaged backup does not rescue a damaged slot.
    fs::write(backup_path(&dir), b"{not json").unwrap();
    assert!(matches!(load(&dir), Err(SimError::SaveCorrupt)));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn saving_over_a_damaged_slot_keeps_the_last_good_backup() {
    let dir = scratch("keep-backup");
    let (first, _second) = two_saves(&dir);
    let good_backup = fs::read(backup_path(&dir)).unwrap();
    cut_in_half(&slot_path(&dir));

    // A new game saved over the damaged slot.
    let mut later = merchant();
    later.buy("rum", 2).unwrap();
    later.save(&dir, SLOT).unwrap();
    let third = later.world().captain.silver;

    assert_eq!(
        fs::read(backup_path(&dir)).unwrap(),
        good_backup,
        "the damaged slot must not replace the backup"
    );
    let loaded = load(&dir).unwrap().unwrap();
    assert_eq!(loaded.world().captain.silver, third);
    assert!(!loaded.loaded_from_backup());

    // And the backup is still the game it was.
    cut_in_half(&slot_path(&dir));
    let recovered = load(&dir).unwrap().unwrap();
    assert_eq!(recovered.world().captain.silver, first);
    assert!(recovered.loaded_from_backup());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_newer_slot_is_a_version_error_and_is_kept_as_the_backup() {
    let dir = scratch("newer");
    two_saves(&dir);
    let newer = br#"{"version": 14}"#.to_vec();
    fs::write(slot_path(&dir), &newer).unwrap();

    // The backup is sound, and it is not used: that would roll the player
    // back without saying so.
    let err = load(&dir).unwrap_err();
    assert_eq!(
        err.to_string(),
        "Save file version 14 is newer than supported version 13. Update Portlight to load this save."
    );

    // Saving over it keeps the newer file, as it always has.
    merchant().save(&dir, SLOT).unwrap();
    assert_eq!(fs::read(backup_path(&dir)).unwrap(), newer);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_custom_captain_keeps_its_template_through_a_save() {
    let dir = scratch("custom");
    let spec = custom_spec();
    let mut session = Session::new_custom(&spec, 7, None).unwrap();
    session.buy("grain", 1).unwrap();
    let template = session.world().custom_captain.clone().unwrap();
    let port_id = session.world().voyage.destination_id.clone();
    let prices = |game: &Session| -> Vec<(String, i64, i64)> {
        game.world()
            .port(&port_id)
            .unwrap()
            .market
            .iter()
            .map(|slot| (slot.good_id.clone(), slot.buy_price, slot.sell_price))
            .collect()
    };

    session.save(&dir, SLOT).unwrap();
    let mut loaded = load(&dir).unwrap().unwrap();

    assert_eq!(loaded.world().captain.captain_type, "custom");
    assert_eq!(loaded.world().custom_captain.as_ref(), Some(&template));
    assert_eq!(
        custom_captain::active_captain(loaded.world()),
        Some(&template)
    );
    assert_eq!(
        custom_captain::captain_template(loaded.world()),
        &template,
        "prices use the captain's own numbers, not the merchant's"
    );
    assert_eq!(prices(&loaded), prices(&session));
    assert!(!loaded.loaded_from_backup());

    // The next trade costs the same in the saved game and the loaded one.
    let here = session.buy("grain", 3).unwrap();
    let there = loaded.buy("grain", 3).unwrap();
    assert_eq!(
        (here.unit_price, here.total_price),
        (there.unit_price, there.total_price)
    );
    assert_eq!(prices(&loaded), prices(&session));

    // On disk: the version-12 shape with one more key, written last.
    let raw = read_json(&slot_path(&dir));
    let map = raw.as_object().unwrap();
    assert_eq!(map["version"], 12);
    assert_eq!(
        map.keys().next_back().map(String::as_str),
        Some("custom_captain")
    );
    assert_eq!(map["custom_captain"]["id"], "custom");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_catalog_captain_writes_no_template_key() {
    let dir = scratch("no-key");
    merchant().save(&dir, SLOT).unwrap();
    let raw = read_json(&slot_path(&dir));
    assert!(raw.get("custom_captain").is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_save_without_the_template_loads_as_before() {
    let dir = scratch("no-template");
    let mut session = Session::new_custom(&custom_spec(), 7, None).unwrap();
    session.save(&dir, SLOT).unwrap();

    // A Python save has no `custom_captain` key. A null reads the same way.
    for stand_in in [None, Some(Value::Null)] {
        let mut raw = read_json(&slot_path(&dir));
        let map = raw.as_object_mut().unwrap();
        map.remove("custom_captain");
        if let Some(value) = stand_in {
            map.insert("custom_captain".to_string(), value);
        }
        write_json(&slot_path(&dir), &raw);

        let loaded = load(&dir).unwrap().unwrap();
        assert_eq!(loaded.world().captain.captain_type, "custom");
        assert!(loaded.world().custom_captain.is_none());
        assert!(custom_captain::active_captain(loaded.world()).is_none());
        assert_eq!(
            custom_captain::captain_template(loaded.world()).id,
            "merchant"
        );
    }

    // Saved again, it still has no template to write.
    let mut reloaded = load(&dir).unwrap().unwrap();
    reloaded.save(&dir, SLOT).unwrap();
    assert!(read_json(&slot_path(&dir)).get("custom_captain").is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_template_on_a_catalog_captain_is_ignored() {
    let dir = scratch("stray-template");
    let mut custom = Session::new_custom(&custom_spec(), 7, None).unwrap();
    custom.save(&dir, SLOT).unwrap();
    let template = read_json(&slot_path(&dir))["custom_captain"].clone();

    merchant().save(&dir, SLOT).unwrap();
    let mut raw = read_json(&slot_path(&dir));
    raw.as_object_mut()
        .unwrap()
        .insert("custom_captain".to_string(), template);
    write_json(&slot_path(&dir), &raw);

    let mut loaded = load(&dir).unwrap().unwrap();
    assert_eq!(loaded.world().captain.captain_type, "merchant");
    assert!(loaded.world().custom_captain.is_none());
    loaded.save(&dir, SLOT).unwrap();
    assert!(read_json(&slot_path(&dir)).get("custom_captain").is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_template_that_does_not_read_is_a_damaged_slot() {
    let dir = scratch("bad-template");
    let mut session = Session::new_custom(&custom_spec(), 7, None).unwrap();
    session.save(&dir, SLOT).unwrap();
    session.buy("grain", 2).unwrap();
    session.save(&dir, SLOT).unwrap();
    let first_silver = {
        let backup = read_json(&backup_path(&dir));
        backup["captain"]["silver"].as_i64().unwrap()
    };

    let mut raw = read_json(&slot_path(&dir));
    raw["custom_captain"] = serde_json::json!({ "id": 5 });
    write_json(&slot_path(&dir), &raw);

    // Merchant numbers would load. They would also be the wrong prices, so the
    // slot counts as damaged and the backup is read.
    let recovered = load(&dir).unwrap().unwrap();
    assert!(recovered.loaded_from_backup());
    assert_eq!(recovered.world().captain.silver, first_silver);
    assert!(recovered.world().custom_captain.is_some());

    fs::remove_file(backup_path(&dir)).unwrap();
    assert!(matches!(load(&dir), Err(SimError::SaveCorrupt)));
    let _ = fs::remove_dir_all(&dir);
}

/// Porcelain at Porto Novo in a snapshot, and the snapshot's last error.
fn porcelain(snapshot: &Value) -> (i64, i64) {
    let port = snapshot["ports"]
        .as_array()
        .unwrap()
        .iter()
        .find(|port| port["id"] == "porto_novo")
        .unwrap();
    let slot = port["market"]
        .as_array()
        .unwrap()
        .iter()
        .find(|slot| slot["good_id"] == "porcelain")
        .unwrap();
    (
        slot["buy_price"].as_i64().unwrap(),
        slot["sell_price"].as_i64().unwrap(),
    )
}

/// Seven trade points at Porto Novo, seed 1. `tools/parity/custom_captain_save.py`
/// pins the same two pairs on the Python side.
const CUSTOM_STEPS: &str = "custom Sable 1 trade=7 sailing=1 shadow=1 reputation=1
buy grain 1
";
const PORCELAIN_CUSTOM: (i64, i64) = (164, 194);
const PORCELAIN_MERCHANT: (i64, i64) = (162, 159);

/// A script's `load` follows the rules the script runs under. An unmarked
/// script is compared with Python, which keeps no template, so the captain
/// reprices as the merchant. A script marked `# v0.3.2` runs the shipped
/// rules and keeps the captain's own prices.
#[test]
fn a_scripted_reload_of_a_custom_captain_follows_the_scripts_rules() {
    let run = |script: &str| -> Value {
        let snapshot = serde_json::to_value(portlight_sim::run_script(script)).unwrap();
        let last = snapshot["log"].as_array().unwrap().last().unwrap().clone();
        assert!(last["error"].is_null(), "{last}");
        snapshot
    };
    let live = run(CUSTOM_STEPS);
    assert_eq!(porcelain(&live), PORCELAIN_CUSTOM);

    let reload = format!(
        "{CUSTOM_STEPS}save slot
load slot
"
    );
    assert_eq!(porcelain(&run(&reload)), PORCELAIN_MERCHANT);
    assert_eq!(
        porcelain(&run(&format!(
            "# v0.3.2
{reload}"
        ))),
        PORCELAIN_CUSTOM
    );
}

/// `load_snapshot` is the loader the parity check compares with Python, so it
/// answers as Python does. `Session::load`, which the game calls, reads the
/// same file and restores the template.
#[test]
fn the_parity_loader_reads_a_custom_save_the_way_python_does() {
    let dir = scratch("parity-loader");
    portlight_sim::run_and_save(CUSTOM_STEPS, &dir, SLOT).unwrap();
    assert!(read_json(&slot_path(&dir)).get("custom_captain").is_some());

    let parity =
        serde_json::to_value(portlight_sim::load_snapshot(&dir, SLOT).unwrap().unwrap()).unwrap();
    assert_eq!(porcelain(&parity), PORCELAIN_MERCHANT);

    let game = load(&dir).unwrap().unwrap();
    assert!(game.world().custom_captain.is_some());
    let slot = game
        .world()
        .port("porto_novo")
        .unwrap()
        .slot("porcelain")
        .unwrap();
    assert_eq!((slot.buy_price, slot.sell_price), PORCELAIN_CUSTOM);
    let _ = fs::remove_dir_all(&dir);
}

/// Every template a player can build comes back from JSON text bit for bit.
/// The multipliers are rounded to three places when the template is built, so
/// their shortest decimal form parses back to the same float.
#[test]
fn every_custom_template_survives_json_text_exactly() {
    let max = custom_captain::MAX_POINTS_PER_CATEGORY;
    let total = custom_captain::TOTAL_SKILL_POINTS;
    let mut checked = 0;
    for trade in 0..=max {
        for sailing in 0..=max {
            for shadow in 0..=max {
                let reputation = total - trade - sailing - shadow;
                if !(0..=max).contains(&reputation) {
                    continue;
                }
                let spec = CustomCaptainSpec {
                    trade_points: trade,
                    sailing_points: sailing,
                    shadow_points: shadow,
                    reputation_points: reputation,
                    faction_alignment: "crimson_tide".to_string(),
                    ..CustomCaptainSpec::default()
                };
                assert!(custom_captain::validate_spec(&spec).is_empty());
                let template = custom_captain::build_custom_template(&spec).to_captain_def();
                let text = serde_json::to_string_pretty(&template).unwrap();
                let back: CaptainDef = serde_json::from_str(&text).unwrap();
                assert_eq!(back, template, "{trade}/{sailing}/{shadow}/{reputation}");
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 246);
}
