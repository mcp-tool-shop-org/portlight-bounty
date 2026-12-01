//! Type balance sweep: a deterministic Rust bot plays every starting
//! captain type with three strategies over a fixed seed set to day 60, and
//! reports day-60 net worth per type against the field median.
//!
//! Off by default (`#[ignore]`). Run it with:
//!
//! ```text
//! cargo test --release -p portlight-sim --test balance_bot -- --ignored
//! ```
//!
//! Output goes to `$PT_S0R_OUT` (default `target/pt-s0r`): `pt-s0r.csv` and
//! `pt-s0r-summary.md`. The committed copies live in `docs/playtest/balance/`.
//! The bot only calls public `Session` verbs; it never
//! edits game state directly. Every choice is a pure function of visible
//! state, ties broken by the lowest id; the only randomness is the session's
//! own seeded RNG.

use std::fmt::Write as _;
use std::path::PathBuf;

use portlight_sim::content;
use portlight_sim::economy;
use portlight_sim::model::VoyageStatus;
use portlight_sim::session::Session;
use portlight_sim::voyage::LaneSuitability;

/// Fixed seed set: 1001 to 1030 inclusive.
const SEEDS: [i128; 30] = [
    1001, 1002, 1003, 1004, 1005, 1006, 1007, 1008, 1009, 1010, 1011, 1012, 1013, 1014, 1015, 1016,
    1017, 1018, 1019, 1020, 1021, 1022, 1023, 1024, 1025, 1026, 1027, 1028, 1029, 1030,
];
const NAME: &str = "Balance";
const END_DAY: i64 = 60;
/// Silver an unarmed ship must hold to hunt: a quarter of a 4000 silver stake,
/// so a thin purse trades instead.
const HUNT_RESERVE: i64 = 1000;
/// A run is a bust when its final net worth is under this many silver.
const BUST_BELOW: i64 = 200;
/// Band for the gate: +/-15 percent of the field median.
const BAND_PCT: i64 = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Strategy {
    /// S1 cautious trader.
    Cautious,
    /// S2 contract runner.
    Contracts,
    /// S3 opportunist.
    Opportunist,
}

impl Strategy {
    const ALL: [Strategy; 3] = [
        Strategy::Cautious,
        Strategy::Contracts,
        Strategy::Opportunist,
    ];

    fn id(self) -> &'static str {
        match self {
            Strategy::Cautious => "s1_cautious",
            Strategy::Contracts => "s2_contracts",
            Strategy::Opportunist => "s3_opportunist",
        }
    }
}

/// Net worth in silver, integers only, split into its five parts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Worth {
    silver: i64,
    banked: i64,
    cargo: i64,
    ships: i64,
    debt: i64,
}

impl Worth {
    fn total(&self) -> i64 {
        self.silver + self.banked + self.cargo + self.ships - self.debt
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Run {
    captain_type: String,
    strategy: Strategy,
    seed: i128,
    net_worth: i64,
    duels_won: i64,
    days_at_sea: i64,
    contracts_completed: i64,
    bounties_claimed: i64,
    bounty_silver: i64,
    game_over: bool,
    worth: Worth,
}

fn ship_value(ship: &portlight_sim::model::Ship) -> i64 {
    // Same formula as a docked-ship sale (fleet.rs): trunc(price x 0.3 x hull / max(1, hull_max)).
    let price = content::content()
        .ship(&ship.template_id)
        .map(|def| def.price)
        .unwrap_or(0);
    let hull_max = ship.hull_max.max(1);
    (price as f64 * 0.3 * (ship.hull as f64 / hull_max as f64)).trunc() as i64
}

fn worth(session: &Session) -> Worth {
    let captain = &session.world().captain;
    let infra = session.infrastructure();
    // cost_basis is per stack (sales cut it in proportion to the quantity
    // taken), so it is summed once per lot, not multiplied by quantity.
    let cargo = captain.cargo.iter().map(|lot| lot.cost_basis).sum();
    let mut ships = captain.ship.as_ref().map(ship_value).unwrap_or(0);
    ships += captain
        .fleet
        .iter()
        .map(|f| ship_value(&f.ship))
        .sum::<i64>();
    let debt = infra
        .credit
        .as_ref()
        .map(|c| c.outstanding + c.interest_accrued)
        .unwrap_or(0);
    Worth {
        silver: captain.silver,
        banked: infra.banked_total(),
        cargo,
        ships,
        debt,
    }
}

fn docked_port(session: &Session) -> Option<String> {
    let world = session.world();
    (world.voyage.status != VoyageStatus::AtSea).then(|| world.voyage.destination_id.clone())
}

fn held(session: &Session) -> i64 {
    session
        .world()
        .captain
        .cargo
        .iter()
        .map(|c| c.quantity)
        .sum()
}

fn capacity(session: &Session) -> i64 {
    session
        .world()
        .captain
        .ship
        .as_ref()
        .map(|s| s.cargo_capacity)
        .unwrap_or(0)
}

/// Own strength as crew plus guns.
fn own_strength(session: &Session) -> i64 {
    session
        .world()
        .captain
        .ship
        .as_ref()
        .map(|s| s.crew + s.cannons)
        .unwrap_or(0)
}

fn slot<'a>(
    session: &'a Session,
    port: &str,
    good: &str,
) -> Option<&'a portlight_sim::model::MarketSlot> {
    session
        .world()
        .port(port)
        .and_then(|p| p.market.iter().find(|s| s.good_id == good))
}

