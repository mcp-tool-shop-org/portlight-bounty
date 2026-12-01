//! The tuned overlay: allow-list, drift guard and exact reach.

use portlight_sim::content::{content, overlay_active};
use portlight_sim::tuned::{
    apply, base_value, diff_paths, overlay_value, rows, tuned_value, BIAS_CAPTAINS,
    PRICE_ONLY_CAPTAINS, SILVER_CAPTAINS, SILVER_MAX_RATIO, TUNED_CAPTAINS,
};
use serde_json::{json, Value};
use std::panic::catch_unwind;

/// Turns `captains[id=x].pricing.y` into `.captains[3].pricing.y` for diffing.
fn index_path(base: &Value, path: &str) -> String {
    let (list, rest) = path.split_once("[id=").expect("bracket");
    let (id, tail) = rest.split_once(']').expect("close");
    let items = base[list].as_array().expect("list");
    let at = items
        .iter()
        .position(|item| item["id"] == id)
        .expect("id in base");
    format!(".{list}[{at}]{tail}")
}

fn overlay_of(rows: Value) -> Value {
    json!({ "note": "test", "rows": rows })
}

fn rejects(overlay: Value, needle: &str) {
    let base = base_value();
    let err = catch_unwind(|| apply(&base, &overlay)).expect_err("overlay must panic");
    let text = err
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| err.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default();
    assert!(
        text.contains(needle),
        "panic text {text:?} lacks {needle:?}"
    );
}

#[test]
fn embedded_overlay_validates_and_changes_only_its_rows() {
    let base = base_value();
    let tuned = tuned_value();
    let parsed = rows(&overlay_value());
    assert!(!parsed.is_empty());
    let mut got = Vec::new();
    diff_paths(&base, &tuned, "", &mut got);
    got.sort();
    let mut want: Vec<String> = parsed.iter().map(|r| index_path(&base, &r.path)).collect();
    want.sort();
    assert_eq!(
        got, want,
        "content differs from the extract outside the rows"
    );
    for row in &parsed {
        let mut here = Vec::new();
        diff_paths(&base, &tuned, "", &mut here);
        assert!(here.contains(&index_path(&base, &row.path)), "{}", row.path);
    }
}

#[test]
fn overlay_reaches_only_the_allow_list() {
    for row in rows(&overlay_value()) {
        let path = row.path.as_str();
        if let Some(rest) = path.strip_prefix("captains[id=") {
            let id = rest.split(']').next().unwrap();
            let price_only = PRICE_ONLY_CAPTAINS.contains(&id);
            assert!(price_only || TUNED_CAPTAINS.contains(&id), "{path}");
            let prices = [
                "pricing.buy_price_mult",
                "pricing.sell_price_mult",
                "pricing.port_fee_mult",
            ];
            let beyond_prices = [
                "voyage.provision_burn",
                "bounty_reward_mult",
                "starting_silver",
            ];
            let reachable = prices.iter().any(|f| path.ends_with(f))
                || (!price_only && beyond_prices.iter().any(|f| path.ends_with(f)));
            assert!(reachable, "{path}");
            if path.ends_with("starting_silver") {
                assert!(SILVER_CAPTAINS.contains(&id), "{path}");
            }
        } else {
            assert!(path.starts_with("contracts[id="), "{path}");
            assert!(path.ends_with(".captain_bias"), "{path}");
            let added = &row.tuned.as_array().unwrap()[row.base.as_array().unwrap().len()..];
            assert!(added
                .iter()
                .all(|v| BIAS_CAPTAINS.contains(&v.as_str().unwrap())));
        }
    }
}

