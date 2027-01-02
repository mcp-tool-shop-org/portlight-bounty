//! Price formula, market ticks, and buy/sell execution.
//!
//! Mirrors `portlight.engine.economy` for the trade path. Captain price
//! modifiers are optional: `new_game` prices the world without them, and the
//! script runner reapplies them the way `Session._recalc` does after a trade.

use sha2::{Digest, Sha256};

use crate::content::{self, PricingDef};
use crate::error::SimError;
use crate::model::{Captain, CargoItem, Port, CONTRABAND};
use crate::pyrand::PyRandom;
use crate::util::{py_round, py_trunc};

#[derive(Debug, Clone)]
pub struct TradeReceipt {
    pub receipt_id: String,
    pub captain_name: String,
    pub port_id: String,
    pub good_id: String,
    pub action: &'static str,
    pub quantity: i64,
    pub unit_price: i64,
    pub total_price: i64,
    pub day: i64,
    pub stock_before: i64,
    pub stock_after: i64,
}

/// How far scarcity can lift a price under the shipped rules: a good is never
/// worth more than this many times what it is worth at its target stock.
///
/// The ceiling holds at every stock level. Applied only to an empty shelf, it
/// made the last unit cost several times more than the one after it.
pub const SHIPPED_SCARCITY_CAP: f64 = 3.5;

pub fn slot_buy_price(
    slot: &crate::model::MarketSlot,
    base_price: i64,
    pricing: Option<&PricingDef>,
    stock: i64,
    cap_scarcity: bool,
) -> i64 {
    let mut scarcity = slot.stock_target as f64 / stock.max(1) as f64;
    if cap_scarcity {
        scarcity = scarcity.min(SHIPPED_SCARCITY_CAP);
    }
    let raw = base_price as f64 * scarcity / slot.local_affinity.max(0.1);
    let buy_mult = pricing.map(|p| p.buy_price_mult).unwrap_or(1.0);
    1.max(py_round(raw * (1.0 + slot.spread / 2.0) * buy_mult))
}

pub fn slot_sell_price(
    slot: &crate::model::MarketSlot,
    base_price: i64,
    category: &str,
    pricing: Option<&PricingDef>,
    stock: i64,
    flood_penalty: f64,
    cap_scarcity: bool,
) -> i64 {
    let mut scarcity = slot.stock_target as f64 / stock.max(1) as f64;
    if cap_scarcity {
        scarcity = scarcity.min(SHIPPED_SCARCITY_CAP);
    }
    let raw = base_price as f64 * scarcity / slot.local_affinity.max(0.1);
    let mut sell_mult = 1.0;
    if let Some(pricing) = pricing {
        sell_mult = pricing.sell_price_mult;
        if pricing.luxury_sell_bonus > 0.0 && category == "luxury" {
            sell_mult += pricing.luxury_sell_bonus;
        }
    }
    let flood_mult = 1.0 - flood_penalty * 0.5;
    1.max(py_round(
        raw * (1.0 - slot.spread / 2.0) * flood_mult * sell_mult,
    ))
}

pub fn recalculate_prices(port: &mut Port, pricing: Option<&PricingDef>) {
    recalculate_prices_ext(port, pricing, false);
}

pub fn recalculate_prices_ext(port: &mut Port, pricing: Option<&PricingDef>, cap_scarcity: bool) {
    let catalog = content::content();
    for slot in &mut port.market {
        let Some(good) = catalog.good(&slot.good_id) else {
            continue;
        };
        slot.buy_price = slot_buy_price(
            slot,
            good.base_price,
            pricing,
            slot.stock_current,
            cap_scarcity,
        );
        slot.sell_price = slot_sell_price(
            slot,
            good.base_price,
            &good.category,
            pricing,
            slot.stock_current,
            slot.flood_penalty,
            cap_scarcity,
        );
    }
}