/// Open lanes (not WARNING/BLOCKED) from the docked port, sorted by id.
fn open_lanes(session: &Session) -> Vec<portlight_sim::voyage::SailLane> {
    let mut lanes: Vec<_> = session
        .sail_lanes()
        .into_iter()
        .filter(|lane| lane.suitability == LaneSuitability::Ok)
        .collect();
    lanes.sort_by(|a, b| a.destination_id.cmp(&b.destination_id));
    lanes
}

/// What the next unit of `good` costs here after `taken` units of the same
/// order: the difference between two order quotes.
fn next_unit_cost(session: &Session, good: &str, taken: i64) -> Option<i64> {
    let upto = session.quote_buy(good, taken + 1)?.0;
    let before = if taken > 0 {
        session.quote_buy(good, taken)?.0
    } else {
        0
    };
    Some(upto - before)
}

/// What the port at `to` should pay for one more unit of `good` once `sold`
/// units of this cargo are on its shelf.
///
/// The game quotes a sale only at the dock, so this is the trader's estimate
/// from what the far shelf shows today: the price curve the port uses, scaled
/// to the price it posts. Each unit sold adds one to the stock and
/// 0.3 / target to the flood penalty. The shelf will have moved by the time
/// the ship arrives, so it is an estimate and nothing more.
fn far_unit_fetch(session: &Session, to: &str, good: &str, sold: i64) -> Option<i64> {
    let there = slot(session, to, good)?;
    let def = content::content().good(good)?;
    let target = there.stock_target.max(1) as f64;
    let on_curve = |units: i64| {
        let flood = (there.flood_penalty + units as f64 / target * 0.3).min(1.0);
        economy::slot_sell_price(
            there,
            def.base_price,
            &def.category,
            None,
            there.stock_current + units,
            flood,
            true,
        )
    };
    let shown = on_curve(0).max(1);
    Some(there.sell_price.saturating_mul(on_curve(sold)) / shown)
}

/// The cargo worth carrying from `here` to `to`: what it should clear, and
/// the orders that make it up.
///
/// An order is priced unit by unit at both ends, so the plan is built the
/// same way. It adds one unit at a time, always the unit with the widest gap
/// between what it costs here and what it should fetch there, until no unit
/// pays or the budget (60% of the purse) or the hold runs out. Ties go to the
/// lowest good id.
fn plan_cargo(session: &Session, here: &str, to: &str) -> (i64, Vec<(String, i64)>) {
    let Some(port) = session.world().port(here) else {
        return (0, Vec::new());
    };
    // A good an active contract wants is bought for that contract, not on
    // spec: the trader would not sell it again.
    let keep = reserved(session);
    let mut goods: Vec<(String, i64)> = port
        .market
        .iter()
        .filter(|s| s.buy_price > 0 && s.stock_current > 0)
        .filter(|s| !keep.contains(&s.good_id))
        .filter(|s| slot(session, to, &s.good_id).is_some())
        .map(|s| (s.good_id.clone(), s.stock_current))
        .collect();
    goods.sort();
    let mut taken = vec![0i64; goods.len()];
    let mut budget = session.world().captain.silver * 6 / 10;
    let mut space = (capacity(session) - held(session)).max(0);
    let mut profit = 0;
    while space > 0 {
        // (margin, index into goods, cost) of the best unit still on offer.
        let mut best: Option<(i64, usize, i64)> = None;
        for (index, (good, stock)) in goods.iter().enumerate() {
            if taken[index] >= *stock {
                continue;
            }
            let (Some(cost), Some(fetch)) = (
                next_unit_cost(session, good, taken[index]),
                far_unit_fetch(session, to, good, taken[index]),
            ) else {
                continue;
            };
            let margin = fetch - cost;
            if margin > 0 && cost <= budget && best.is_none_or(|(m, _, _)| margin > m) {
                best = Some((margin, index, cost));
            }
        }
        let Some((margin, index, cost)) = best else {
            break;
        };
        taken[index] += 1;
        budget -= cost;
        space -= 1;
        profit += margin;
    }
    let orders = goods
        .into_iter()
        .zip(taken)
        .filter(|(_, units)| *units > 0)
        .map(|((good, _), units)| (good, units))
        .collect();
    (profit, orders)
}

/// Best trade from `here`: (expected profit, destination), the open lane
/// whose planned cargo should clear the most. Ties go to the lowest id.
fn best_trade(session: &Session, here: &str) -> Option<(i64, String)> {
    let mut best: Option<(i64, String)> = None;
    for lane in open_lanes(session) {
        let (profit, _) = plan_cargo(session, here, &lane.destination_id);
        if best.as_ref().is_none_or(|(p, _)| profit > *p) {
            best = Some((profit, lane.destination_id.clone()));
        }
    }
    best
}

/// Deliver: at a contract's destination, sell the held contract good (the
/// sale settles the contract), whatever the margin.
fn deliver_contracts(session: &mut Session, here: &str, stats: &mut Stats) {
    let mut goods: Vec<String> = session
        .board()
        .active
        .iter()
        .filter(|a| a.destination_port_id == here)
        .map(|a| a.good_id.clone())
        .collect();
    goods.sort();
    goods.dedup();
    for good in goods {
        let qty: i64 = session
            .world()
            .captain
            .cargo
            .iter()
            .filter(|c| c.good_id == good)
            .map(|c| c.quantity)
            .sum();
        if qty > 0 {
            if let Ok(sale) = session.sell(&good, qty) {
                stats.contracts += count_completed(&sale.contracts);
            }
        }
    }
}

