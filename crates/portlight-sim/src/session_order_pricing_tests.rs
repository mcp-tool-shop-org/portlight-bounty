//! Order pricing under the shipped rules: what must hold at every port, for
//! every good and every kind of captain.
//!
//! The Python-compatible rules are checked against Python by the parity
//! scripts. These are the rules the game runs with, and Python has no say in
//! them, so the checks here are properties and not goldens: an order costs the
//! same however it is split, a price never falls as the shelf empties, and no
//! amount of buying and selling at one dock makes money, however long the wait.

use super::*;

const SEED: i128 = 42;

/// What a later trade at this dock depends on: the captain's silver, the
/// slot, and the hold.
type TradeState = (
    i64,
    (i64, i64, i64, u64),
    Vec<(String, i64, i64, String, i64)>,
);

/// Every captain type the game ships. Their buying and selling terms differ,
/// and some of them sell for more than they buy at the same shelf level.
fn captain_types() -> Vec<String> {
    content::content()
        .captains
        .iter()
        .map(|captain| captain.id.clone())
        .collect()
}

/// A captain of `captain_type` docked at `port` with silver and hold enough
/// for any order.
fn docked_as(captain_type: &str, port: &str) -> Session {
    let mut session = Session::new("Ada", captain_type, SEED, Some(port)).unwrap();
    session.world.captain.silver = 10_000_000;
    session.world.captain.provisions = 10_000;
    session
        .world
        .captain
        .ship
        .as_mut()
        .expect("a ship")
        .cargo_capacity = 1_000_000;
    session
}

/// A merchant docked at `port`.
fn docked_at(port: &str) -> Session {
    docked_as("merchant", port)
}

fn port_ids() -> Vec<String> {
    Session::new("Ada", "merchant", SEED, None)
        .unwrap()
        .world
        .ports
        .iter()
        .map(|port| port.id.clone())
        .collect()
}

/// Goods on the shelf at the port the session is docked at, with their stock.
fn shelf(session: &Session) -> Vec<(String, i64)> {
    let port_id = current_port_id(&session.world).expect("docked").to_string();
    session
        .world
        .port(&port_id)
        .unwrap()
        .market
        .iter()
        .map(|slot| (slot.good_id.clone(), slot.stock_current))
        .collect()
}

/// The slot for `good` at the docked port, as the numbers a later trade reads.
fn slot_state(session: &Session, good: &str) -> (i64, i64, i64, u64) {
    let port_id = current_port_id(&session.world).expect("docked").to_string();
    let slot = session.world.port(&port_id).unwrap().slot(good).unwrap();
    (
        slot.stock_current,
        slot.buy_price,
        slot.sell_price,
        slot.flood_penalty.to_bits(),
    )
}

fn trade_state(session: &Session, good: &str) -> TradeState {
    let hold = session
        .world
        .captain
        .cargo
        .iter()
        .map(|item| {
            (
                item.good_id.clone(),
                item.quantity,
                item.cost_basis,
                item.acquired_port.clone(),
                item.acquired_day,
            )
        })
        .collect();
    (
        session.world.captain.silver,
        slot_state(session, good),
        hold,
    )
}

/// Whether the docked port will buy `good` from the captain.
fn can_sell_here(session: &Session, good: &str) -> bool {
    let port_id = current_port_id(&session.world).expect("docked").to_string();
    let port = session.world.port(&port_id).unwrap();
    !economy::is_contraband(good) || port.has_feature("black_market")
}

/// Put `qty` of `good` in the hold as cargo from another port, so the
/// same-port sell-back cap does not apply to it.
fn stow_imported(session: &mut Session, good: &str, qty: i64) {
    session.world.captain.cargo.push(crate::model::CargoItem {
        good_id: good.to_string(),
        quantity: qty,
        cost_basis: qty,
        acquired_port: "somewhere_else".to_string(),
        acquired_region: "Elsewhere".to_string(),
        acquired_day: -100,
    });
}

#[test]
fn a_buy_order_costs_the_same_however_it_is_split() {
    let mut checked = 0;
    for port in port_ids() {
        let base = docked_at(&port);
        for (good, stock) in shelf(&base) {
            if stock < 2 {
                continue;
            }
            let mut whole = base.clone();
            let one_order = whole.buy(&good, stock).unwrap().total_price;

            let mut singles = base.clone();
            let one_at_a_time: i64 = (0..stock)
                .map(|_| singles.buy(&good, 1).unwrap().total_price)
                .sum();

            let mut halves = base.clone();
            let first = stock / 2;
            let in_two = halves.buy(&good, first).unwrap().total_price
                + halves.buy(&good, stock - first).unwrap().total_price;

            assert_eq!(
                (one_at_a_time, in_two),
                (one_order, one_order),
                "{port}: {stock} {good} as single units and as two orders, against one order of {one_order}"
            );
            // The market and the hold end in the same place too, so the next
            // trade agrees.
            assert_eq!(
                trade_state(&singles, &good),
                trade_state(&whole, &good),
                "{port} {good}"
            );
            assert_eq!(
                trade_state(&halves, &good),
                trade_state(&whole, &good),
                "{port} {good}"
            );
            checked += 1;
        }
    }
    assert!(checked > 100, "only {checked} port goods were checked");
}