/// Quote `(total_price, avg_unit_price)` for buying `qty` units of `good_id`.
///
/// Each unit is priced at the stock left when it is bought, with the same
/// function that sets the price on the shelf. So an order costs what the same
/// units cost bought one at a time, however it is split.
pub fn quote_buy(
    port: &Port,
    good_id: &str,
    qty: i64,
    pricing: Option<&PricingDef>,
) -> Option<(i64, i64)> {
    if qty <= 0 {
        return None;
    }
    let slot = port.slot(good_id)?;
    let good = content::content().good(good_id)?;
    let mut total = 0i64;
    for u in 0..qty {
        let stock = (slot.stock_current - u).max(0);
        total = total.saturating_add(slot_buy_price(slot, good.base_price, pricing, stock, true));
    }
    let avg = py_round(total as f64 / qty as f64).max(1);
    Some((total, avg))
}

/// What a sale on the shipped curve comes to.
struct SellWalk {
    total: i64,
    /// The flood penalty after the last unit, built up one unit at a time so
    /// it is the same number whether the units went in one order or several.
    flood_penalty: f64,
    /// What left the hold, one entry for each lot the units came from.
    slices: Vec<CargoItem>,
}

/// Sell `qty` units of `good` out of `cargo`, oldest lot first, one unit at a
/// time on the shipped curve.
///
/// Each unit is priced at the stock and flood penalty it meets, with the
/// function that sets the price on the shelf, and then adds itself to both.
///
/// A unit bought at this port can never be sold back to it for more than it
/// cost, however long the captain waits. Python lifts that cap after three
/// days, which let a captain buy a shelf out and sell it back into the
/// shortage. A port-to-port trade is untouched: the cap follows the port the
/// cargo was bought at.
///
/// A unit's cost is what the hold's books give up when that one unit leaves,
/// so a lot never pays back more than its cost basis, and a sale comes to the
/// same silver, and leaves the same cost on the units still in the hold,
/// however it is split into orders. Rounding the average cost of each unit on
/// its own let twelve units bought for 91 sell back for 96.
///
/// A lot that cost nothing was not bought. Pelts hunted in port are the one
/// case: they carry the port they were taken at, and sell there at the shelf
/// price like cargo from anywhere else.
fn walk_sell_curve(
    slot: &crate::model::MarketSlot,
    good: &crate::content::GoodDef,
    pricing: Option<&PricingDef>,
    port_id: &str,
    cargo: &mut Vec<CargoItem>,
    qty: i64,
) -> SellWalk {
    let target = slot.stock_target.max(1) as f64;
    let mut stock = slot.stock_current;
    let mut flood = slot.flood_penalty;
    let mut total = 0i64;
    let mut slices: Vec<CargoItem> = Vec::new();
    let mut remaining = qty;
    let mut idx = 0usize;

    while remaining > 0 && idx < cargo.len() {
        if cargo[idx].good_id != good.id {
            idx += 1;
            continue;
        }
        let available = cargo[idx].quantity;
        if available <= 0 {
            cargo.remove(idx);
            continue;
        }
        let take = remaining.min(available);
        let acquired_here = cargo[idx].acquired_port == port_id;
        let mut lot_consumed_cost = 0i64;

        for _ in 0..take {
            let lot_qty = cargo[idx].quantity;
            let lot_cost = cargo[idx].cost_basis;
            let cost_per = if lot_qty != 0 {
                lot_cost as f64 / lot_qty as f64
            } else {
                0.0
            };
            let leftover_qty = lot_qty - 1;
            let leftover_cost = if leftover_qty != 0 {
                py_round(cost_per * leftover_qty as f64)
            } else {
                0
            };
            let unit_cost = lot_cost - leftover_cost;
            cargo[idx].quantity = leftover_qty;
            cargo[idx].cost_basis = leftover_cost;

            let mut unit = slot_sell_price(
                slot,
                good.base_price,
                &good.category,
                pricing,
                stock,
                flood,
                true,
            );
            if acquired_here && lot_cost > 0 {
                unit = unit.min(unit_cost.max(0));
            }
            total = total.saturating_add(unit);
            stock = stock.saturating_add(1);
            flood = 1.0_f64.min(flood + 1.0 / target * 0.3);
            lot_consumed_cost = lot_consumed_cost.saturating_add(unit_cost);
        }

        remaining -= take;
        if cargo[idx].quantity <= 0 {
            let mut removed = cargo.remove(idx);
            removed.quantity = take;
            removed.cost_basis = lot_consumed_cost;
            slices.push(removed);
        } else {
            slices.push(CargoItem {
                good_id: cargo[idx].good_id.clone(),
                quantity: take,
                cost_basis: lot_consumed_cost,
                acquired_port: cargo[idx].acquired_port.clone(),
                acquired_region: cargo[idx].acquired_region.clone(),
                acquired_day: cargo[idx].acquired_day,
            });
            idx += 1;
        }
    }

    SellWalk {
        total,
        flood_penalty: flood,
        slices,
    }
}