/// Goods reserved for active contracts are not sold for margin.
fn reserved(session: &Session) -> Vec<String> {
    session
        .board()
        .active
        .iter()
        .map(|a| a.good_id.clone())
        .collect()
}

/// Sell each good while the next unit fetches more than a unit of it cost.
///
/// A sale is priced unit by unit, and each unit sold lowers the price of the
/// next. The dock's own quote says what the next unit fetches. Units that
/// would go for less than their average cost stay in the hold for another
/// port.
fn sell_winners(session: &mut Session, here: &str, stats: &mut Stats) {
    let keep = reserved(session);
    // good -> (units held, what they cost), over every lot of that good.
    let mut lots: std::collections::BTreeMap<String, (i64, i64)> = Default::default();
    for lot in &session.world().captain.cargo {
        let entry = lots.entry(lot.good_id.clone()).or_default();
        entry.0 += lot.quantity;
        entry.1 += lot.cost_basis;
    }
    for (good, (qty, basis)) in lots {
        if qty <= 0 || keep.contains(&good) || slot(session, here, &good).is_none() {
            continue;
        }
        let mut units = 0;
        let mut so_far = 0;
        while units < qty {
            let Some((upto, _)) = session.quote_sell(&good, units + 1) else {
                break;
            };
            // The next unit against the average cost of a unit, in whole silver.
            if (upto - so_far).saturating_mul(qty) <= basis {
                break;
            }
            so_far = upto;
            units += 1;
        }
        if units > 0 {
            if let Ok(sale) = session.sell(&good, units) {
                stats.contracts += count_completed(&sale.contracts);
            }
        }
    }
}

fn count_completed(outcomes: &[portlight_sim::model::ContractOutcome]) -> i64 {
    outcomes
        .iter()
        .filter(|o| o.outcome_type.starts_with("completed"))
        .count() as i64
}

/// Stores for the leg to `dest`, bought here if the ship is short. False when
/// the purse cannot cover them: a ship that sails short of stores loses crew
/// on the way.
fn stocked_for(session: &mut Session, dest: &str) -> bool {
    let need = session
        .sail_lanes()
        .into_iter()
        .find(|l| l.destination_id == dest)
        .map(|l| l.provisions_needed)
        .unwrap_or(5);
    let have = session.world().captain.provisions;
    have >= need || session.provision(need - have).is_ok()
}

/// Hire up to the crew the ship needs to sail, when the purse allows. A ship
/// under its minimum crew cannot leave port.
fn ensure_crew(session: &mut Session) {
    let Some(ship) = session.world().captain.ship.as_ref() else {
        return;
    };
    let need = content::content()
        .ship(&ship.template_id)
        .map(|def| def.crew_min)
        .unwrap_or(0);
    let short = need - ship.crew;
    if short > 0 {
        let _ = session.hire_crew(short, "");
    }
}

fn prepare_and_sail(session: &mut Session, dest: &str) -> bool {
    ensure_crew(session);
    stocked_for(session, dest) && session.depart(dest).is_ok()
}

/// Sell whatever the hold can spare for what the dock offers. For a captain
/// who cannot pay to leave: cargo held back for a better price is worth less
/// than a ship that can sail.
fn sell_spare_cargo(session: &mut Session, here: &str, stats: &mut Stats) -> bool {
    let keep = reserved(session);
    let mut lots: std::collections::BTreeMap<String, i64> = Default::default();
    for lot in &session.world().captain.cargo {
        *lots.entry(lot.good_id.clone()).or_default() += lot.quantity;
    }
    let mut sold = false;
    for (good, qty) in lots {
        if qty <= 0 || keep.contains(&good) || slot(session, here, &good).is_none() {
            continue;
        }
        if session
            .quote_sell(&good, qty)
            .is_none_or(|(total, _)| total <= 0)
        {
            continue;
        }
        if let Ok(sale) = session.sell(&good, qty) {
            stats.contracts += count_completed(&sale.contracts);
            sold = true;
        }
    }
    sold
}

fn maybe_repair(session: &mut Session) {
    let low = session
        .world()
        .captain
        .ship
        .as_ref()
        .is_some_and(|s| s.hull * 10 < s.hull_max * 7);
    if low {
        let _ = session.repair(None);
    }
}

#[derive(Default)]
struct Stats {
    days_at_sea: i64,
    contracts: i64,
}

/// Next hop toward `target` over all routes (BFS by distance, ties by id),
/// restricted to open lanes for the first hop.
fn next_hop(session: &Session, here: &str, target: &str) -> Option<(String, i64)> {
    let world = session.world();
    let mut ids: Vec<String> = world.ports.iter().map(|p| p.id.clone()).collect();
    ids.sort();
    let idx = |id: &str| ids.iter().position(|x| x == id);
    let n = ids.len();
    let (src, dst) = (idx(here)?, idx(target)?);
    let mut dist = vec![i64::MAX; n];
    let mut prev = vec![usize::MAX; n];
    let mut done = vec![false; n];
    dist[dst] = 0;
    // Dijkstra from the target, so prev points one hop closer to it.
    for _ in 0..n {
        let mut u = usize::MAX;
        for i in 0..n {
            if !done[i] && dist[i] != i64::MAX && (u == usize::MAX || dist[i] < dist[u]) {
                u = i;
            }
        }
        if u == usize::MAX {
            break;
        }
        done[u] = true;
        for route in &world.routes {
            let (a, b) = (idx(&route.port_a), idx(&route.port_b));
            let (Some(a), Some(b)) = (a, b) else { continue };
            let v = if a == u {
                b
            } else if b == u {
                a
            } else {
                continue;
            };
            let d = dist[u] + route.distance;
            if d < dist[v] {
                dist[v] = d;
                prev[v] = u;
            }
        }
    }
    if dist[src] == i64::MAX || src == dst {
        return None;
    }
    let hop = ids[prev[src]].clone();
    open_lanes(session)
        .iter()
        .any(|l| l.destination_id == hop)
        .then_some((hop, dist[src]))
}