#[test]
fn every_other_path_is_refused() {
    for path in [
        "captains[id=scholar].starting_silver",
        "captains[id=merchant].starting_silver",
        "captains[id=dockhand].starting_provisions",
        "captains[id=dockhand].pricing.luxury_sell_bonus",
        "captains[id=dockhand].voyage.speed_bonus",
        "captains[id=dockhand].inspection.seizure_risk",
        "captains[id=merchant].pricing.buy_price_mult",
        "captains[id=navigator].pricing.buy_price_mult",
        "captains[id=merchant_prince].pricing.sell_price_mult",
        "captains[id=corsair].voyage.provision_burn",
        "captains[id=corsair].starting_silver",
        "captains[id=corsair].pricing.luxury_sell_bonus",
        "captains.dockhand.pricing.buy_price_mult",
        "ships[id=cutter].hold",
        "goods[id=grain].base_price",
        "contracts[id=proc_grain_feed].reward_per_unit",
        "captains[*].pricing.buy_price_mult",
    ] {
        let overlay = overlay_of(json!([{"path": path, "base": 1.0, "tuned": 1.1}]));
        let base = base_value();
        assert!(
            catch_unwind(|| apply(&base, &overlay)).is_err(),
            "{path} must be refused"
        );
    }
}

/// The dockhand's purse is the one starting purse the overlay can reach, and
/// only upward, by a whole number, to at most double.
#[test]
fn starting_silver_is_the_dockhands_alone_and_bounded() {
    let path = "captains[id=dockhand].starting_silver";
    let base = base_value();
    let silver_of = |content: &Value, id: &str| {
        content["captains"]
            .as_array()
            .unwrap()
            .iter()
            .find(|captain| captain["id"] == id)
            .unwrap()["starting_silver"]
            .clone()
    };
    let current = silver_of(&base, "dockhand").as_i64().unwrap();
    assert_eq!(SILVER_CAPTAINS, ["dockhand"]);

    let raised = apply(
        &base,
        &overlay_of(json!([{"path": path, "base": current, "tuned": current + 150}])),
    );
    // Still a whole number: the content reads the purse as an integer.
    assert_eq!(silver_of(&raised, "dockhand"), json!(current + 150));
    assert!(silver_of(&raised, "dockhand").is_i64());
    let most = current * SILVER_MAX_RATIO;
    apply(
        &base,
        &overlay_of(json!([{"path": path, "base": current, "tuned": most}])),
    );

    for (tuned, needle) in [
        (json!(current), "starting silver outside"),
        (json!(current - 1), "starting silver outside"),
        (json!(most + 1), "starting silver outside"),
        (json!(450.5), "not a whole number"),
        (json!("450"), "not a whole number"),
    ] {
        rejects(
            overlay_of(json!([{"path": path, "base": current, "tuned": tuned}])),
            needle,
        );
    }
    rejects(
        overlay_of(json!([{"path": path, "base": current + 1, "tuned": current + 150}])),
        "base does not match",
    );
    for captain in base["captains"].as_array().unwrap() {
        let id = captain["id"].as_str().unwrap();
        if id == "dockhand" {
            continue;
        }
        let silver = captain["starting_silver"].as_i64().unwrap();
        rejects(
            overlay_of(json!([{
                "path": format!("captains[id={id}].starting_silver"),
                "base": silver,
                "tuned": silver + 50
            }])),
            "captain not allowed",
        );
    }
}