/// Quote `(total_price, avg_unit_price)` for selling `qty` units of `good_id`.
///
/// The units come out of the hold oldest first, as a sale takes them, and are
/// priced by the same walk as [`execute_sell_order`]. Units the hold does not
/// have are quoted as cargo from somewhere else.
pub fn quote_sell(
    captain: &Captain,
    port: &Port,
    good_id: &str,
    qty: i64,
    pricing: Option<&PricingDef>,
) -> Option<(i64, i64)> {
    if qty <= 0 {
        return None;
    }
    let slot = port.slot(good_id)?;
    let good = content::content().good(good_id)?;
    let mut cargo_copy = captain.cargo.clone();
    let short = qty.saturating_sub(cargo_quantity(&cargo_copy, good_id));
    if short > 0 {
        cargo_copy.push(CargoItem {
            good_id: good_id.to_string(),
            quantity: short,
            cost_basis: 0,
            acquired_port: String::new(),
            acquired_region: String::new(),
            acquired_day: captain.day,
        });
    }
    let walk = walk_sell_curve(slot, good, pricing, &port.id, &mut cargo_copy, qty);
    let avg = py_round(walk.total as f64 / qty as f64).max(1);
    Some((walk.total, avg))
}

/// How far a shelf moves toward its target in one day, before any market
/// event.
///
/// Python moves it by `restock_rate`, faster the further it is from the
/// target, and rounds the move to whole units. A rate of 0.3 rounds to nothing
/// at every distance, so such a shelf never refilled unless a market event
/// happened to fill it. Six shelves have that rate.
///
/// `shipped_day` is the day being ticked under the shipped rules, and `None`
/// under the Python-compatible ones. Under the shipped rules a shelf that is
/// short, and whose move rounds to nothing, gains one unit every
/// `round(1 / restock_rate)` days: every third day at 0.3, so an empty shelf
/// of four refills in twelve days and stays scarce.
pub(crate) fn restock_step(slot: &crate::model::MarketSlot, shipped_day: Option<i64>) -> i64 {
    let diff = slot.stock_target - slot.stock_current;
    if diff == 0 {
        return 0;
    }
    if (diff.abs() as f64) <= slot.restock_rate {
        return diff;
    }
    let mut pull =
        slot.restock_rate * (1.0 + diff.abs() as f64 / slot.stock_target.max(1) as f64 * 0.5);
    if diff < 0 {
        pull = -pull * 0.5;
    }
    let step = py_round(pull);
    if step == 0 && diff > 0 && slot.restock_rate > 0.0 {
        if let Some(day) = shipped_day {
            let period = (1.0 / slot.restock_rate).round().max(1.0) as i64;
            if day.rem_euclid(period) == 0 {
                return 1;
            }
        }
    }
    step
}

/// Advance every port market `days` times, as Python does.
///
/// `current_day == 0` skips seasonal demand, which is what `Session.advance`
/// does: it calls `tick_markets` without `current_day`.
pub fn tick_markets(
    ports: &mut [Port],
    days: i64,
    rng: &mut PyRandom,
    current_day: i64,
) -> Vec<String> {
    tick_markets_ext(ports, days, rng, current_day, None)
}