/// Silver to keep back when a contract's cargo is bought: the port fee, and
/// the provisions the first leg still needs, at this port's listed prices. A
/// captain who spends the last coin on cargo cannot leave the dock.
fn leaving_reserve(session: &Session, here: &str, hop: &str) -> i64 {
    let Some(port) = session.world().port(here) else {
        return 0;
    };
    let need = session
        .sail_lanes()
        .into_iter()
        .find(|lane| lane.destination_id == hop)
        .map(|lane| lane.provisions_needed)
        .unwrap_or(5);
    let short = (need - session.world().captain.provisions).max(0);
    port.port_fee
        .saturating_add(short.saturating_mul(port.provision_cost.max(1)))
}

/// What a contract's lot should fetch when it is sold at the destination, by
/// the same estimate the cargo plan uses. The sale is the delivery.
fn lot_fetch(session: &Session, to: &str, good: &str, qty: i64) -> i64 {
    (0..qty)
        .map(|sold| far_unit_fetch(session, to, good, sold).unwrap_or(0))
        .sum()
}

/// Units in the hold that count toward a contract for `destination`: its
/// good, bought anywhere but the destination itself.
fn carried_for(session: &Session, good: &str, destination: &str) -> i64 {
    session
        .world()
        .captain
        .cargo
        .iter()
        .filter(|lot| lot.good_id == good && lot.acquired_port != destination)
        .map(|lot| lot.quantity)
        .sum()
}

/// Spare units bought with a contract's lot. One rough day at sea spoils up
/// to three units, and a lot that arrives short does not settle.
const SPARE_UNITS: i64 = 3;

/// S2: buy what an active contract is still short of, when this port sells
/// it, the purse can still pay to leave, and the reward covers the cost.
fn top_up_contracts(session: &mut Session, here: &str) {
    let mut active = session.board().active.clone();
    active.sort_by(|a, b| a.offer_id.cmp(&b.offer_id));
    for contract in active {
        if contract.destination_port_id == here {
            continue;
        }
        let remaining = contract.required_quantity - contract.delivered_quantity;
        let short =
            remaining - carried_for(session, &contract.good_id, &contract.destination_port_id);
        let space = (capacity(session) - held(session)).max(0);
        if short <= 0 || short > space {
            continue;
        }
        let Some(stock) = slot(session, here, &contract.good_id).map(|s| s.stock_current) else {
            continue;
        };
        let Some((hop, _)) = next_hop(session, here, &contract.destination_port_id) else {
            continue;
        };
        let Some((cost, _)) = session.quote_buy(&contract.good_id, short) else {
            continue;
        };
        let reserve = leaving_reserve(session, here, &hop);
        if stock < short
            || cost.saturating_add(reserve) > session.world().captain.silver
            || cost >= contract.reward_silver + contract.bonus_reward
        {
            continue;
        }
        let _ = session.buy(&contract.good_id, short);
    }
}

/// S2: where to sail for a contract.
///
/// The destination of the first active contract whose whole remaining lot is
/// in the hold. Failing that, a lot that is short is made up: the nearest
/// port, other than the contract's destination and this one, whose shelf has
/// the units missing. Ties go to the lowest id.
fn contract_target(session: &Session, here: &str) -> Option<String> {
    let mut active = session.board().active.clone();
    active.sort_by(|a, b| a.offer_id.cmp(&b.offer_id));
    let short_of = |contract: &portlight_sim::model::ActiveContract| {
        contract.required_quantity
            - contract.delivered_quantity
            - carried_for(session, &contract.good_id, &contract.destination_port_id)
    };
    if let Some(whole) = active.iter().find(|contract| short_of(contract) <= 0) {
        return Some(whole.destination_port_id.clone());
    }
    let mut ports: Vec<&str> = session
        .world()
        .ports
        .iter()
        .map(|port| port.id.as_str())
        .collect();
    ports.sort_unstable();
    for contract in &active {
        let short = short_of(contract);
        let mut nearest: Option<(i64, &str)> = None;
        for port in &ports {
            if *port == here || *port == contract.destination_port_id {
                continue;
            }
            let stocked =
                slot(session, port, &contract.good_id).is_some_and(|s| s.stock_current >= short);
            if !stocked {
                continue;
            }
            let Some((_, distance)) = next_hop(session, here, port) else {
                continue;
            };
            if nearest.is_none_or(|(best, _)| distance < best) {
                nearest = Some((distance, port));
            }
        }
        if let Some((_, port)) = nearest {
            return Some(port.to_string());
        }
    }
    None
}

