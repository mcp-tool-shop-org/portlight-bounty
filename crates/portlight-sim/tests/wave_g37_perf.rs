//! Regression tests for Wave G37 performance & correctness fixes:
//! - P1 [9e5e8386]: SHA-256 verified backup promotion without full JSON
//!   re-decode (preserving v12 byte-identical format), and streaming
//!   `list_save_slots` header parsing.
//! - P2 [0e674fa4]: O(1) content catalog lookups, zero-string victory closure checks,
//!   borrowed milestone deduplication, and in-place `walk_sell_curve` parity.

use std::fs;
use std::path::PathBuf;
use std::process;

use portlight_sim::campaign::{
    compute_victory_progress, evaluate_milestones, evaluate_victory_closure, ActiveLicense,
    BrokerSite, CompletedContract, CreditBook, HouseBooks, WarehouseSite, PATH_COMMERCIAL_EMPIRE,
    PATH_LAWFUL_HOUSE, PATH_OCEANIC_REACH, PATH_SHADOW_NETWORK,
};
use portlight_sim::content::{content, PricingDef, REGIONS};
use portlight_sim::economy::{execute_sell_order, quote_sell};
use portlight_sim::model::{CargoItem, DeferredFee};
use portlight_sim::save::list_save_slots;
use portlight_sim::Session;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("portlight-g37-{name}-{}", process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn consecutive_saves_promote_verified_backup_and_reject_corrupted_prior_slot() {
    let dir = scratch("save-backup");
    let mut session = Session::new("Mira", "merchant", 7, None).unwrap();
    session.buy("grain", 4).unwrap();
    session.save(&dir, "alpha").unwrap();
    let silver_1 = session.world().captain.silver;

    // Second save promotes the first save to .bak via verified SHA-256 cache.
    session.buy("grain", 3).unwrap();
    session.save(&dir, "alpha").unwrap();
    let silver_2 = session.world().captain.silver;
    assert_ne!(silver_1, silver_2);

    let slot_file = dir.join("saves").join("alpha.json");
    let bak_file = dir.join("saves").join("alpha.json.bak");
    assert!(bak_file.exists());
    // Preserves v12 byte-identical formatting while skipping redundant re-decode.
    let raw = fs::read_to_string(&slot_file).unwrap();
    assert!(raw.contains("\"version\": 12"));

    // Corrupt the live slot; next save must NOT overwrite the good backup.
    fs::write(&slot_file, "{corrupt json").unwrap();
    session.buy("grain", 2).unwrap();
    session.save(&dir, "alpha").unwrap();

    // Backup still holds the last known-good prior save (silver_1).
    let bak_text = fs::read_to_string(&bak_file).unwrap();
    let bak_val: serde_json::Value = serde_json::from_str(&bak_text).unwrap();
    assert_eq!(bak_val["captain"]["silver"].as_i64(), Some(silver_1));

    // Streaming list_save_slots finds our slot accurately.
    let slots = list_save_slots(&dir);
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].slot, "alpha");
    assert_eq!(slots[0].captain, "Mira");
    assert_eq!(slots[0].day, session.world().day);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn streaming_list_save_slots_handles_non_object_captain_and_large_payloads() {
    let dir = scratch("list-slots");
    let saves = dir.join("saves");
    fs::create_dir_all(&saves).unwrap();

    fs::write(
        saves.join("ok.json"),
        r#"{"captain":{"name":"Kestrel","day":9,"unused":[1,2,3]},"ports":{"huge":[{"a":1}]},"day":12}"#,
    )
    .unwrap();
    fs::write(
        saves.join("non_obj_cap.json"),
        r#"{"captain":["not","an","object"],"day":5}"#,
    )
    .unwrap();
    fs::write(saves.join("bool_cap.json"), r#"{"captain":true,"day":6}"#).unwrap();
    fs::write(saves.join("num_cap.json"), r#"{"captain":-7,"day":7}"#).unwrap();
    fs::write(saves.join("uint_cap.json"), r#"{"captain":7,"day":8}"#).unwrap();
    fs::write(saves.join("flt_cap.json"), r#"{"captain":1.5,"day":9}"#).unwrap();
    fs::write(saves.join("str_cap.json"), r#"{"captain":"raw","day":10}"#).unwrap();
    fs::write(saves.join("null_cap.json"), r#"{"captain":null,"day":11}"#).unwrap();
    fs::write(saves.join("array_root.json"), r#"[1, 2, 3]"#).unwrap();

    let slots = list_save_slots(&dir);
    assert_eq!(slots.len(), 8);
    let ok_slot = slots.iter().find(|s| s.slot == "ok").unwrap();
    assert_eq!(ok_slot.captain, "Kestrel");
    assert_eq!(ok_slot.day, 12);
    for (name, expected_day) in [
        ("non_obj_cap", 5),
        ("bool_cap", 6),
        ("num_cap", 7),
        ("uint_cap", 8),
        ("flt_cap", 9),
        ("str_cap", 10),
        ("null_cap", 11),
    ] {
        let slot = slots.iter().find(|s| s.slot == name).unwrap();
        assert_eq!(slot.captain, "");
        assert_eq!(slot.day, expected_day);
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn content_o1_indexes_match_linear_catalog_entries() {
    let cat = content();
    for good in &cat.goods {
        assert_eq!(
            cat.good(&good.id).map(|g| g.id.as_str()),
            Some(good.id.as_str())
        );
    }
    for ship in &cat.ships {
        assert_eq!(
            cat.ship(&ship.id).map(|s| s.id.as_str()),
            Some(ship.id.as_str())
        );
    }
    for cap in &cat.captains {
        assert_eq!(
            cat.captain(&cap.id).map(|c| c.id.as_str()),
            Some(cap.id.as_str())
        );
    }
    for port in &cat.ports {
        assert_eq!(
            cat.port(&port.id).map(|p| p.id.as_str()),
            Some(port.id.as_str())
        );
    }
    for faction in &cat.factions {
        assert_eq!(
            cat.faction(&faction.id).map(|f| f.id.as_str()),
            Some(faction.id.as_str())
        );
    }
    for pirate in &cat.pirate_captains {
        assert_eq!(
            cat.pirate(&pirate.id).map(|p| p.id.as_str()),
            Some(pirate.id.as_str())
        );
    }
    assert!(cat.good("__nonexistent__").is_none());
    assert!(cat.port("__nonexistent__").is_none());
}

#[test]
fn victory_closure_matches_full_progress_and_milestones_deduplicate() {
    let mut session = Session::new("Ada", "merchant", 11, None).unwrap();
    for _ in 0..5 {
        session.advance().unwrap();
    }
    let progress = compute_victory_progress(session.world(), session.books());
    let expected_complete: Vec<&str> = progress
        .iter()
        .filter(|p| p.requirements.iter().all(|r| r.status == "met"))
        .map(|p| p.path_id.as_str())
        .collect();
    let closure = evaluate_victory_closure(session.world(), session.books());
    let got_complete: Vec<&str> = closure.iter().map(|v| v.path_id.as_str()).collect();
    assert_eq!(got_complete, expected_complete);

    // Calling evaluate_milestones after Session::advance already recorded them
    // produces no duplicates.
    let dup = evaluate_milestones(session.world(), session.books());
    assert!(dup.is_empty());
}

#[test]
fn victory_closure_evaluates_all_four_victory_paths_and_skips_completed() {
    let session = Session::new("Ada", "merchant", 11, None).unwrap();
    let cat = content();
    let ei_idx = REGIONS.iter().position(|&r| r == "East Indies").unwrap();
    let ei_port = cat
        .ports
        .iter()
        .find(|p| p.region == "East Indies")
        .unwrap()
        .id
        .clone();
    let brig_id = cat
        .ships
        .iter()
        .find(|s| s.ship_class == "brigantine" || s.ship_class == "galleon")
        .unwrap()
        .id
        .clone();

    let mut world = session.world().clone();
    world.captain.silver = 6000;
    world.captain.standing.commercial_trust = 50;
    world.captain.standing.regional = [25, 25, 25, 25, 25];
    world.captain.standing.regional[ei_idx] = 25;
    world.captain.standing.heat = [0; 5];
    world.captain.deferred_fees.push(DeferredFee {
        fee_type: "emergency_loan".to_string(),
        amount: 200,
        day: 1,
    });
    if let Some(ship) = world.captain.ship.as_mut() {
        ship.template_id = brig_id;
    }

    let mut contracts = Vec::new();
    for i in 0..10 {
        contracts.push(CompletedContract {
            outcome_type: "completed".to_string(),
            family: if i < 2 {
                Some("luxury_discreet".to_string())
            } else {
                Some("procurement".to_string())
            },
            summary: format!("Contract {i}"),
        });
    }

    let mut books = HouseBooks {
        total_buys: 1000,
        total_sells: 4000,
        net_profit: 3000,
        trade_count: 10,
        completed_contracts: contracts,
        warehouses: vec![WarehouseSite {
            port_id: ei_port,
            active: true,
        }],
        brokers: vec![
            BrokerSite {
                region: "Mediterranean".to_string(),
                active: true,
                tier: "local".to_string(),
            },
            BrokerSite {
                region: "North Atlantic".to_string(),
                active: true,
                tier: "local".to_string(),
            },
            BrokerSite {
                region: "East Indies".to_string(),
                active: true,
                tier: "local".to_string(),
            },
        ],
        licenses: vec![
            ActiveLicense {
                license_id: "high_rep_charter".to_string(),
                active: true,
            },
            ActiveLicense {
                license_id: "ei_access_charter".to_string(),
                active: true,
            },
            ActiveLicense {
                license_id: "west_africa_charter".to_string(),
                active: true,
            },
        ],
        policies: 1,
        credit: Some(CreditBook {
            total_borrowed: 500,
            defaults: 0,
            active: true,
            total_repaid: 0,
        }),
        credit_owed: 150,
        ..HouseBooks::default()
    };

    // With low heat: lawful_house, oceanic_reach, and commercial_empire complete.
    let first_closure = evaluate_victory_closure(&world, &books);
    let first_ids: Vec<&str> = first_closure.iter().map(|v| v.path_id.as_str()).collect();
    assert_eq!(
        first_ids,
        vec![
            PATH_LAWFUL_HOUSE,
            PATH_OCEANIC_REACH,
            PATH_COMMERCIAL_EMPIRE
        ]
    );
    assert!(first_closure[0].is_first);
    assert!(!first_closure[1].is_first);

    // Record those completed paths, remove East Indies broker to exercise the
    // warehouse fallback in is_oceanic_complete, and raise heat into 10..=40
    // so shadow_network completes while already-recorded paths are skipped.
    books.completed_paths.push(first_closure[0].clone());
    books.completed_paths.push(first_closure[2].clone());
    books.brokers.retain(|b| b.region != "East Indies");
    world.captain.standing.heat[0] = 20;

    let second_closure = evaluate_victory_closure(&world, &books);
    let second_ids: Vec<&str> = second_closure.iter().map(|v| v.path_id.as_str()).collect();
    assert_eq!(second_ids, vec![PATH_SHADOW_NETWORK, PATH_OCEANIC_REACH]);
    assert!(!second_closure[0].is_first);

    // Exact parity against compute_victory_progress.
    let progress = compute_victory_progress(&world, &books);
    let expected: Vec<&str> = progress
        .iter()
        .filter(|p| {
            p.requirements.iter().all(|r| r.status == "met")
                && !books
                    .completed_paths
                    .iter()
                    .any(|done| done.path_id == p.path_id)
        })
        .map(|p| p.path_id.as_str())
        .collect();
    let mut got_sorted = second_ids.clone();
    let mut exp_sorted = expected;
    got_sorted.sort_unstable();
    exp_sorted.sort_unstable();
    assert_eq!(got_sorted, exp_sorted);
}

#[test]
fn walk_sell_curve_split_order_invariance_across_multiple_lots() {
    let s = Session::new("Ada", "merchant", 99, None).unwrap();
    let (port_idx, port_ref) = s
        .world()
        .ports
        .iter()
        .enumerate()
        .find(|(_, p)| p.market.iter().any(|m| m.good_id == "grain"))
        .unwrap();
    let port_id = port_ref.id.clone();

    // Seed two lots of grain: one bought locally (subject to cost cap) and one imported.
    let lots = vec![
        CargoItem {
            good_id: "grain".to_string(),
            quantity: 7,
            cost_basis: 53,
            acquired_port: port_id,
            acquired_region: "Mediterranean".to_string(),
            acquired_day: 1,
        },
        CargoItem {
            good_id: "grain".to_string(),
            quantity: 5,
            cost_basis: 40,
            acquired_port: "other_port".to_string(),
            acquired_region: "North Atlantic".to_string(),
            acquired_day: 1,
        },
    ];

    let pricing = PricingDef {
        buy_price_mult: 1.0,
        sell_price_mult: 1.0,
        luxury_sell_bonus: 0.0,
        port_fee_mult: 1.0,
    };

    let mut captain_all = s.world().captain.clone();
    captain_all.cargo = lots.clone();
    let mut port_all = s.world().ports[port_idx].clone();

    let (quoted_total, _) =
        quote_sell(&captain_all, &port_all, "grain", 10, Some(&pricing)).unwrap();

    let (r_all, _) = execute_sell_order(
        &mut captain_all,
        &mut port_all,
        "grain",
        10,
        1,
        Some(&pricing),
    )
    .unwrap();

    let mut captain_split = s.world().captain.clone();
    captain_split.cargo = lots;
    let mut port_split = s.world().ports[port_idx].clone();
    let (r1, _) = execute_sell_order(
        &mut captain_split,
        &mut port_split,
        "grain",
        4,
        1,
        Some(&pricing),
    )
    .unwrap();
    let (r2, _) = execute_sell_order(
        &mut captain_split,
        &mut port_split,
        "grain",
        6,
        2,
        Some(&pricing),
    )
    .unwrap();

    assert_eq!(r_all.total_price, quoted_total);
    assert_eq!(r_all.total_price, r1.total_price + r2.total_price);
    assert_eq!(captain_all.cargo.len(), captain_split.cargo.len());
    assert_eq!(
        captain_all.cargo[0].quantity,
        captain_split.cargo[0].quantity
    );
    assert_eq!(
        captain_all.cargo[0].cost_basis,
        captain_split.cargo[0].cost_basis
    );
}