/// [`tick_markets`], with the shipped rules' restock when `shipped_day` is
/// the first day being ticked. See [`restock_step`]. The random draws are the
/// same either way.
pub fn tick_markets_ext(
    ports: &mut [Port],
    days: i64,
    rng: &mut PyRandom,
    current_day: i64,
    shipped_day: Option<i64>,
) -> Vec<String> {
    let catalog = content::content();
    let mut messages = Vec::new();
    for port in ports.iter_mut() {
        let seasonal = if current_day > 0 {
            catalog.season_profile(&port.region, current_day)
        } else {
            None
        };
        for slot in &mut port.market {
            for elapsed in 0..days {
                slot.stock_current +=
                    restock_step(slot, shipped_day.map(|day| day.saturating_add(elapsed)));
                if slot.flood_penalty > 0.0 {
                    slot.flood_penalty = 0.0_f64.max(slot.flood_penalty - 0.05);
                }
                if rng.random() < 0.08 {
                    let shock = rng.randint(-4, 4);
                    slot.stock_current = 0.max(slot.stock_current + shock);
                }
                if let Some(profile) = seasonal {
                    if let Some(demand_mult) = profile.market_effects.get(&slot.good_id).copied() {
                        if demand_mult > 1.0 {
                            let drain = py_trunc((demand_mult - 1.0) * slot.restock_rate * 0.5);
                            slot.stock_current = 0.max(slot.stock_current - drain);
                        } else if demand_mult < 1.0 {
                            let surplus = py_trunc((1.0 - demand_mult) * slot.restock_rate * 0.5);
                            slot.stock_current += surplus;
                        }
                    }
                }
            }
        }
        if rng.random() < 0.03 * days as f64 && !port.market.is_empty() {
            let idx = rng.choice_index(port.market.len());
            let direction = if rng.choice_index(2) == 0 { -1 } else { 1 };
            let magnitude = rng.randint(5, 12);
            let good_name = port.market[idx].good_id.clone();
            let port_name = port.name.clone();
            let slot = &mut port.market[idx];
            slot.stock_current = 0.max(slot.stock_current + direction * magnitude);
            if direction > 0 {
                messages.push(format!("Supply glut: {good_name} floods {port_name}"));
            } else {
                messages.push(format!("Shortage: {good_name} scarce at {port_name}"));
            }
        }
    }
    messages
}

pub fn item_weight(good_id: &str, quantity: i64) -> f64 {
    let per = content::content()
        .good(good_id)
        .map(|g| g.weight_per_unit)
        .unwrap_or(1.0);
    quantity as f64 * per
}

pub fn cargo_weight(items: &[CargoItem]) -> f64 {
    items
        .iter()
        .map(|item| item_weight(&item.good_id, item.quantity))
        .sum()
}

pub fn cargo_quantity(items: &[CargoItem], good_id: &str) -> i64 {
    items
        .iter()
        .filter(|item| item.good_id == good_id)
        .map(|item| item.quantity)
        .sum()
}

pub fn consume_cargo_fifo(items: &mut Vec<CargoItem>, good_id: &str, qty: i64) -> Vec<CargoItem> {
    let mut remaining = qty;
    let mut consumed = Vec::new();
    let mut i = 0;
    while remaining > 0 && i < items.len() {
        if items[i].good_id != good_id {
            i += 1;
            continue;
        }
        let take = remaining.min(items[i].quantity);
        let item_cost = items[i].cost_basis;
        let cost_per = if items[i].quantity != 0 {
            item_cost as f64 / items[i].quantity as f64
        } else {
            0.0
        };
        let leftover_qty = items[i].quantity - take;
        let leftover_cost = if leftover_qty != 0 {
            py_round(cost_per * leftover_qty as f64)
        } else {
            0
        };
        let take_cost = item_cost - leftover_cost;
        consumed.push(CargoItem {
            good_id: items[i].good_id.clone(),
            quantity: take,
            cost_basis: take_cost,
            acquired_port: items[i].acquired_port.clone(),
            acquired_region: items[i].acquired_region.clone(),
            acquired_day: items[i].acquired_day,
        });
        items[i].cost_basis = leftover_cost;
        items[i].quantity = leftover_qty;
        remaining -= take;
        if items[i].quantity <= 0 {
            items.remove(i);
        } else {
            i += 1;
        }
    }
    consumed
}

/// `work_docks`. One `randint(3, 5)`, then silver and `captain.day`.
///
/// The session copies `captain.day` onto `world.day` afterwards. This draw
/// does not tick markets, provisions, wages, or reputation.
pub fn work_docks(captain: &mut Captain, rng: &mut PyRandom) -> i64 {
    let earned = rng.randint(3, 5);
    captain.silver = captain.silver.saturating_add(earned);
    captain.day = captain.day.saturating_add(1);
    earned
}