/// S2: take the offer that pays best per travel day, counting the whole lot:
/// the reward and what the cargo should fetch, less what the cargo costs
/// here. An offer whose lot costs more than it brings back is left on the
/// board, and so is one that would leave too little silver to sail.
fn take_contract(session: &mut Session, here: &str) {
    if session.board().active.len() >= 2 {
        return;
    }
    let offers = session.available_contracts();
    let speed = session
        .world()
        .captain
        .ship
        .as_ref()
        .map(|s| s.speed)
        .unwrap_or(5.0)
        .max(0.1);
    let day = session.world().day;
    let space = (capacity(session) - held(session)).max(0);
    let silver = session.world().captain.silver;
    let mut best: Option<(i64, String)> = None;
    let mut sorted = offers.clone();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    for offer in &sorted {
        let Some((hop, total)) = next_hop(session, here, &offer.destination_port_id) else {
            continue;
        };
        let days = ((total as f64) / speed).ceil().max(1.0) as i64;
        if offer.deadline_day < day + days || offer.quantity > space {
            continue;
        }
        let Some(s) = slot(session, here, &offer.good_id) else {
            continue;
        };
        let Some((order_cost, _)) = session.quote_buy(&offer.good_id, offer.quantity) else {
            continue;
        };
        let reserve = leaving_reserve(session, here, &hop);
        if s.stock_current < offer.quantity || order_cost.saturating_add(reserve) > silver {
            continue;
        }
        let fetch = lot_fetch(
            session,
            &offer.destination_port_id,
            &offer.good_id,
            offer.quantity,
        );
        let gain = offer.reward_silver + offer.bonus_reward + fetch - order_cost;
        if gain <= 0 {
            continue;
        }
        let per_day = gain / days;
        if best.as_ref().is_none_or(|(b, _)| per_day > *b) {
            best = Some((per_day, offer.id.clone()));
        }
    }
    if let Some((_, id)) = best {
        if let Ok(active) = session.accept_contract(&id) {
            let qty = active.required_quantity - active.delivered_quantity;
            let have: i64 = session
                .world()
                .captain
                .cargo
                .iter()
                .filter(|c| {
                    c.good_id == active.good_id && c.acquired_port != active.destination_port_id
                })
                .map(|c| c.quantity)
                .sum();
            if qty > have {
                // The lot, and spares if the shelf and the purse stretch to them.
                let short = qty - have;
                let stock = slot(session, here, &active.good_id)
                    .map(|s| s.stock_current)
                    .unwrap_or(0);
                let space = (capacity(session) - held(session)).max(0);
                let reserve = next_hop(session, here, &active.destination_port_id)
                    .map(|(hop, _)| leaving_reserve(session, here, &hop))
                    .unwrap_or(0);
                let purse = session.world().captain.silver;
                let mut units = (short + SPARE_UNITS).min(stock).min(space);
                while units > short
                    && session
                        .quote_buy(&active.good_id, units)
                        .is_none_or(|(cost, _)| cost.saturating_add(reserve) > purse)
                {
                    units -= 1;
                }
                let _ = session.buy(&active.good_id, units.max(short));
            }
        }
    }
}

/// S3: the bounty to hunt now: the held one (retried while unclaimed), else
/// accept the weakest target whose strength is at most the board's median
/// pirate strength (ties by id). The caller already required hull >= 70%.
fn try_bounty(session: &mut Session) -> Option<String> {
    let captain = &session.world().captain;
    if let Some(held) = captain
        .active_bounties
        .iter()
        .find(|id| !captain.claimed_bounties.contains(id))
    {
        return Some(held.clone());
    }
    // Take only a target no stronger than the board's median pirate, on
    // the content strength scale (the caller already required hull >= 70%).
    let mut board = session.bounty_board();
    let strength = |id: &str| content::content().pirate(id).map(|p| p.strength);
    let mut all: Vec<i64> = board
        .iter()
        .filter_map(|t| strength(&t.captain_id))
        .collect();
    if all.is_empty() {
        return None;
    }
    all.sort();
    let cap = all[(all.len() - 1) / 2];
    board.retain(|t| strength(&t.captain_id).is_some_and(|s| s <= cap));
    board.sort_by_key(|t| {
        (
            content::content().pirate(&t.captain_id).map(|p| p.strength),
            t.captain_id.clone(),
        )
    });
    let target = board.into_iter().next()?;
    session.accept_bounty(&target.captain_id).ok()?;
    Some(target.captain_id)
}

const CORE: [&str; 3] = ["thrust", "slash", "parry"];

/// Opponent stance weights for the core moves, by personality, as the
/// sim's opponent picks them (combat.rs), with the balanced counter bump.
fn opponent_weights(personality: &str, my_last: Option<&str>) -> [f64; 3] {
    let mut w = match personality {
        "aggressive" => [0.40, 0.30, 0.10],
        "defensive" => [0.15, 0.15, 0.35],
        "wild" => [0.20, 0.20, 0.15],
        _ => [0.25, 0.25, 0.20],
    };
    if personality != "aggressive" && personality != "defensive" && personality != "wild" {
        match my_last {
            Some("thrust") => w[2] += 0.25,
            Some("slash") => w[0] += 0.25,
            Some("parry") => w[1] += 0.25,
            _ => {}
        }
    }
    w
}

/// The core stance with the best expected outcome (+1 win, -1 loss)
/// against those weights; ties go to the earlier stance in CORE.
fn best_stance(personality: &str, my_last: Option<&str>) -> &'static str {
    let w = opponent_weights(personality, my_last);
    // thrust beats slash, slash beats parry, parry beats thrust.
    let score = |i: usize| -> f64 {
        let beaten = (i + 1) % 3;
        let beats_me = (i + 2) % 3;
        w[beaten] - w[beats_me]
    };
    let mut best = 0;
    for i in 1..3 {
        if score(i) > score(best) {
            best = i;
        }
    }
    CORE[best]
}