#[test]
fn a_sell_order_pays_the_same_however_it_is_split() {
    let mut checked = 0;
    for port in port_ids() {
        let base = docked_at(&port);
        for (good, stock) in shelf(&base) {
            if !can_sell_here(&base, &good) {
                continue;
            }
            let qty = stock.max(6);
            let mut whole = base.clone();
            stow_imported(&mut whole, &good, qty);
            let one_order = whole.sell(&good, qty).unwrap().receipt.total_price;

            let mut singles = base.clone();
            stow_imported(&mut singles, &good, qty);
            let one_at_a_time: i64 = (0..qty)
                .map(|_| singles.sell(&good, 1).unwrap().receipt.total_price)
                .sum();

            let mut halves = base.clone();
            stow_imported(&mut halves, &good, qty);
            let first = qty / 2;
            let in_two = halves.sell(&good, first).unwrap().receipt.total_price
                + halves.sell(&good, qty - first).unwrap().receipt.total_price;

            assert_eq!(
                (one_at_a_time, in_two),
                (one_order, one_order),
                "{port}: {qty} {good} as single units and as two orders, against one order of {one_order}"
            );
            assert_eq!(
                trade_state(&singles, &good),
                trade_state(&whole, &good),
                "{port} {good}"
            );
            assert_eq!(
                trade_state(&halves, &good),
                trade_state(&whole, &good),
                "{port} {good}"
            );
            checked += 1;
        }
    }
    assert!(checked > 100, "only {checked} port goods were checked");
}