/// The corsair's three price terms are within the overlay's reach, under the
/// same bounds as every other price row. Nothing else of the corsair's is:
/// not its burn, not its purse.
#[test]
fn the_corsair_is_tunable_in_price_terms_alone() {
    assert_eq!(PRICE_ONLY_CAPTAINS, ["corsair"]);
    assert!(!TUNED_CAPTAINS.contains(&"corsair"));
    assert!(!SILVER_CAPTAINS.contains(&"corsair"));
    let base = base_value();
    let corsair = base["captains"]
        .as_array()
        .unwrap()
        .iter()
        .find(|captain| captain["id"] == "corsair")
        .unwrap()
        .clone();

    for field in ["buy_price_mult", "sell_price_mult", "port_fee_mult"] {
        let path = format!("captains[id=corsair].pricing.{field}");
        let current = corsair["pricing"][field].as_f64().unwrap();
        let tuned = apply(
            &base,
            &overlay_of(json!([{"path": path, "base": current, "tuned": current + 0.05}])),
        );
        let mut changed = Vec::new();
        diff_paths(&base, &tuned, "", &mut changed);
        assert_eq!(changed, vec![index_path(&base, &path)], "{path}");
        for outside in [0.49, 1.51] {
            rejects(
                overlay_of(json!([{"path": path, "base": current, "tuned": outside}])),
                "outside",
            );
        }
    }

    // The fence. Each row names the extract's real value, so it is refused for
    // what it reaches and not for a wrong base.
    let burn = corsair["voyage"]["provision_burn"].as_f64().unwrap();
    rejects(
        overlay_of(json!([{
            "path": "captains[id=corsair].voyage.provision_burn",
            "base": burn,
            "tuned": burn + 0.05
        }])),
        "only this captain's pricing is allowed",
    );
    let silver = corsair["starting_silver"].as_i64().unwrap();
    rejects(
        overlay_of(json!([{
            "path": "captains[id=corsair].starting_silver",
            "base": silver,
            "tuned": silver + 50
        }])),
        "captain not allowed",
    );
    rejects(
        overlay_of(json!([{
            "path": "captains[id=corsair].bounty_reward_mult",
            "base": 1.0,
            "tuned": 1.2
        }])),
        "captain not allowed",
    );
    let speed = corsair["voyage"]["speed_bonus"].as_f64().unwrap();
    rejects(
        overlay_of(json!([{
            "path": "captains[id=corsair].voyage.speed_bonus",
            "base": speed,
            "tuned": speed + 0.5
        }])),
        "only this captain's pricing is allowed",
    );
    let luxury = corsair["pricing"]["luxury_sell_bonus"].as_f64().unwrap();
    rejects(
        overlay_of(json!([{
            "path": "captains[id=corsair].pricing.luxury_sell_bonus",
            "base": luxury,
            "tuned": luxury + 0.6
        }])),
        "pricing field not allowed",
    );
}

#[test]
fn a_wrong_base_value_is_refused() {
    rejects(
        overlay_of(json!([{
            "path": "captains[id=dockhand].pricing.buy_price_mult",
            "base": 1.5,
            "tuned": 1.1
        }])),
        "base does not match",
    );
}

#[test]
fn extreme_missing_or_unchanged_values_are_refused() {
    let path = "captains[id=dockhand].pricing.buy_price_mult";
    rejects(
        overlay_of(json!([{"path": path, "base": 1.0, "tuned": 0.1}])),
        "outside",
    );
    rejects(
        overlay_of(json!([{"path": path, "base": 1.0, "tuned": 9.0}])),
        "outside",
    );
    rejects(
        overlay_of(json!([{"path": path, "base": 1.0, "tuned": 1.0}])),
        "changes nothing",
    );
    rejects(
        overlay_of(json!([{"path": path, "base": 1.0, "tuned": "1.1"}])),
        "not a number",
    );
    rejects(
        overlay_of(json!([{"path": path, "base": 1.0}])),
        "without tuned",
    );
    rejects(
        overlay_of(json!([
            {"path": path, "base": 1.0, "tuned": 1.1},
            {"path": path, "base": 1.0, "tuned": 1.2}
        ])),
        "duplicate",
    );
    rejects(
        overlay_of(json!([{"path": path, "base": 1.0, "tuned": 1.1, "extra": 1}])),
        "unknown row key",
    );
    rejects(json!({"rows": [], "silver": 1}), "unknown top-level key");
}