/// Drive one encounter to its end. `fight` picks fight over flee.
fn run_encounter(session: &mut Session, start_phase: &str, captain_id: Option<&str>, fight: bool) {
    let mut phase = start_phase.to_string();
    let personality = captain_id
        .and_then(|id| content::content().pirate(id))
        .map(|p| p.personality.clone())
        .unwrap_or_default();
    let mut last: Option<&'static str> = None;
    for _ in 0..300 {
        let step = match phase.as_str() {
            "approach" => session.encounter_choice_with(
                if fight { "fight" } else { "flee" },
                captain_id,
                None,
            ),
            "naval" => session.naval_round(if fight { "broadside" } else { "flee" }),
            "boarding" => session.resolve_boarding(),
            "duel" => {
                let pick = best_stance(&personality, last);
                let mut result = session.fight(pick);
                last = Some(pick);
                for alt in CORE {
                    if result.is_ok() {
                        break;
                    }
                    result = session.fight(alt);
                    last = Some(alt);
                }
                result
            }
            _ => break,
        };
        match step {
            Ok(step) => {
                if step.phase.is_empty() || step.phase == "resolved" || step.escaped {
                    if step.player_won || step.enemy_sunk {
                        let _ = session.take_all();
                    }
                    break;
                }
                phase = step.phase;
            }
            Err(_) => break,
        }
    }
    // A won fight waits for the prize call; without a win this is refused.
    if fight {
        let _ = session.take_all();
    }
    if session.world().pending_duel.is_some() {
        let _ = session.resolve_pending_duel();
    }
}

fn fight_choice(session: &Session, strategy: Strategy, enemy: i64) -> bool {
    strategy == Strategy::Opportunist && own_strength(session) * 10 >= enemy * 12
}

fn play(captain_type: &str, strategy: Strategy, seed: i128) -> Run {
    let mut session = Session::new(NAME, captain_type, seed, None).expect("new session");
    let mut stats = Stats::default();
    let mut game_over = false;
    let mut guard = 0;
    // S3 hunts at most 6 times per run, so a hard target cannot eat the run.
    let mut hunted = 0;
    let mut bounty_silver = 0;
    while session.world().day < END_DAY && guard < 2000 {
        guard += 1;
        if session.world().captain.ship.is_none() {
            game_over = true;
            break;
        }
        // A route duel or a held encounter is settled before anything else.
        if let Some(duel) = session.world().pending_duel.clone() {
            let fight = fight_choice(&session, strategy, duel.strength);
            run_encounter(&mut session, "approach", Some(&duel.captain_id), fight);
            if session.world().pending_duel.is_some() {
                game_over = true;
                break;
            }
            continue;
        }
        if let Some(here) = docked_port(&session) {
            maybe_repair(&mut session);
            deliver_contracts(&mut session, &here, &mut stats);
            sell_winners(&mut session, &here, &mut stats);
            let healthy = session
                .world()
                .captain
                .ship
                .as_ref()
                .is_some_and(|ship| ship.hull * 10 >= ship.hull_max * 7);
            // Hunt guard: hunt only with cannons aboard, or while silver is at
            // least HUNT_RESERVE (a 25% reserve against a 4000 stake), so
            // sloop types trade instead of busting.
            let armed = session
                .world()
                .captain
                .ship
                .as_ref()
                .is_some_and(|ship| ship.cannons > 0);
            let reserve = session.world().captain.silver >= HUNT_RESERVE;
            if strategy == Strategy::Opportunist && healthy && (armed || reserve) && hunted < 6 {
                if let Some(target) = try_bounty(&mut session) {
                    hunted += 1;
                    if let Ok(state) = session.hunt_bounty(&target) {
                        // Hull was >= 70% and the target's strength is at most
                        // the board's median (accept rule), so the hunt is
                        // fought, not fled.
                        run_encounter(&mut session, &state.phase, Some(&target), true);
                        if let Ok(paid) = session.claim_bounty(&target) {
                            bounty_silver += paid;
                        }
                    }
                    continue;
                }
            }
            let mut dest = None;
            if strategy == Strategy::Contracts {
                top_up_contracts(&mut session, &here);
                take_contract(&mut session, &here);
                if let Some(target) = contract_target(&session, &here) {
                    dest = next_hop(&session, &here, &target).map(|(hop, _)| hop);
                }
            }
            if dest.is_none() {
                match best_trade(&session, &here) {
                    Some((profit, to)) if profit > 0 => {
                        // Stores come out of the purse first, so the cargo is
                        // planned again before it is bought. A ship that
                        // cannot stock for the leg buys no cargo for it.
                        if stocked_for(&mut session, &to) {
                            for (good, units) in plan_cargo(&session, &here, &to).1 {
                                let _ = session.buy(&good, units);
                            }
                        }
                        dest = Some(to);
                    }
                    _ => {
                        dest = open_lanes(&session)
                            .into_iter()
                            .min_by(|a, b| {
                                a.distance
                                    .cmp(&b.distance)
                                    .then(a.destination_id.cmp(&b.destination_id))
                            })
                            .map(|l| l.destination_id);
                    }
                }
            }
            if let Some(dest) = dest {
                if prepare_and_sail(&mut session, &dest) {
                    continue;
                }
                // Short of silver for crew, stores or the port fee: sell
                // what the hold can spare and try once more.
                if sell_spare_cargo(&mut session, &here, &mut stats)
                    && prepare_and_sail(&mut session, &dest)
                {
                    continue;
                }
            }
            // Could not sail: earn a day's pay on the docks. If the port has
            // no work either, wait the day out.
            let before = session.world().day;
            if session.work().is_err() && session.advance().is_err() {
                game_over = session.world().captain.ship.is_none();
                break;
            }
            if session.world().day == before {
                game_over = session.world().captain.ship.is_none();
                break;
            }
            continue;
        }
        // At sea: one day, then the sea-captain agency as the game asks it.
        let before = session.world().day;
        stats.days_at_sea += 1;
        match session.advance() {
            Ok(turn) => {
                for outcome in &turn.contracts {
                    if outcome.outcome_type.starts_with("completed") {
                        stats.contracts += 1;
                    }
                }
            }
            Err(_) => {
                game_over = session.world().captain.ship.is_none();
                break;
            }
        }
        if session.world().day != before && session.world().voyage.status == VoyageStatus::AtSea {
            let (encounter, _ambush, _notes) = session.tick_sea_captain_agency();
            if let Some(state) = encounter {
                let fight = fight_choice(&session, strategy, state.enemy_strength);
                run_encounter(&mut session, &state.phase, None, fight);
            }
        }
    }
    let w = worth(&session);
    let captain = &session.world().captain;
    Run {
        captain_type: captain_type.to_string(),
        strategy,
        seed,
        net_worth: w.total().max(0),
        duels_won: captain.duels_won,
        days_at_sea: stats.days_at_sea,
        contracts_completed: stats.contracts,
        bounties_claimed: captain.claimed_bounties.len() as i64,
        bounty_silver,
        game_over: game_over || captain.ship.is_none(),
        worth: w,
    }
}