/// Cargo bought at this dock sells back under the cost cap. The cap shares a
/// purchase's cost over its units, and the shares must not depend on how the
/// sale is split either: not the silver paid, and not the cost left on the
/// units still in the hold.
#[test]
fn selling_back_pays_the_same_however_it_is_split() {
    let mut checked = 0;
    for captain_type in ["merchant", "merchant_prince", "dockhand"] {
        for port in port_ids() {
            let base = docked_as(captain_type, &port);
            for (good, stock) in shelf(&base) {
                if stock < 3 || !can_sell_here(&base, &good) {
                    continue;
                }
                let mut bought = base.clone();
                // Two older units from another port come out of the hold
                // first, so the sale crosses from one lot into the next.
                stow_imported(&mut bought, &good, 2);
                bought.buy(&good, stock).unwrap();
                // Sell back all but one, so a cost is left in the hold to compare.
                let qty = stock + 1;
                let first = (qty / 2).max(1);

                let mut whole = bought.clone();
                let one_order = whole.sell(&good, qty).unwrap().receipt.total_price;

                let mut halves = bought.clone();
                let first_order = halves.sell(&good, first).unwrap().receipt.total_price;

                let mut singles = bought.clone();
                let mut one_at_a_time = 0;
                for sold in 1..=qty {
                    one_at_a_time += singles.sell(&good, 1).unwrap().receipt.total_price;
                    if sold == first {
                        assert_eq!(
                            (one_at_a_time, trade_state(&singles, &good)),
                            (first_order, trade_state(&halves, &good)),
                            "{captain_type} at {port}: the first {sold} of {qty} {good} sold back"
                        );
                    }
                }
                let in_two =
                    first_order + halves.sell(&good, qty - first).unwrap().receipt.total_price;

                assert_eq!(
                    (one_at_a_time, in_two),
                    (one_order, one_order),
                    "{captain_type} at {port}: {qty} {good} sold back as single units and as two orders, against one order of {one_order}"
                );
                assert_eq!(
                    trade_state(&singles, &good),
                    trade_state(&whole, &good),
                    "{captain_type} at {port} {good}"
                );
                assert_eq!(
                    trade_state(&halves, &good),
                    trade_state(&whole, &good),
                    "{captain_type} at {port} {good}"
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 300, "only {checked} cases were checked");
}

/// A sale that crosses from one lot into the next reports one slice for each
/// lot, carrying the cost that lot gave up. Contract delivery reads the
/// slices to see where each part of a sale came from.
#[test]
fn a_sale_reports_one_slice_for_each_lot_it_drew_on() {
    let mut session = docked_at("porto_novo");
    stow_imported(&mut session, "grain", 2);
    session.buy("grain", 6).unwrap();
    let cost_here = session.world.captain.cargo[1].cost_basis;
    let quoted = session.quote_sell("grain", 5).unwrap().0;
    let mods = pricing(&session.world);
    let world = &mut session.world;
    let port = world
        .ports
        .iter_mut()
        .find(|port| port.id == "porto_novo")
        .unwrap();
    let (receipt, slices) =
        economy::execute_sell_order(&mut world.captain, port, "grain", 5, 0, Some(&mods)).unwrap();

    assert_eq!(receipt.quantity, 5);
    let shape: Vec<(i64, &str)> = slices
        .iter()
        .map(|slice| (slice.quantity, slice.acquired_port.as_str()))
        .collect();
    assert_eq!(shape, [(2, "somewhere_else"), (3, "porto_novo")]);
    assert_eq!(slices[0].cost_basis, 2);
    // What the second slice gave up is what the hold no longer carries.
    let left = &world.captain.cargo;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].quantity, 3);
    assert_eq!(left[0].cost_basis + slices[1].cost_basis, cost_here);
    // The quote walked the same two lots, so it is what the sale paid.
    assert_eq!(receipt.total_price, quoted);
}

/// Less on the shelf never makes a good cheaper to buy, or worth less to sell.
#[test]
fn a_price_never_falls_as_the_shelf_empties() {
    let mut checked = 0;
    for captain_type in captain_types() {
        let session = docked_as(&captain_type, "porto_novo");
        let mods = pricing(&session.world);
        let catalog = content::content();
        for port in &session.world.ports {
            for slot in &port.market {
                let good = catalog.good(&slot.good_id).unwrap();
                let top = slot.stock_target.max(slot.stock_current) * 2 + 2;
                for stock in 0..top {
                    let scarcer =
                        economy::slot_buy_price(slot, good.base_price, Some(&mods), stock, true);
                    let fuller = economy::slot_buy_price(
                        slot,
                        good.base_price,
                        Some(&mods),
                        stock + 1,
                        true,
                    );
                    assert!(
                        scarcer >= fuller,
                        "{captain_type}, {} {}: buying at stock {stock} costs {scarcer}, at stock {} it costs {fuller}",
                        port.id,
                        slot.good_id,
                        stock + 1
                    );
                    let scarcer = economy::slot_sell_price(
                        slot,
                        good.base_price,
                        &good.category,
                        Some(&mods),
                        stock,
                        0.0,
                        true,
                    );
                    let fuller = economy::slot_sell_price(
                        slot,
                        good.base_price,
                        &good.category,
                        Some(&mods),
                        stock + 1,
                        0.0,
                        true,
                    );
                    assert!(
                        scarcer >= fuller,
                        "{captain_type}, {} {}: selling at stock {stock} pays {scarcer}, at stock {} it pays {fuller}",
                        port.id,
                        slot.good_id,
                        stock + 1
                    );
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 9000, "only {checked} prices were compared");
}

/// Buy and sell straight back, six times, without leaving the dock or letting
/// a day pass. No captain ends a round trip with more silver.
#[test]
fn a_same_day_round_trip_never_makes_money() {
    let mut checked = 0;
    for captain_type in captain_types() {
        for port in port_ids() {
            let base = docked_as(&captain_type, &port);
            for (good, stock) in shelf(&base) {
                if !can_sell_here(&base, &good) {
                    continue;
                }
                for qty in [1, 5, 12, stock] {
                    if qty < 1 || qty > stock {
                        continue;
                    }
                    let mut session = base.clone();
                    let start = session.world.captain.silver;
                    for trip in 1..=6 {
                        let before = session.world.captain.silver;
                        session.buy(&good, qty).unwrap();
                        session.sell(&good, qty).unwrap();
                        let after = session.world.captain.silver;
                        assert!(
                            after <= before,
                            "{captain_type} at {port}: round trip {trip} of {qty} {good} went from {before} to {after}"
                        );
                    }
                    assert!(session.world.captain.silver <= start);
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 3000, "only {checked} cases were checked");
}

/// How long the dock-waiting checks wait. The cap they test never lapses, so
/// this is only how far they look: well past the fortnight a shelf takes to
/// refill, and past Python's three days ten times over.
const LONGEST_WAIT: i64 = 30;

/// Buy at a port, wait at the dock, and sell back. Whatever was bought, and
/// whoever bought it, the sale never brings in more than the purchase cost,
/// on the day of the purchase or on any day of the month that follows.
///
/// `take` picks how much of each shelf is bought.
fn buy_wait_and_sell_back(take: fn(i64) -> i64) -> usize {
    let mut checked = 0;
    for captain_type in captain_types() {
        for port in port_ids() {
            let mut session = docked_as(&captain_type, &port);
            let mut bought = Vec::new();
            for (good, stock) in shelf(&session) {
                let qty = take(stock);
                if qty < 1 || !can_sell_here(&session, &good) {
                    continue;
                }
                let cost = session.buy(&good, qty).unwrap().total_price;
                bought.push((good, qty, cost));
            }
            let bought_on = session.world.captain.day;
            for days in 0..=LONGEST_WAIT {
                assert_eq!(
                    session.world.captain.day,
                    bought_on + days,
                    "{captain_type} at {port}: the wait did not pass a day"
                );
                let mut at_the_desk = session.clone();
                for (good, qty, cost) in &bought {
                    let proceeds = at_the_desk.sell(good, *qty).unwrap().receipt.total_price;
                    assert!(
                        proceeds <= *cost,
                        "{captain_type} at {port}: {qty} {good} bought for {cost} sold back for {proceeds} after {days} days"
                    );
                    checked += 1;
                }
                session.advance().unwrap();
            }
        }
    }
    checked
}

#[test]
fn buying_out_a_shelf_and_waiting_never_makes_money() {
    let checked = buy_wait_and_sell_back(|stock| stock);
    assert!(checked > 30_000, "only {checked} cases were checked");
}

#[test]
fn buying_part_of_a_shelf_and_waiting_never_makes_money() {
    let one_unit = buy_wait_and_sell_back(|stock| stock.min(1));
    let half = buy_wait_and_sell_back(|stock| stock / 2);
    assert!(
        one_unit > 30_000 && half > 30_000,
        "only {one_unit} and {half} cases were checked"
    );
}

/// The cap is on what was paid. Pelts hunted in port were not bought there,
/// so the port pays its shelf price for them, as it would for pelts from
/// anywhere else.
#[test]
fn pelts_hunted_in_port_sell_at_the_shelf_price() {
    let mut session = docked_at("porto_novo");
    session.world.captain.cargo.clear();
    let mut pelts = 0;
    for _ in 0..40 {
        session.hunt().unwrap();
        pelts = economy::cargo_quantity(&session.world.captain.cargo, "pelts");
        if pelts >= 2 {
            break;
        }
    }
    assert!(pelts >= 2, "forty hunts brought in {pelts} pelts");
    let lot = &session.world.captain.cargo[0];
    assert_eq!(
        (lot.cost_basis, lot.acquired_port.as_str()),
        (0, "porto_novo")
    );

    // What the same pelts fetch when they come from another port.
    let mut from_elsewhere = session.clone();
    from_elsewhere.world.captain.cargo.clear();
    let shelf_price = from_elsewhere.quote_sell("pelts", pelts).unwrap().0;
    assert!(shelf_price > 0);

    assert_eq!(session.quote_sell("pelts", pelts).unwrap().0, shelf_price);
    assert_eq!(
        session.sell("pelts", pelts).unwrap().receipt.total_price,
        shelf_price
    );
}

/// The price on the shelf is what one unit costs to buy and what one unit
/// from another port sells for: on the first day of a new game, after a
/// trade, and after a day at the dock.
#[test]
fn the_price_on_the_shelf_is_the_price_of_one_unit() {
    fn check(session: &Session, when: &str) -> usize {
        // An empty hold, so the sell quote is for cargo from somewhere else.
        let mut session = session.clone();
        session.world.captain.cargo.clear();
        let mut checked = 0;
        for (good, _) in shelf(&session) {
            let (_, buy, sell, _) = slot_state(&session, &good);
            assert_eq!(
                session.quote_buy(&good, 1).map(|quote| quote.0),
                Some(buy),
                "{when}: the shelf says {buy} for one {good}"
            );
            assert_eq!(
                session.quote_sell(&good, 1).map(|quote| quote.0),
                Some(sell),
                "{when}: the shelf offers {sell} for one {good}"
            );
            checked += 1;
        }
        checked
    }

    let mut checked = 0;
    for captain_type in captain_types() {
        for port in port_ids() {
            let mut session = docked_as(&captain_type, &port);
            checked += check(
                &session,
                &format!("{captain_type} at {port} on the first day"),
            );
            if let Some((good, _)) = shelf(&session).into_iter().find(|(_, stock)| *stock >= 2) {
                session.buy(&good, 1).unwrap();
                checked += check(
                    &session,
                    &format!("{captain_type} at {port} after buying one {good}"),
                );
            }
            session.advance().unwrap();
            checked += check(&session, &format!("{captain_type} at {port} a day later"));
        }
    }
    assert!(checked > 4000, "only {checked} shelf prices were checked");
}