#[test]
fn captain_bias_is_append_only() {
    let path = "contracts[id=proc_grain_feed].captain_bias";
    let base = base_value();
    let current = base["contracts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "proc_grain_feed")
        .unwrap()["captain_bias"]
        .clone();
    let mut appended = current.as_array().unwrap().clone();
    appended.push(json!("dockhand"));
    let ok = overlay_of(json!([{"path": path, "base": current, "tuned": appended}]));
    let tuned = apply(&base, &ok);
    assert!(tuned["contracts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["id"] == "proc_grain_feed"
            && c["captain_bias"].as_array().unwrap().last().unwrap() == "dockhand"));
    // Removing, reordering, replacing, adding a disallowed captain or a
    // duplicate are all refused.
    rejects(
        overlay_of(json!([{"path": path, "base": current, "tuned": []}])),
        "append-only",
    );
    rejects(
        overlay_of(json!([{"path": path, "base": current, "tuned": ["dockhand"]}])),
        "append-only",
    );
    rejects(
        overlay_of(json!([{"path": path, "base": current, "tuned": ["navigator", "dockhand"]}])),
        "append-only",
    );
    let mut with_smuggler = current.as_array().unwrap().clone();
    with_smuggler.push(json!("smuggler"));
    rejects(
        overlay_of(json!([{"path": path, "base": current, "tuned": with_smuggler}])),
        "not allowed",
    );
    let mut twice = current.as_array().unwrap().clone();
    twice.push(json!("dockhand"));
    twice.push(json!("dockhand"));
    rejects(
        overlay_of(json!([{"path": path, "base": current, "tuned": twice}])),
        "already present",
    );
    rejects(
        overlay_of(json!([{"path": path, "base": ["wrong"], "tuned": ["wrong", "dockhand"]}])),
        "base does not match",
    );
}

#[test]
fn content_follows_the_feature() {
    let want = if cfg!(feature = "python-base") {
        base_value()
    } else {
        tuned_value()
    };
    assert_eq!(overlay_active(), !cfg!(feature = "python-base"));
    let dock = content().captain("dockhand").expect("dockhand");
    let want_buy = want["captains"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "dockhand")
        .unwrap()["pricing"]["buy_price_mult"]
        .as_f64()
        .unwrap();
    assert_eq!(dock.pricing.buy_price_mult, want_buy);
    // Starting silver follows the feature too: the extract's under
    // `python-base`, and the overlay's otherwise.
    for captain in &content().captains {
        let silver = want["captains"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == captain.id.as_str())
            .unwrap()["starting_silver"]
            .as_i64()
            .unwrap();
        assert_eq!(captain.starting_silver, silver, "{}", captain.id);
    }
}

#[test]
fn reward_row_is_bounded_and_hunter_only() {
    let row = |path: &str, base: f64, tuned: f64| {
        overlay_of(json!([{"path": path, "base": base, "tuned": tuned}]))
    };
    let hunter = "captains[id=bounty_hunter].bounty_reward_mult";
    rejects(row(hunter, 1.0, 1.3), "outside");
    rejects(row(hunter, 1.0, 1.2501), "outside");
    rejects(row(hunter, 1.0, 1.0), "outside");
    rejects(row(hunter, 1.0, 0.9), "outside");
    rejects(row(hunter, 1.1, 1.2), "must be the default");
    for other in ["dockhand", "privateer", "merchant"] {
        let path = format!("captains[id={other}].bounty_reward_mult");
        let overlay = row(&path, 1.0, 1.2);
        let base = base_value();
        assert!(
            catch_unwind(|| apply(&base, &overlay)).is_err(),
            "{path} must be refused"
        );
    }
    // The cap is allowed; the field then lands on the hunter alone.
    let ok = apply(&base_value(), &row(hunter, 1.0, 1.25));
    let mults: Vec<_> = ok["captains"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c.get("bounty_reward_mult").is_some())
        .map(|c| c["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(mults, vec!["bounty_hunter"]);
}

#[test]
fn only_the_hunter_has_a_claim_multiplier() {
    for captain in &content().captains {
        let want = if captain.id == "bounty_hunter" && !cfg!(feature = "python-base") {
            1.25
        } else {
            1.0
        };
        assert_eq!(captain.bounty_reward_mult, want, "{}", captain.id);
    }
    // The extract itself has no such field.
    assert!(base_value()["captains"]
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c.get("bounty_reward_mult").is_none()));
}