fn types() -> Vec<String> {
    Session::starting_captains()
        .into_iter()
        .map(|c| c.id)
        .collect()
}

fn sweep(seeds: &[i128]) -> Vec<Run> {
    let mut runs = Vec::new();
    for t in types() {
        for strategy in Strategy::ALL {
            for &seed in seeds {
                runs.push(play(&t, strategy, seed));
            }
        }
    }
    runs
}

/// Integer median (mean of the two middle values, rounded down, when even).
fn median(mut v: Vec<i64>) -> i64 {
    if v.is_empty() {
        return 0;
    }
    v.sort();
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]).div_euclid(2)
    }
}

fn csv(runs: &[Run]) -> String {
    let mut out = String::from(
        "type,strategy,seed,net_worth,duels_won,days_at_sea,contracts_completed,bounties_claimed,bounty_silver,game_over,bust,silver,banked,cargo,ships,debt\n",
    );
    for r in runs {
        let _ = writeln!(
            out,
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            r.captain_type,
            r.strategy.id(),
            r.seed,
            r.net_worth,
            r.duels_won,
            r.days_at_sea,
            r.contracts_completed,
            r.bounties_claimed,
            r.bounty_silver,
            if r.game_over { "y" } else { "n" },
            if r.net_worth < BUST_BELOW { "y" } else { "n" },
            r.worth.silver,
            r.worth.banked,
            r.worth.cargo,
            r.worth.ships,
            r.worth.debt
        );
    }
    out
}

fn pct(value: i64, base: i64) -> String {
    if base == 0 {
        return "n/a".into();
    }
    let tenths = (value - base) * 1000 / base;
    format!("{:+}.{}%", tenths / 10, (tenths % 10).abs())
}