fn receipt_id(captain_name: &str, port_id: &str, good_id: &str, day: i64, seq: u64) -> String {
    let raw = format!("{captain_name}:{port_id}:{good_id}:{day}:{seq}");
    let hash = Sha256::digest(raw.as_bytes());
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(16);
    for byte in hash.iter().take(8) {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}

pub fn execute_buy(
    captain: &mut Captain,
    port: &mut Port,
    good_id: &str,
    qty: i64,
    seq: u64,
) -> Result<TradeReceipt, SimError> {
    execute_buy_order(captain, port, good_id, qty, seq, None)
}

pub fn execute_buy_order(
    captain: &mut Captain,
    port: &mut Port,
    good_id: &str,
    qty: i64,
    seq: u64,
    curve_pricing: Option<&PricingDef>,
) -> Result<TradeReceipt, SimError> {
    let Some(slot_idx) = port.market.iter().position(|s| s.good_id == good_id) else {
        let catalog = content::content();
        for slot in &port.market {
            if let Some(good) = catalog.good(&slot.good_id) {
                let normalized = good.name.to_lowercase().replace(' ', "_");
                if normalized == good_id.to_lowercase() {
                    return Err(SimError::GoodNotAvailable {
                        good_id: good_id.to_string(),
                        port_name: port.name.clone(),
                        suggestion: Some(slot.good_id.clone()),
                    });
                }
            }
        }
        return Err(SimError::GoodNotAvailable {
            good_id: good_id.to_string(),
            port_name: port.name.clone(),
            suggestion: None,
        });
    };
    if qty <= 0 {
        return Err(SimError::QuantityMustBePositive);
    }
    if qty > port.market[slot_idx].stock_current {
        let stock = port.market[slot_idx].stock_current;
        return Err(SimError::OnlyStock {
            stock,
            good_id: good_id.to_string(),
        });
    }
    let (total, unit) = if let Some(pricing) = curve_pricing {
        if let Some((q_total, q_avg)) = quote_buy(port, good_id, qty, Some(pricing)) {
            (q_total, q_avg)
        } else {
            let u = port.market[slot_idx].buy_price;
            (u.saturating_mul(qty), u)
        }
    } else {
        let u = port.market[slot_idx].buy_price;
        (u.saturating_mul(qty), u)
    };
    if total > captain.silver {
        return Err(SimError::NeedSilver {
            need: total,
            have: captain.silver,
        });
    }
    let Some(ship) = captain.ship.as_ref() else {
        return Err(SimError::NoShip);
    };
    let capacity = crate::ship::resolve_cargo_capacity(ship);
    let current_weight = cargo_weight(&captain.cargo);
    let weight_per = content::content()
        .good(good_id)
        .map(|g| g.weight_per_unit)
        .unwrap_or(1.0);
    if current_weight + qty as f64 * weight_per > capacity as f64 {
        return Err(SimError::NotEnoughCargoSpace);
    }

    let stock_before = port.market[slot_idx].stock_current;
    captain.silver -= total;
    port.market[slot_idx].stock_current -= qty;
    let port_id = port.id.clone();
    let region = port.region.clone();
    if let Some(existing) = captain
        .cargo
        .iter_mut()
        .find(|c| c.good_id == good_id && c.acquired_port == port_id)
    {
        existing.cost_basis = existing.cost_basis.saturating_add(total);
        existing.quantity = existing.quantity.saturating_add(qty);
        existing.acquired_day = existing.acquired_day.max(captain.day);
    } else {
        captain.cargo.push(CargoItem {
            good_id: good_id.to_string(),
            quantity: qty,
            cost_basis: total,
            acquired_port: port_id.clone(),
            acquired_region: region,
            acquired_day: captain.day,
        });
    }
    let stock_after = port.market[slot_idx].stock_current;
    Ok(TradeReceipt {
        receipt_id: receipt_id(&captain.name, &port.id, good_id, captain.day, seq),
        captain_name: captain.name.clone(),
        port_id: port.id.clone(),
        good_id: good_id.to_string(),
        action: "buy",
        quantity: qty,
        unit_price: unit,
        total_price: total,
        day: captain.day,
        stock_before,
        stock_after,
    })
}

pub fn execute_sell(
    captain: &mut Captain,
    port: &mut Port,
    good_id: &str,
    qty: i64,
    seq: u64,
) -> Result<TradeReceipt, SimError> {
    let (receipt, _) = execute_sell_order(captain, port, good_id, qty, seq, None)?;
    Ok(receipt)
}

pub fn execute_sell_order(
    captain: &mut Captain,
    port: &mut Port,
    good_id: &str,
    qty: i64,
    seq: u64,
    curve_pricing: Option<&PricingDef>,
) -> Result<(TradeReceipt, Vec<CargoItem>), SimError> {
    if let Some(good) = content::content().good(good_id) {
        if good.category == "contraband" && !port.has_feature("black_market") {
            return Err(SimError::Harbormaster {
                good_id: good_id.to_string(),
            });
        }
    }
    let Some(slot_idx) = port.market.iter().position(|s| s.good_id == good_id) else {
        return Err(SimError::PortDoesNotTrade {
            port_name: port.name.clone(),
            good_id: good_id.to_string(),
        });
    };
    if qty <= 0 {
        return Err(SimError::QuantityMustBePositive);
    }
    let have = cargo_quantity(&captain.cargo, good_id);
    if have < qty {
        return Err(SimError::OnlyHave {
            have,
            good_id: good_id.to_string(),
        });
    }

    let stock_before = port.market[slot_idx].stock_current;
    let sell_price = port.market[slot_idx].sell_price;
    let target = port.market[slot_idx].stock_target.max(1) as f64;
    let mut total = 0i64;
    let mut walked_flood = None;
    let slices;
    if let (Some(pricing), Some(good)) = (curve_pricing, content::content().good(good_id)) {
        let walk = walk_sell_curve(
            &port.market[slot_idx],
            good,
            Some(pricing),
            &port.id,
            &mut captain.cargo,
            qty,
        );
        total = walk.total;
        walked_flood = Some(walk.flood_penalty);
        slices = walk.slices;
    } else {
        slices = consume_cargo_fifo(&mut captain.cargo, good_id, qty);
        for slice in &slices {
            let mut unit_price = sell_price;
            let same_port =
                slice.acquired_port == port.id && (captain.day - slice.acquired_day) <= 3;
            if same_port && slice.quantity > 0 {
                let cost_per_unit = slice.cost_basis as f64 / slice.quantity as f64;
                if (unit_price as f64) > cost_per_unit {
                    unit_price = 1.max(py_round(cost_per_unit));
                }
            }
            total = total.saturating_add(unit_price.saturating_mul(slice.quantity));
        }
    }
    captain.silver = captain.silver.saturating_add(total);
    port.market[slot_idx].stock_current = port.market[slot_idx].stock_current.saturating_add(qty);
    port.market[slot_idx].flood_penalty = match walked_flood {
        // The shipped curve built the penalty up unit by unit.
        Some(flood) => flood,
        // Python adds the whole order at once.
        None => {
            let flood_increase = qty as f64 / target * 0.3;
            1.0_f64.min(port.market[slot_idx].flood_penalty + flood_increase)
        }
    };
    let unit_price = if qty != 0 {
        py_round(total as f64 / qty as f64)
    } else {
        0
    };
    let stock_after = port.market[slot_idx].stock_current;
    Ok((
        TradeReceipt {
            receipt_id: receipt_id(&captain.name, &port.id, good_id, captain.day, seq),
            captain_name: captain.name.clone(),
            port_id: port.id.clone(),
            good_id: good_id.to_string(),
            action: "sell",
            quantity: qty,
            unit_price,
            total_price: total,
            day: captain.day,
            stock_before,
            stock_after,
        },
        slices,
    ))
}

/// Session's post-sell cost estimate. Looks at cargo *after* the sale.
pub fn estimate_cost_basis(captain: &Captain, good_id: &str, qty: i64) -> i64 {
    for item in &captain.cargo {
        if item.good_id == good_id && item.quantity > 0 {
            let avg = item.cost_basis as f64 / item.quantity as f64;
            return py_trunc(avg * qty as f64);
        }
    }
    content::content()
        .good(good_id)
        .map(|g| g.base_price.saturating_mul(qty))
        .unwrap_or_else(|| qty.saturating_mul(10))
}

pub fn is_contraband(good_id: &str) -> bool {
    CONTRABAND.contains(&good_id)
}

#[cfg(test)]
mod restock_tests {
    use super::*;
    use crate::model::MarketSlot;

    fn shelf(stock: i64, target: i64, rate: f64) -> MarketSlot {
        MarketSlot {
            good_id: "silk".to_string(),
            stock_current: stock,
            stock_target: target,
            restock_rate: rate,
            local_affinity: 1.0,
            spread: 0.15,
            buy_price: 0,
            sell_price: 0,
            flood_penalty: 0.0,
        }
    }

    /// Restock alone, with no market events, from day 1.
    fn stock_by_day(mut slot: MarketSlot, days: i64, shipped: bool) -> Vec<i64> {
        (1..=days)
            .map(|day| {
                slot.stock_current += restock_step(&slot, shipped.then_some(day));
                slot.stock_current
            })
            .collect()
    }

    #[test]
    fn a_shelf_at_rate_point_three_never_refills_in_python() {
        assert_eq!(stock_by_day(shelf(0, 4, 0.3), 30, false), vec![0; 30]);
    }

    #[test]
    fn the_same_shelf_gains_a_unit_every_third_day_under_the_shipped_rules() {
        assert_eq!(
            stock_by_day(shelf(0, 4, 0.3), 15, true),
            [0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4, 4]
        );
    }

    #[test]
    fn a_shelf_that_python_restocks_moves_the_same_under_both_rules() {
        for (stock, target, rate) in [
            (0, 8, 0.8),
            (0, 15, 1.5),
            (3, 10, 1.0),
            (0, 4, 0.5),
            (30, 25, 2.5),
            (9, 4, 0.3),
            (7, 7, 0.3),
        ] {
            assert_eq!(
                stock_by_day(shelf(stock, target, rate), 20, true),
                stock_by_day(shelf(stock, target, rate), 20, false),
                "stock {stock}, target {target}, rate {rate}"
            );
        }
    }

    /// The six shelves the rule is for, in the real world: emptied, then
    /// ticked for twelve days under each set of rules with the same random
    /// draws. No other shelf in the game moves differently.
    #[test]
    fn only_the_six_slow_shelves_differ_in_the_world() {
        let world = crate::world::new_game("Ada", "merchant", 42, None).unwrap();
        let mut python = world.ports.clone();
        let mut shipped = world.ports.clone();
        let mut slow = Vec::new();
        for ports in [&mut python, &mut shipped] {
            for port in ports.iter_mut() {
                for slot in &mut port.market {
                    if slot.restock_rate * 1.5 <= 0.5 {
                        slot.stock_current = 0;
                    }
                }
            }
        }
        let mut python_rng = PyRandom::from_seed(42);
        let mut shipped_rng = PyRandom::from_seed(42);
        for day in 1..=12 {
            tick_markets(&mut python, 1, &mut python_rng, 0);
            tick_markets_ext(&mut shipped, 1, &mut shipped_rng, 0, Some(day));
        }
        for (before, after) in python.iter().zip(&shipped) {
            for (old, new) in before.market.iter().zip(&after.market) {
                if old.restock_rate * 1.5 <= 0.5 {
                    slow.push((
                        format!("{} {}", before.id, old.good_id),
                        old.stock_current,
                        new.stock_current,
                    ));
                    assert!(
                        new.stock_current >= old.stock_current,
                        "{} {}",
                        before.id,
                        old.good_id
                    );
                } else {
                    assert_eq!(
                        new.stock_current, old.stock_current,
                        "{} {} moved differently",
                        before.id, old.good_id
                    );
                }
            }
        }
        assert_eq!(slow.len(), 6, "{slow:?}");
        // Python leaves them empty unless a market event filled them. The
        // shipped rules bring at least five of the six back onto the shelf.
        let refilled = slow.iter().filter(|(_, _, stock)| *stock > 0).count();
        let python_empty = slow.iter().filter(|(_, stock, _)| *stock == 0).count();
        assert!(refilled >= 5, "{slow:?}");
        assert!(python_empty >= 3, "{slow:?}");
    }
}