fn summary(runs: &[Run], seeds: &[i128]) -> String {
    let types = types();
    let mut scores = Vec::new();
    let mut per_strategy: Vec<Vec<i64>> = Vec::new();
    let mut winners: Vec<String> = Vec::new();
    for t in &types {
        let mut best_of = Vec::new();
        let mut wins = [0usize; 3];
        for &seed in seeds {
            let mut best = (i64::MIN, 0usize);
            for (i, s) in Strategy::ALL.iter().enumerate() {
                let nw = runs
                    .iter()
                    .find(|r| &r.captain_type == t && r.strategy == *s && r.seed == seed)
                    .map(|r| r.net_worth)
                    .unwrap_or(0);
                if nw > best.0 {
                    best = (nw, i);
                }
            }
            best_of.push(best.0);
            wins[best.1] += 1;
        }
        scores.push(median(best_of));
        let top = (0..3)
            .max_by(|a, b| wins[*a].cmp(&wins[*b]).then(b.cmp(a)))
            .unwrap();
        winners.push(Strategy::ALL[top].id().to_string());
        per_strategy.push(
            Strategy::ALL
                .iter()
                .map(|s| {
                    median(
                        runs.iter()
                            .filter(|r| &r.captain_type == t && r.strategy == *s)
                            .map(|r| r.net_worth)
                            .collect(),
                    )
                })
                .collect(),
        );
    }
    let field = median(scores.clone());
    let mut md = String::new();
    let _ = writeln!(md, "# Type balance sweep (day 60)\n");
    let _ = writeln!(
        md,
        "Seeds {}..{} ({} seeds), captain \"{NAME}\", 9 types x 3 strategies. Score = median over seeds of the best of the 3 strategies. Gate: within +/-{BAND_PCT}% of the field median.\n",
        seeds.first().unwrap(),
        seeds.last().unwrap(),
        seeds.len()
    );
    let _ = writeln!(md, "Field median: **{field}**\n");
    let _ = writeln!(
        md,
        "| Type | Score | vs field | Gate | Winning strategy | Spread |"
    );
    let _ = writeln!(md, "|---|---:|---:|---|---|---:|");
    for (i, t) in types.iter().enumerate() {
        let s = scores[i];
        let pass = field > 0 && (s - field).abs() * 100 <= field * BAND_PCT;
        let ps = &per_strategy[i];
        let spread = ps.iter().max().unwrap() - ps.iter().min().unwrap();
        let _ = writeln!(
            md,
            "| {t} | {s} | {} | {} | {} | {} |",
            pct(s, field),
            if pass { "PASS" } else { "FLAG" },
            winners[i],
            if field > 0 {
                format!("{}%", spread * 100 / field)
            } else {
                "n/a".into()
            }
        );
    }
    let _ = writeln!(md, "\n## Per-strategy medians\n");
    let _ = writeln!(md, "| Type | s1_cautious | s2_contracts | s3_opportunist |");
    let _ = writeln!(md, "|---|---:|---:|---:|");
    for (i, t) in types.iter().enumerate() {
        let ps = &per_strategy[i];
        let _ = writeln!(md, "| {t} | {} | {} | {} |", ps[0], ps[1], ps[2]);
    }
    let rate = |s: Strategy, f: fn(&Run) -> bool| {
        let all: Vec<_> = runs.iter().filter(|r| r.strategy == s).collect();
        (all.iter().filter(|r| f(r)).count(), all.len())
    };
    let (c, cn) = rate(Strategy::Contracts, |r| r.contracts_completed > 0);
    let (b, bn) = rate(Strategy::Opportunist, |r| r.bounties_claimed > 0);
    let _ = writeln!(md, "\n## Completion rates\n");
    let _ = writeln!(
        md,
        "- s2_contracts: a contract completed on {c}/{cn} runs (gate: at least 98%)."
    );
    let _ = writeln!(
        md,
        "- s3_opportunist: a bounty claimed on {b}/{bn} runs (reported, not gated). The opportunist hunts only if armed or holding at least {HUNT_RESERVE} silver."
    );
    // The hunter's bounty edge, read from the s3 runs: claim seeds, and the
    // bounty silver paid per run against the privateer's.
    let _ = writeln!(md, "\n## Bounty edge (s3_opportunist)\n");
    let _ = writeln!(
        md,
        "| Type | Claim seeds | Claims | Bounty silver | Silver per run | vs privateer |"
    );
    let _ = writeln!(md, "|---|---:|---:|---:|---:|---:|");
    let edge = |t: &str| {
        let all: Vec<_> = runs
            .iter()
            .filter(|r| r.strategy == Strategy::Opportunist && r.captain_type == t)
            .collect();
        let seeds = all.iter().filter(|r| r.bounties_claimed > 0).count();
        let claims: i64 = all.iter().map(|r| r.bounties_claimed).sum();
        let silver: i64 = all.iter().map(|r| r.bounty_silver).sum();
        (seeds, all.len(), claims, silver)
    };
    let (_, _, _, privateer_silver) = edge("privateer");
    for t in types.iter() {
        let (seeds, n, claims, silver) = edge(t);
        let per_run = if n > 0 { silver / n as i64 } else { 0 };
        let ratio = if privateer_silver > 0 {
            format!("{:.2}x", silver as f64 / privateer_silver as f64)
        } else {
            "n/a".into()
        };
        let _ = writeln!(
            md,
            "| {t} | {seeds}/{n} | {claims} | {silver} | {per_run} | {ratio} |"
        );
    }
    let _ = writeln!(md, "\n## Game over by strategy\n");
    let _ = writeln!(
        md,
        "| Strategy | Game over | Busts (net worth < {BUST_BELOW}) | Runs | Broken bot (>20%) |"
    );
    let _ = writeln!(md, "|---|---:|---:|---:|---|");
    for s in Strategy::ALL {
        let all: Vec<_> = runs.iter().filter(|r| r.strategy == s).collect();
        let over = all.iter().filter(|r| r.game_over).count();
        let busts = all.iter().filter(|r| r.net_worth < BUST_BELOW).count();
        let _ = writeln!(
            md,
            "| {} | {over} | {busts} | {} | {} |",
            s.id(),
            all.len(),
            if over * 5 > all.len() { "yes" } else { "no" }
        );
    }
    md
}

fn out_dir() -> PathBuf {
    std::env::var_os("PT_S0R_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/pt-s0r"))
}

#[test]
#[ignore = "balance sweep; run with --ignored in its own CI step"]
fn balance_sweep_day_60() {
    let runs = sweep(&SEEDS);
    assert_eq!(runs.len(), 9 * 3 * SEEDS.len());
    // Gate: S2 completes a contract on at least 98% of its runs.
    let s2: Vec<_> = runs
        .iter()
        .filter(|r| r.strategy == Strategy::Contracts)
        .collect();
    let done = s2.iter().filter(|r| r.contracts_completed > 0).count();
    assert!(
        done * 100 >= s2.len() * 98,
        "contracts completed on {done}/{} S2 runs (< 98%)",
        s2.len()
    );
    let dir = out_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("pt-s0r.csv"), csv(&runs)).unwrap();
    let md = summary(&runs, &SEEDS);
    std::fs::write(dir.join("pt-s0r-summary.md"), &md).unwrap();
    println!("{md}");
}

#[test]
#[ignore = "balance sweep determinism; run with --ignored"]
fn balance_sweep_is_deterministic() {
    let seeds = &SEEDS[..3];
    assert_eq!(csv(&sweep(seeds)), csv(&sweep(seeds)));
}
