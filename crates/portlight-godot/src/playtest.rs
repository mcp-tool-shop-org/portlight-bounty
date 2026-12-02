//! Choice ids for the playtest bridge.
//!
//! A button's `playtest_id` meta and [`parse_playtest_id`] are the same
//! strings, so a `choose` applies the action the button would have called.
//!
//! Six tip rows are named by the harness and must stay spelled this way:
//! `chart.hire`, `chart.day_report.close`, `pier.hunt.open`, `pier.hunt.close`,
//! `pier.crew.open`, `pier.crew.close`. Every other id is a local scheme.
//! The choice-id contract file was not on disk or in the handoff PR, so these
//! strings are not a recovered contract. Do not treat them as locked.
//!
//! [`PortlightPlaytestLens`] adds the contract strip, the Contracts board
//! cards, and the Contracts active rows to an observation. It reads the
//! drawn nodes, the same way the offered choices are read, so it reports
//! what a player can see and never touches the session.

use godot::classes::{Button, Container, Control, Label};
use godot::prelude::*;

use crate::contracts_screen::{SECTION_ACTIVE, SECTION_BOARD, SECTION_RECENT};
use crate::game::{Action, ShipyardArm, Stance};
use crate::harbour_screen::HarbourIntent;
use crate::hunt_screen::HuntAction;
use crate::logic::PointPool;

pub(crate) enum PlaytestCommand {
    Action(Action),
    Hunt(HuntAction),
}

pub(crate) fn action_playtest_id(action: &Action) -> String {
    match action {
        Action::NewGame => "chart.new_game".into(),
        Action::SaveGame => "chart.save".into(),
        Action::OpenCaptains => "newgame.captains".into(),
        Action::OpenCustom => "newgame.custom".into(),
        Action::OpenLoad => "newgame.load".into(),
        Action::NewgameBack => "newgame.back".into(),
        Action::RollSeed => "newgame.roll_seed".into(),
        Action::ConfirmNewgame => "newgame.confirm".into(),
        Action::CancelNewgame => "newgame.cancel".into(),
        Action::StartCaptain(id) => format!("newgame.start.{id}"),
        Action::BeginCustom => "newgame.begin_custom".into(),
        Action::AdjustPoints(pool, delta) => {
            format!("newgame.points.{}.{}", pool_slug(*pool), delta)
        }
        Action::CycleRegion(delta) => format!("newgame.cycle.region.{delta}"),
        Action::CyclePort(delta) => format!("newgame.cycle.port.{delta}"),
        Action::CycleBloc(delta) => format!("newgame.cycle.bloc.{delta}"),
        Action::CycleFaction(delta) => format!("newgame.cycle.faction.{delta}"),
        Action::CycleMentor(delta) => format!("newgame.cycle.mentor.{delta}"),
        Action::LoadSlot(slot) => format!("newgame.load.{slot}"),
        Action::SaveSlot(slot) => format!("newgame.save.{slot}"),
        Action::NextDay => "chart.next_day".into(),
        Action::Work => "chart.work".into(),
        Action::OpenHunt => "pier.hunt.open".into(),
        Action::ToggleMarket => "chart.market".into(),
        Action::CycleTradeQty => "chart.market.qty".into(),
        Action::HireSailor => "chart.hire".into(),
        Action::Provision => "chart.provisions".into(),
        Action::OpenCrew => "pier.crew.open".into(),
        Action::CloseCrew => "pier.crew.close".into(),
        Action::CrewHire { role, count } => format!("crew.hire.{role}.{count}"),
        Action::CrewFire { role, count } => format!("crew.fire.{role}.{count}"),
        Action::CrewProvision(count) => format!("crew.provision.{count}"),
        Action::CrewTrain(role) => format!("crew.train.{role}"),
        Action::CrewEquipStyle(id) => format!("crew.equip.{id}"),
        Action::CrewSkill(id) => format!("crew.skill.{id}"),
        Action::CrewRecruit(id) => format!("crew.recruit.{id}"),
        Action::CrewDismiss(id) => format!("crew.dismiss.{id}"),
        Action::CrewBuyGear(id) => format!("crew.gear.{id}"),
        Action::CrewMaintainGear(id) => format!("crew.maintain.{id}"),
        Action::CrewUpgradeGear(id) => format!("crew.upgrade.{id}"),
        Action::CrewConfirm => "crew.confirm".into(),
        Action::CrewCancel => "crew.cancel".into(),
        Action::Stance(stance) => format!("encounter.stance.{}", stance.as_str()),
        Action::ClearStances => "encounter.clear_stances".into(),
        Action::Duel => "encounter.duel".into(),
        Action::AutoResolve => "encounter.auto_resolve".into(),
        Action::PayOffDuel => "encounter.pay_off".into(),
        Action::Sail(dest) => format!("chart.sail.{dest}"),
        Action::Buy(good) => format!("chart.buy.{good}"),
        Action::Sell(good) => format!("chart.sell.{good}"),
        Action::EncounterChoice(id) => format!("encounter.choice.{id}"),
        Action::Naval(id) => format!("encounter.naval.{id}"),
        Action::Board => "encounter.board".into(),
        Action::Combat(id) => format!("encounter.combat.{id}"),
        Action::Spare => "encounter.spare".into(),
        Action::Capture => "encounter.capture".into(),
        Action::TakeAll => "encounter.take_all".into(),
        Action::CaptureCrew(count) => format!("encounter.capture_crew.{count}"),
        Action::LeaveEncounter => "encounter.leave".into(),
        Action::OpenContracts => "chart.contracts.open".into(),
        Action::CloseContracts => "chart.contracts.close".into(),
        Action::RefreshContracts => "contracts.refresh".into(),
        Action::AcceptContract(id) => format!("contracts.accept.{id}"),
        Action::CompleteContract(id) => format!("contracts.complete.{id}"),
        Action::ArmAbandon(id) => format!("contracts.abandon.{id}"),
        Action::ConfirmAbandon => "contracts.abandon.confirm".into(),
        Action::CancelAbandon => "contracts.abandon.cancel".into(),
        Action::OpenShipyard => "chart.shipyard.open".into(),
        Action::CloseShipyard => "chart.shipyard.close".into(),
        Action::ShipyardRepair => "shipyard.repair".into(),
        Action::ShipyardRename => "shipyard.rename".into(),
        Action::ShipyardArm(arm) => shipyard_arm_id(arm),
        Action::ShipyardConfirm => "shipyard.confirm".into(),
        Action::ShipyardCancel => "shipyard.cancel".into(),
        Action::OpenJournal => "chart.journal.open".into(),
        Action::CloseJournal => "chart.journal.close".into(),
        Action::CloseDayReport => "chart.day_report.close".into(),
        Action::CloseRecap => "recap.close".into(),
        Action::DepartureSail => "chart.departure.sail".into(),
        Action::DepartureStay => "chart.departure.stay".into(),
        Action::ToggleBeat(id) => format!("journal.beat.{id}"),
        Action::OpenHarbour => "chart.harbour.open".into(),
        Action::CloseHarbour => "chart.harbour.close".into(),
        Action::HarbourPrepare(intent) => format!("harbour.prepare.{}", harbour_intent_id(intent)),
        Action::HarbourConfirm => "harbour.confirm".into(),
        Action::HarbourCancel => "harbour.cancel".into(),
        Action::HarbourDeposit(id) => format!("harbour.deposit.{id}"),
        Action::HarbourWithdraw(id) => format!("harbour.withdraw.{id}"),
        Action::HarbourRepayField => "harbour.repay.field".into(),
        Action::HarbourRepayAll => "harbour.repay.all".into(),
        Action::HarbourDraw => "harbour.draw".into(),
        Action::HarbourEmergency => "harbour.emergency".into(),
        Action::HarbourBankDeposit => "harbour.bank.deposit".into(),
        Action::HarbourBankWithdraw => "harbour.bank.withdraw".into(),
        Action::HarbourBankLetter(port) => format!("harbour.bank.letter.{port}"),
    }
}

pub(crate) fn hunt_playtest_id(action: &HuntAction) -> String {
    match action {
        HuntAction::Forage => "pier.hunt.forage".into(),
        HuntAction::RefreshBoard => "pier.hunt.refresh".into(),
        HuntAction::Accept(id) => format!("pier.hunt.accept.{id}"),
        HuntAction::AskHunt(id) => format!("pier.hunt.ask.{id}"),
        HuntAction::AskClaim(id) => format!("pier.hunt.claim.{id}"),
        HuntAction::Confirm => "pier.hunt.confirm".into(),
        HuntAction::Cancel => "pier.hunt.cancel".into(),
        HuntAction::Close => "pier.hunt.close".into(),
    }
}

pub(crate) fn parse_playtest_id(id: &str) -> Option<PlaytestCommand> {
    if let Some(action) = hunt_from_id(id) {
        return Some(PlaytestCommand::Hunt(action));
    }
    action_from_id(id).map(PlaytestCommand::Action)
}

fn hunt_from_id(id: &str) -> Option<HuntAction> {
    Some(match id {
        "pier.hunt.forage" => HuntAction::Forage,
        "pier.hunt.refresh" => HuntAction::RefreshBoard,
        "pier.hunt.confirm" => HuntAction::Confirm,
        "pier.hunt.cancel" => HuntAction::Cancel,
        "pier.hunt.close" => HuntAction::Close,
        _ => {
            if let Some(rest) = id.strip_prefix("pier.hunt.accept.") {
                return Some(HuntAction::Accept(rest.to_string()));
            }
            if let Some(rest) = id.strip_prefix("pier.hunt.ask.") {
                return Some(HuntAction::AskHunt(rest.to_string()));
            }
            if let Some(rest) = id.strip_prefix("pier.hunt.claim.") {
                return Some(HuntAction::AskClaim(rest.to_string()));
            }
            return None;
        }
    })
}

fn action_from_id(id: &str) -> Option<Action> {
    if let Some(action) = static_action(id) {
        return Some(action);
    }
    if let Some(rest) = id.strip_prefix("newgame.start.") {
        return Some(Action::StartCaptain(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("newgame.load.") {
        return Some(Action::LoadSlot(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("newgame.save.") {
        return Some(Action::SaveSlot(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("newgame.points.") {
        let (pool, delta) = rest.rsplit_once('.')?;
        return Some(Action::AdjustPoints(pool_from(pool)?, delta.parse().ok()?));
    }
    if let Some(rest) = id.strip_prefix("newgame.cycle.") {
        let (which, delta) = rest.rsplit_once('.')?;
        let delta = delta.parse().ok()?;
        return Some(match which {
            "region" => Action::CycleRegion(delta),
            "port" => Action::CyclePort(delta),
            "bloc" => Action::CycleBloc(delta),
            "faction" => Action::CycleFaction(delta),
            "mentor" => Action::CycleMentor(delta),
            _ => return None,
        });
    }
    if let Some(rest) = id.strip_prefix("crew.hire.") {
        let (role, count) = rest.rsplit_once('.')?;
        return Some(Action::CrewHire {
            role: role.to_string(),
            count: count.parse().ok()?,
        });
    }
    if let Some(rest) = id.strip_prefix("crew.fire.") {
        let (role, count) = rest.rsplit_once('.')?;
        return Some(Action::CrewFire {
            role: role.to_string(),
            count: count.parse().ok()?,
        });
    }
    if let Some(rest) = id.strip_prefix("crew.provision.") {
        return Some(Action::CrewProvision(rest.parse().ok()?));
    }
    if let Some(rest) = id.strip_prefix("crew.train.") {
        return Some(Action::CrewTrain(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("crew.equip.") {
        return Some(Action::CrewEquipStyle(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("crew.skill.") {
        return Some(Action::CrewSkill(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("crew.recruit.") {
        return Some(Action::CrewRecruit(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("crew.dismiss.") {
        return Some(Action::CrewDismiss(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("crew.gear.") {
        return Some(Action::CrewBuyGear(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("crew.maintain.") {
        return Some(Action::CrewMaintainGear(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("crew.upgrade.") {
        return Some(Action::CrewUpgradeGear(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("encounter.stance.") {
        return Some(Action::Stance(stance_from(rest)?));
    }
    if let Some(rest) = id.strip_prefix("chart.sail.") {
        return Some(Action::Sail(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("chart.buy.") {
        return Some(Action::Buy(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("chart.sell.") {
        return Some(Action::Sell(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("encounter.choice.") {
        return Some(Action::EncounterChoice(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("encounter.naval.") {
        return Some(Action::Naval(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("encounter.combat.") {
        return Some(Action::Combat(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("encounter.capture_crew.") {
        return Some(Action::CaptureCrew(rest.parse().ok()?));
    }
    if let Some(rest) = id.strip_prefix("contracts.accept.") {
        return Some(Action::AcceptContract(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("contracts.complete.") {
        return Some(Action::CompleteContract(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("contracts.abandon.") {
        if rest == "confirm" {
            return Some(Action::ConfirmAbandon);
        }
        if rest == "cancel" {
            return Some(Action::CancelAbandon);
        }
        return Some(Action::ArmAbandon(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("shipyard.arm.") {
        return Some(Action::ShipyardArm(shipyard_arm_from(rest)?));
    }
    if let Some(rest) = id.strip_prefix("journal.beat.") {
        return Some(Action::ToggleBeat(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("harbour.prepare.") {
        return Some(Action::HarbourPrepare(harbour_intent_from(rest)?));
    }
    if let Some(rest) = id.strip_prefix("harbour.deposit.") {
        return Some(Action::HarbourDeposit(rest.to_string()));
    }
    if let Some(rest) = id.strip_prefix("harbour.withdraw.") {
        return Some(Action::HarbourWithdraw(rest.to_string()));
    }
    None
}

fn static_action(id: &str) -> Option<Action> {
    Some(match id {
        "chart.new_game" => Action::NewGame,
        "chart.save" => Action::SaveGame,
        "newgame.captains" => Action::OpenCaptains,
        "newgame.custom" => Action::OpenCustom,
        "newgame.load" => Action::OpenLoad,
        "newgame.back" => Action::NewgameBack,
        "newgame.roll_seed" => Action::RollSeed,
        "newgame.confirm" => Action::ConfirmNewgame,
        "newgame.cancel" => Action::CancelNewgame,
        "newgame.begin_custom" => Action::BeginCustom,
        "chart.next_day" => Action::NextDay,
        "chart.work" => Action::Work,
        "pier.hunt.open" => Action::OpenHunt,
        "chart.market" => Action::ToggleMarket,
        "chart.market.qty" => Action::CycleTradeQty,
        "chart.hire" => Action::HireSailor,
        "chart.provisions" => Action::Provision,
        "pier.crew.open" => Action::OpenCrew,
        "pier.crew.close" => Action::CloseCrew,
        "crew.confirm" => Action::CrewConfirm,
        "crew.cancel" => Action::CrewCancel,
        "encounter.clear_stances" => Action::ClearStances,
        "encounter.duel" => Action::Duel,
        "encounter.auto_resolve" => Action::AutoResolve,
        "encounter.pay_off" => Action::PayOffDuel,
        "encounter.board" => Action::Board,
        "encounter.spare" => Action::Spare,
        "encounter.capture" => Action::Capture,
        "encounter.take_all" => Action::TakeAll,
        "encounter.leave" => Action::LeaveEncounter,
        "chart.contracts.open" => Action::OpenContracts,
        // The chart strip opens the desk; it has its own id so a seat can
        // tell a strip press from the Contracts button.
        "chart.contract_strip" => Action::OpenContracts,
        "chart.contracts.close" => Action::CloseContracts,
        "contracts.refresh" => Action::RefreshContracts,
        "chart.shipyard.open" => Action::OpenShipyard,
        "chart.shipyard.close" => Action::CloseShipyard,
        "shipyard.repair" => Action::ShipyardRepair,
        "shipyard.rename" => Action::ShipyardRename,
        "shipyard.confirm" => Action::ShipyardConfirm,
        "shipyard.cancel" => Action::ShipyardCancel,
        "chart.journal.open" => Action::OpenJournal,
        "chart.journal.close" => Action::CloseJournal,
        "chart.day_report.close" => Action::CloseDayReport,
        "recap.close" => Action::CloseRecap,
        "chart.departure.sail" => Action::DepartureSail,
        "chart.departure.stay" => Action::DepartureStay,
        "chart.harbour.open" => Action::OpenHarbour,
        "chart.harbour.close" => Action::CloseHarbour,
        "harbour.confirm" => Action::HarbourConfirm,
        "harbour.cancel" => Action::HarbourCancel,
        "harbour.repay.field" => Action::HarbourRepayField,
        "harbour.repay.all" => Action::HarbourRepayAll,
        "harbour.draw" => Action::HarbourDraw,
        "harbour.emergency" => Action::HarbourEmergency,
        "harbour.bank.deposit" => Action::HarbourBankDeposit,
        "harbour.bank.withdraw" => Action::HarbourBankWithdraw,
        other => match other.strip_prefix("harbour.bank.letter.") {
            Some(port) if !port.is_empty() => Action::HarbourBankLetter(port.to_string()),
            _ => return None,
        },
    })
}

fn pool_slug(pool: PointPool) -> &'static str {
    match pool {
        PointPool::Trade => "trade",
        PointPool::Sailing => "sailing",
        PointPool::Shadow => "shadow",
        PointPool::Reputation => "reputation",
    }
}

fn pool_from(slug: &str) -> Option<PointPool> {
    Some(match slug {
        "trade" => PointPool::Trade,
        "sailing" => PointPool::Sailing,
        "shadow" => PointPool::Shadow,
        "reputation" => PointPool::Reputation,
        _ => return None,
    })
}

fn stance_from(slug: &str) -> Option<Stance> {
    Some(match slug {
        "thrust" => Stance::Thrust,
        "slash" => Stance::Slash,
        "parry" => Stance::Parry,
        _ => return None,
    })
}

fn shipyard_arm_id(arm: &ShipyardArm) -> String {
    match arm {
        ShipyardArm::Buy(id) => format!("shipyard.arm.buy.{id}"),
        ShipyardArm::Install(id) => format!("shipyard.arm.install.{id}"),
        ShipyardArm::Sell(id) => format!("shipyard.arm.sell.{id}"),
        ShipyardArm::Dock => "shipyard.arm.dock".into(),
        ShipyardArm::Board(id) => format!("shipyard.arm.board.{id}"),
    }
}

fn shipyard_arm_from(rest: &str) -> Option<ShipyardArm> {
    if rest == "dock" {
        return Some(ShipyardArm::Dock);
    }
    if let Some(id) = rest.strip_prefix("buy.") {
        return Some(ShipyardArm::Buy(id.to_string()));
    }
    if let Some(id) = rest.strip_prefix("install.") {
        return Some(ShipyardArm::Install(id.to_string()));
    }
    if let Some(id) = rest.strip_prefix("sell.") {
        return Some(ShipyardArm::Sell(id.to_string()));
    }
    if let Some(id) = rest.strip_prefix("board.") {
        return Some(ShipyardArm::Board(id.to_string()));
    }
    None
}

fn harbour_intent_id(intent: &HarbourIntent) -> String {
    match intent {
        HarbourIntent::LeaseWarehouse(id) => format!("warehouse.{id}"),
        HarbourIntent::OpenBroker { region, tier } => format!("broker.{region}.{tier}"),
        HarbourIntent::BuyLicense(id) => format!("license.{id}"),
        HarbourIntent::OpenCredit(id) => format!("credit.{id}"),
        HarbourIntent::Draw { tier, amount } => format!("draw.{tier}.{amount}"),
        HarbourIntent::Emergency(amount) => format!("emergency.{amount}"),
        HarbourIntent::BuyInsurance {
            policy_id,
            target_id,
            origin,
            destination,
        } => insurance_id(policy_id, target_id, origin, destination),
        HarbourIntent::BankDeposit(amount) => format!("bank.deposit.{amount}"),
        HarbourIntent::BankWithdraw(amount) => format!("bank.withdraw.{amount}"),
        HarbourIntent::BankLetter { source, amount } => format!("bank.letter.{source}.{amount}"),
    }
}

fn harbour_intent_from(rest: &str) -> Option<HarbourIntent> {
    if let Some(id) = rest.strip_prefix("warehouse.") {
        return Some(HarbourIntent::LeaseWarehouse(id.to_string()));
    }
    if let Some(id) = rest.strip_prefix("license.") {
        return Some(HarbourIntent::BuyLicense(id.to_string()));
    }
    if let Some(id) = rest.strip_prefix("credit.") {
        return Some(HarbourIntent::OpenCredit(id.to_string()));
    }
    if let Some(rest) = rest.strip_prefix("broker.") {
        let (region, tier) = rest.split_once('.')?;
        return Some(HarbourIntent::OpenBroker {
            region: region.to_string(),
            tier: tier.to_string(),
        });
    }
    if let Some(rest) = rest.strip_prefix("draw.") {
        let (tier, amount) = rest.rsplit_once('.')?;
        return Some(HarbourIntent::Draw {
            tier: tier.to_string(),
            amount: amount.parse().ok()?,
        });
    }
    if let Some(amount) = rest.strip_prefix("emergency.") {
        return Some(HarbourIntent::Emergency(amount.parse().ok()?));
    }
    if let Some(rest) = rest.strip_prefix("insurance.") {
        return insurance_from(rest);
    }
    if let Some(amount) = rest.strip_prefix("bank.deposit.") {
        return Some(HarbourIntent::BankDeposit(amount.parse().ok()?));
    }
    if let Some(amount) = rest.strip_prefix("bank.withdraw.") {
        return Some(HarbourIntent::BankWithdraw(amount.parse().ok()?));
    }
    if let Some(rest) = rest.strip_prefix("bank.letter.") {
        let (source, amount) = rest.rsplit_once('.')?;
        return Some(HarbourIntent::BankLetter {
            source: source.to_string(),
            amount: amount.parse().ok()?,
        });
    }
    None
}

/// F12: `insurance.{policy}` when unscoped, `insurance.{policy}.{target}`
/// for a contract guarantee, `insurance.{policy}.{origin}.{destination}` for
/// a voyage. Any other mix keeps the full four-segment form so it parses
/// back the same way.
fn insurance_id(policy: &str, target: &str, origin: &str, destination: &str) -> String {
    match (target.is_empty(), origin.is_empty(), destination.is_empty()) {
        (true, true, true) => format!("insurance.{policy}"),
        (false, true, true) => format!("insurance.{policy}.{target}"),
        (true, false, false) => format!("insurance.{policy}.{origin}.{destination}"),
        _ => format!("insurance.{policy}.{target}.{origin}.{destination}"),
    }
}

/// Reads the short forms above and, for one release, the old form with
/// empty trailing segments (`insurance.hull_basic...`).
fn insurance_from(rest: &str) -> Option<HarbourIntent> {
    let parts: Vec<&str> = rest.split('.').collect();
    let (policy, target, origin, destination) = match parts.as_slice() {
        [policy] => (*policy, "", "", ""),
        [policy, target] => (*policy, *target, "", ""),
        [policy, origin, destination] => (*policy, "", *origin, *destination),
        [policy, target, origin, destination] => (*policy, *target, *origin, *destination),
        _ => return None,
    };
    if policy.is_empty() {
        return None;
    }
    Some(HarbourIntent::BuyInsurance {
        policy_id: policy.to_string(),
        target_id: target.to_string(),
        origin: origin.to_string(),
        destination: destination.to_string(),
    })
}

/// F10: an overlay that takes the whole offer while it is open. Departure
/// check and Day's report are not here: they are non-blocking overlays (the
/// chart stays usable under them), so on their own they never narrow what is
/// offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlockingOverlay {
    Encounter,
    Hunt,
    Crew,
    Contracts,
    Shipyard,
    Harbour,
    Journal,
    Newgame,
}

/// The input-blocking screens in draw order, top first. The game adds their
/// roots in the reverse of this order (so the first here is drawn on top),
/// and its smoke checks that. Ranking and drawing therefore agree: the screen
/// the bridge offers is the one the player sees on top.
pub(crate) const BLOCKING_DRAW_ORDER: [BlockingOverlay; 8] = [
    BlockingOverlay::Encounter,
    BlockingOverlay::Hunt,
    BlockingOverlay::Crew,
    BlockingOverlay::Harbour,
    BlockingOverlay::Journal,
    BlockingOverlay::Shipyard,
    BlockingOverlay::Contracts,
    BlockingOverlay::Newgame,
];

/// The overlay whose actions are the only ones offered: the first open one
/// in [`BLOCKING_DRAW_ORDER`] (the one drawn on top). `None` offers
/// everything drawn.
pub(crate) fn blocking_overlay(open: &[(BlockingOverlay, bool)]) -> Option<BlockingOverlay> {
    BLOCKING_DRAW_ORDER
        .into_iter()
        .find(|overlay| open.iter().any(|(kind, shown)| kind == overlay && *shown))
}

/// A layer the bridge can offer from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OfferLayer {
    /// The Departure check panel (non-blocking, drawn above everything).
    Departure,
    /// The Day's report card (non-blocking, drawn above the desks and the
    /// encounter).
    DayReport,
    /// The contract recap card: modal over the chart and every desk, drawn
    /// just under the Day's report.
    Recap,
    /// An input-blocking screen.
    Blocking(BlockingOverlay),
}

/// Where the offered choices come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OfferScope {
    /// Every drawn, enabled, stamped button: the chart plus any
    /// non-blocking overlay over it (F10-1, F10-4).
    Everything,
    /// Only this layer's own buttons (F10-2, F10-3).
    Only(OfferLayer),
}

/// The F10 layer rules for what the bridge offers:
/// - F10-1: the top screen's own actions are always offered.
/// - F10-2: an input-blocking screen hides the chart behind it.
/// - F10-3: one layer at a time. A non-blocking overlay over a blocking
///   screen (the Day's report over an encounter) is the only layer offered.
/// - F10-4: with nothing blocking, Departure and the Day's report keep the
///   chart offered. A chart press counts as Stay / close first
///   ([`implicit_dismiss`]), so it never confirms the Departure check's lane;
///   a Sail to another lane runs that lane's own check.
///
/// Draw order (top first): the Day's report, the contract recap card, then
/// Departure and the blocking screens. The card is modal: only the Day's
/// report ranks above it.
pub(crate) fn offer_scope(
    blocking: Option<BlockingOverlay>,
    day_report: bool,
    departure: bool,
    recap: bool,
) -> OfferScope {
    // The recap card is modal everywhere: only the Day's report ranks above it.
    if recap && !day_report {
        return OfferScope::Only(OfferLayer::Recap);
    }
    let Some(blocking) = blocking else {
        return OfferScope::Everything;
    };
    if departure {
        OfferScope::Only(OfferLayer::Departure)
    } else if day_report {
        OfferScope::Only(OfferLayer::DayReport)
    } else {
        OfferScope::Only(OfferLayer::Blocking(blocking))
    }
}

/// What a press dismisses first under a non-blocking overlay (F10-4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImplicitDismiss {
    /// Departure check: any other press is Stay in port. `perform` does it.
    StayInPort,
    /// Day's report over the chart: a chart press closes the card first.
    CloseDayReport,
}

/// The dismiss a chosen id implies. `own_departure` / `own_day_report`: the
/// id is one of that overlay's own buttons.
pub(crate) fn implicit_dismiss(
    departure_open: bool,
    day_report_open: bool,
    own_departure: bool,
    own_day_report: bool,
) -> Option<ImplicitDismiss> {
    if departure_open && !own_departure {
        Some(ImplicitDismiss::StayInPort)
    } else if day_report_open && !own_day_report && !own_departure {
        Some(ImplicitDismiss::CloseDayReport)
    } else {
        None
    }
}

/// `state.recap`: the recap drawn now (the combat block on the Outcome
/// card, or the contract card), else null. `rows` are the drawn rows in
/// order without the headings; the boarding rule note is a `note`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecapKey {
    pub kind: &'static str,
    pub result: &'static str,
    pub headline: String,
    pub rows: Vec<(&'static str, String)>,
}

pub(crate) fn recap_key(recap: Option<&crate::recap::Recap>) -> Option<RecapKey> {
    let recap = recap?;
    Some(RecapKey {
        kind: match recap.kind {
            crate::recap::RecapKind::Combat => "combat",
            crate::recap::RecapKind::Contract => "contract",
        },
        result: recap.result.id(),
        headline: recap.headline.clone(),
        rows: recap
            .rows
            .iter()
            .filter(|row| row.section != crate::recap::RecapSection::Heading)
            .map(|row| (row.section.bridge_name(), row.text.clone()))
            .collect(),
    })
}

impl RecapKey {
    pub(crate) fn to_dictionary(&self) -> VarDictionary {
        let mut rows = VarArray::new();
        for (section, text) in &self.rows {
            rows.push(&vdict! { "section" => *section, "text" => text.as_str() });
        }
        let mut dict = vdict! {
            "kind" => self.kind,
            "result" => self.result,
            "headline" => self.headline.as_str(),
        };
        dict.set("rows", &rows);
        dict
    }
}

/// F14: the offered label for a lane's Sail button. The drawn text stays
/// `Sail`; the id stays `chart.sail.<port_id>`.
pub(crate) fn sail_offer_label(port_name: &str) -> String {
    format!("Sail - {port_name}")
}

const STRIP_ROOT: &str = "ContractStrip";
const STRIP_ROW: &str = "ContractStripRow";
const CONTRACTS_ROOT: &str = "ContractsScreen";
const CONTRACT_LIST: &str = "ContractList";
/// The strip draws a `|` label between segments. It is not a segment.
const STRIP_SEPARATOR: &str = "|";
const DAY_REPORT_ROOT: &str = "DayReportScreen";
const DAY_REPORT_COLUMN: &str = "DayReportColumn";
const DAY_REPORT_TITLE: &str = "DayReportTitle";
const DAY_REPORT_BODY: &str = "DayReportBody";
const DAY_REPORT_FOOTER: &str = "DayReportFooter";
/// `apply_document` names each drawn section box `Section{id}`.
const DAY_REPORT_SECTION_PREFIX: &str = "Section";
const JOURNAL_ROOT: &str = "JournalScreen";
const JOURNAL_TITLE: &str = "JournalTitle";
const JOURNAL_NOTICE: &str = "JournalNotice";
/// The Journal names its section boxes `Section{Name}` too.
const JOURNAL_BODY: &str = "JournalBody";

/// One contract block on the Contracts screen, read from its labels and
/// its offered buttons.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ContractRow {
    /// Offer id, taken from the row's accept, complete, or abandon id.
    pub id: String,
    pub title: String,
    pub detail: String,
    pub meta: String,
    /// Playtest ids of the row's visible, enabled buttons, in draw order.
    pub actions: Vec<String>,
}

/// What the lens adds to an observation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ContractsView {
    /// Strip segments joined with ` | `. Empty when the strip is hidden.
    pub strip: String,
    /// Board cards. Empty unless the Contracts desk is open.
    pub board: Vec<ContractRow>,
    /// Active rows. Empty unless the Contracts desk is open.
    pub active: Vec<ContractRow>,
}

impl ContractsView {
    /// Lines for the observation text, before `Actions:`.
    pub(crate) fn text_lines(&self, contracts_open: bool) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.strip.is_empty() {
            lines.push(format!("Contract strip: {}", self.strip));
        }
        if !contracts_open {
            return lines;
        }
        lines.push("Board:".to_string());
        if self.board.is_empty() {
            lines.push("- none".to_string());
        }
        for row in &self.board {
            lines.push(row_line(row));
        }
        lines.push("Active:".to_string());
        if self.active.is_empty() {
            lines.push("- none".to_string());
        }
        for row in &self.active {
            lines.push(row_line(row));
        }
        lines
    }
}

fn row_line(row: &ContractRow) -> String {
    let mut parts = vec![row.title.as_str()];
    for part in [row.detail.as_str(), row.meta.as_str()] {
        if !part.is_empty() {
            parts.push(part);
        }
    }
    let mut line = format!("- {}", parts.join(" - "));
    if !row.actions.is_empty() {
        line.push_str(&format!(" [{}]", row.actions.join(", ")));
    }
    line
}

/// One drawn Day's report section: its id, heading, and body lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DayReportSectionView {
    pub id: String,
    pub title: String,
    pub lines: Vec<String>,
}

/// The Day's report card as drawn. Only read while the card is showing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DayReportView {
    pub title: String,
    pub eyebrow: String,
    pub sections: Vec<DayReportSectionView>,
    /// Captain's week rows. Empty when the footer is hidden.
    pub footer: Vec<String>,
}

impl DayReportView {
    /// Lines for the observation text, before `Actions:`.
    pub(crate) fn text_lines(&self) -> Vec<String> {
        let mut lines = vec![format!("Day's report: {}", self.title)];
        for section in &self.sections {
            lines.push(format!("{}:", section.title));
            for line in &section.lines {
                lines.push(format!("- {line}"));
            }
        }
        if !self.footer.is_empty() {
            lines.push("Footer:".to_string());
            for line in &self.footer {
                lines.push(format!("- {line}"));
            }
        }
        lines
    }

    fn to_dictionary(&self) -> VarDictionary {
        let mut sections = VarArray::new();
        for section in &self.sections {
            let mut lines = VarArray::new();
            for line in &section.lines {
                lines.push(line.as_str());
            }
            let mut dict = vdict! {
                "id" => section.id.as_str(),
                "title" => section.title.as_str(),
            };
            dict.set("lines", &lines);
            sections.push(&dict);
        }
        let mut footer = VarArray::new();
        for line in &self.footer {
            footer.push(line.as_str());
        }
        let mut dict = vdict! {
            "title" => self.title.as_str(),
            "eyebrow" => self.eyebrow.as_str(),
        };
        dict.set("sections", &sections);
        dict.set("footer", &footer);
        dict
    }
}

/// F11: the Journal as drawn. Only read while the Journal is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct JournalView {
    pub title: String,
    pub notice: String,
    /// Shown sections in draw order. A section's lines are its labels and
    /// beat button texts, heading first in `title`.
    pub sections: Vec<DayReportSectionView>,
}

impl JournalView {
    /// Lines for the observation text, before `Actions:`.
    pub(crate) fn text_lines(&self) -> Vec<String> {
        let mut lines = vec![format!("Journal: {}", self.title)];
        if !self.notice.is_empty() {
            lines.push(self.notice.clone());
        }
        for section in &self.sections {
            lines.push(format!("{}:", section.title));
            for line in &section.lines {
                lines.push(format!("- {line}"));
            }
        }
        lines
    }

    fn to_dictionary(&self) -> VarDictionary {
        let mut sections = VarArray::new();
        for section in &self.sections {
            let mut lines = VarArray::new();
            for line in &section.lines {
                lines.push(line.as_str());
            }
            let mut dict = vdict! {
                "id" => section.id.as_str(),
                "title" => section.title.as_str(),
            };
            dict.set("lines", &lines);
            sections.push(&dict);
        }
        let mut dict = vdict! {
            "title" => self.title.as_str(),
            "notice" => self.notice.as_str(),
        };
        dict.set("sections", &sections);
        dict
    }
}

/// A section from its box name (`Section{id}`) and its label texts in draw
/// order: heading first, then the lines. Other nodes are not sections.
pub(crate) fn day_report_section(name: &str, labels: &[String]) -> Option<DayReportSectionView> {
    let id = name.strip_prefix(DAY_REPORT_SECTION_PREFIX)?;
    if id.is_empty() {
        return None;
    }
    let (title, lines) = labels.split_first()?;
    Some(DayReportSectionView {
        id: id.to_string(),
        title: title.clone(),
        lines: lines.to_vec(),
    })
}

/// Strip segments without the drawn separators.
pub(crate) fn strip_text(labels: &[String]) -> String {
    labels
        .iter()
        .map(|text| text.trim())
        .filter(|text| !text.is_empty() && *text != STRIP_SEPARATOR)
        .collect::<Vec<_>>()
        .join(" | ")
}

/// The offer id a row's button names, if it is a contract id.
pub(crate) fn contract_id_of(action: &str) -> Option<&str> {
    for prefix in [
        "contracts.accept.",
        "contracts.complete.",
        "contracts.abandon.",
    ] {
        if let Some(rest) = action.strip_prefix(prefix) {
            if rest != "confirm" && rest != "cancel" && !rest.is_empty() {
                return Some(rest);
            }
        }
    }
    None
}

/// A row from a block's label texts (title, detail, meta) and button ids.
pub(crate) fn contract_row(labels: &[String], actions: Vec<String>) -> ContractRow {
    let id = actions
        .iter()
        .find_map(|action| contract_id_of(action))
        .unwrap_or_default()
        .to_string();
    let field = |index: usize| labels.get(index).cloned().unwrap_or_default();
    ContractRow {
        id,
        title: field(0),
        detail: field(1),
        meta: field(2),
        actions,
    }
}

/// Which Contracts list section a row belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ListSection {
    Board,
    Active,
    Recent,
}

/// The section a heading label starts, keyed on the same texts the desk
/// draws. Any other label text is not a heading.
pub(crate) fn list_section(heading: &str) -> Option<ListSection> {
    match heading {
        SECTION_BOARD => Some(ListSection::Board),
        SECTION_ACTIVE => Some(ListSection::Active),
        SECTION_RECENT => Some(ListSection::Recent),
        _ => None,
    }
}

/// One child of the Contracts list, in draw order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ListItem {
    Label(String),
    Row(ContractRow),
}

/// Board and Active rows by the heading drawn above them. Rows before any
/// heading and Recent rows are dropped.
pub(crate) fn split_rows(items: Vec<ListItem>) -> (Vec<ContractRow>, Vec<ContractRow>) {
    let mut board = Vec::new();
    let mut active = Vec::new();
    let mut section = None;
    for item in items {
        match item {
            ListItem::Label(text) => {
                if let Some(next) = list_section(&text) {
                    section = Some(next);
                }
            }
            ListItem::Row(row) => match section {
                Some(ListSection::Board) => board.push(row),
                Some(ListSection::Active) => active.push(row),
                Some(ListSection::Recent) | None => {}
            },
        }
    }
    (board, active)
}

/// Insert lines before the `Actions:` line, or append when there is none.
pub(crate) fn splice_text(text: &str, extra: &[String]) -> String {
    if extra.is_empty() {
        return text.to_string();
    }
    let mut lines: Vec<&str> = text.split('\n').collect();
    let at = lines
        .iter()
        .position(|line| *line == "Actions:")
        .unwrap_or(lines.len());
    let extra_refs: Vec<&str> = extra.iter().map(String::as_str).collect();
    lines.splice(at..at, extra_refs);
    lines.join("\n")
}

/// Read-only lens for the playtest bridge. `playtest_bridge.gd` passes every
/// observation through [`PortlightPlaytestLens::augment`].
#[derive(GodotClass)]
#[class(init, base = RefCounted)]
pub(crate) struct PortlightPlaytestLens {}

#[godot_api]
impl PortlightPlaytestLens {
    /// Adds `state.contract_strip`, `state.contract_board`,
    /// `state.contracts_active`, `state.day_report` (null unless the card is
    /// showing), `state.journal` (null unless the Journal is open),
    /// `state.ui.hint` (the first-voyage chart hint, or null), and
    /// the same facts as text lines before `Actions:`.
    /// Returns the observation unchanged when `game` is null.
    ///
    /// `VarDictionary::clone()` shares the dictionary; it is not a copy. With
    /// a game node, the returned dictionary is the caller's `observation`,
    /// and it and its nested `state` are updated in place. The bridge builds
    /// a fresh observation for every call, so nothing else sees the change.
    #[func]
    pub(crate) fn augment(game: Option<Gd<Node>>, observation: VarDictionary) -> VarDictionary {
        let Some(game) = game else {
            return observation;
        };
        let contracts_open = find_named(&game, CONTRACTS_ROOT)
            .and_then(|node| node.try_cast::<Control>().ok())
            .is_some_and(|control| control.is_visible_in_tree());
        let view = read_contracts_view(&game, contracts_open);
        let day_report = read_day_report_view(&game);
        let journal = read_journal_view(&game);
        let hint = read_chart_hint(&game);

        let mut result = observation.clone();
        let mut state = observation
            .get("state")
            .and_then(|value| value.try_to::<VarDictionary>().ok())
            .unwrap_or_default();
        state.set("contract_strip", view.strip.as_str());
        state.set("contract_board", &rows_array(&view.board));
        state.set("contracts_active", &rows_array(&view.active));
        match &day_report {
            Some(report) => state.set("day_report", &report.to_dictionary()),
            None => state.set("day_report", &Variant::nil()),
        }
        match &journal {
            Some(view) => state.set("journal", &view.to_dictionary()),
            None => state.set("journal", &Variant::nil()),
        }
        let mut ui = state
            .get("ui")
            .and_then(|value| value.try_to::<VarDictionary>().ok())
            .unwrap_or_default();
        match hint_key(hint.as_deref()) {
            Some((id, text)) => ui.set("hint", &vdict! { "id" => id, "text" => text }),
            None => ui.set("hint", &Variant::nil()),
        }
        state.set("ui", &ui);
        result.set("state", &state);

        let text = observation
            .get("text")
            .and_then(|value| value.try_to::<GString>().ok())
            .map(|text| text.to_string())
            .unwrap_or_default();
        let mut extra = view.text_lines(contracts_open);
        if let Some(report) = &day_report {
            extra.extend(report.text_lines());
        }
        if let Some(view) = &journal {
            extra.extend(view.text_lines());
        }
        let spliced = splice_text(&text, &extra);
        result.set("text", spliced.as_str());
        result
    }
}

/// Most lines the side Log keeps, and so the most `state.log_tail` returns.
pub(crate) const LOG_TAIL_MAX: usize = 8;

/// `state.encounter`: what the encounter card shows. `boarding` is
/// `{progress, threshold}` while the card draws the Boarding line (Naval
/// phase, threshold above 0), else null.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EncounterKey {
    pub phase: String,
    pub round: i64,
    pub boarding: Option<(i64, i64)>,
    pub delta: String,
    pub log: String,
    /// `state.encounter.sink` while a sinking's recap is up, else null.
    pub sink: Option<SinkKey>,
}

/// `state.encounter.sink`: the wreck and tow behind the recap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SinkKey {
    pub towed_to: String,
    pub silver_lost: i64,
    pub cargo_lost: Vec<(String, i64)>,
    pub hull_after: i64,
    pub claims_paid: i64,
}

impl SinkKey {
    pub(crate) fn from_seed(seed: &crate::recap::RecapSeed) -> Option<Self> {
        let wreck = !seed.towed_to.is_empty() || seed.wreck_silver > 0 || seed.hull_after > 0;
        (wreck && seed.result.is_some()).then(|| Self {
            towed_to: seed.towed_to.clone(),
            silver_lost: seed.wreck_silver,
            cargo_lost: seed.wreck_cargo.clone(),
            hull_after: seed.hull_after,
            claims_paid: seed.claims_paid,
        })
    }

    pub(crate) fn to_dictionary(&self) -> VarDictionary {
        let mut cargo = VarArray::new();
        for (good, qty) in &self.cargo_lost {
            cargo.push(&vdict! { "good" => good.as_str(), "qty" => *qty });
        }
        let mut dict = vdict! {
            "towed_to" => self.towed_to.as_str(),
            "silver_lost" => self.silver_lost,
            "hull_after" => self.hull_after,
            "claims_paid" => self.claims_paid,
        };
        dict.set("cargo_lost", &cargo);
        dict
    }
}

/// `state.cargo`: `[{good, qty}]`, one entry per good, in hold order.
pub(crate) fn cargo_key(cargo: &[portlight_sim::model::CargoItem]) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = Vec::new();
    for item in cargo {
        match out.iter_mut().find(|(good, _)| *good == item.good_id) {
            Some((_, qty)) => *qty += item.quantity,
            None => out.push((item.good_id.clone(), item.quantity)),
        }
    }
    out
}

/// `state.banked`: `{total, accounts: [{port, silver}]}` (port ids, port-id
/// order).
pub(crate) fn banked_key(session: &portlight_sim::Session) -> (i64, Vec<(String, i64)>) {
    (session.banked_total(), session.bank_balances())
}

/// `state.policies`: `[{spec, family, scope, active, paid_out}]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PolicyKey {
    pub spec: String,
    pub family: String,
    pub scope: String,
    pub active: bool,
    pub paid_out: i64,
}

pub(crate) fn policies_key(
    infra: &portlight_sim::model::InfrastructureRecord,
) -> (Vec<PolicyKey>, Option<(String, i64, bool)>) {
    let policies = infra
        .policies
        .iter()
        .map(|policy| PolicyKey {
            spec: policy.spec_id.clone(),
            family: policy.family.clone(),
            scope: policy.scope.clone(),
            active: policy.active,
            paid_out: policy.total_paid_out,
        })
        .collect();
    let last = infra
        .claims
        .last()
        .map(|claim| (claim.incident_type.clone(), claim.payout, claim.denied));
    (policies, last)
}

impl EncounterKey {
    pub(crate) fn to_dictionary(&self) -> VarDictionary {
        let mut dict = vdict! {
            "phase" => self.phase.as_str(),
            "round" => self.round,
            "delta" => self.delta.as_str(),
            "log" => self.log.as_str(),
        };
        match self.boarding {
            Some((progress, threshold)) => dict.set(
                "boarding",
                &vdict! { "progress" => progress, "threshold" => threshold },
            ),
            None => dict.set("boarding", &Variant::nil()),
        }
        match &self.sink {
            Some(sink) => dict.set("sink", &sink.to_dictionary()),
            None => dict.set("sink", &Variant::nil()),
        }
        dict
    }
}

/// Null when no encounter card is up, and while the Day's report is the top
/// layer (the card is behind it).
pub(crate) fn encounter_key(
    facts: Option<&crate::logic::EncounterFacts>,
    report_open: bool,
) -> Option<EncounterKey> {
    if report_open {
        return None;
    }
    let facts = facts?;
    let view = crate::logic::present(facts)?;
    let recap = crate::recap::outcome_recap(facts);
    Some(EncounterKey {
        phase: format!("{:?}", view.phase).to_lowercase(),
        round: facts.round,
        boarding: facts.boarding.filter(|(_, threshold)| {
            view.phase == crate::logic::ScreenPhase::Naval && *threshold > 0
        }),
        delta: if recap.is_some() {
            String::new()
        } else {
            crate::logic::delta_text(facts)
        },
        sink: recap
            .as_ref()
            .and_then(|_| SinkKey::from_seed(&facts.recap)),
        log: encounter_log_text(recap.as_ref(), view.log),
    })
}

/// `state.encounter.log`: what the card shows in the Log slot. While the
/// recap draws there it is the recap's text, else the card's log text.
pub(crate) fn encounter_log_text(recap: Option<&crate::recap::Recap>, log: String) -> String {
    recap.map(crate::recap::recap_text).unwrap_or(log)
}

/// `state.log_tail`: the side Log, oldest first, at most [`LOG_TAIL_MAX`],
/// ASCII.
pub(crate) fn log_tail(lines: &[String]) -> Vec<String> {
    let start = lines.len().saturating_sub(LOG_TAIL_MAX);
    lines[start..]
        .iter()
        .map(|line| crate::logic::ascii_punctuation(line))
        .collect()
}

/// `state.voyage`: `eta_days` is always null in this version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VoyageKey {
    pub at_sea: bool,
    pub progress: i64,
    pub distance: i64,
}

impl VoyageKey {
    /// Always null in this version.
    pub(crate) const ETA_DAYS: Option<i64> = None;

    pub(crate) fn to_dictionary(self) -> VarDictionary {
        let mut dict = vdict! {
            "at_sea" => self.at_sea,
            "progress" => self.progress,
            "distance" => self.distance,
        };
        match Self::ETA_DAYS {
            Some(days) => dict.set("eta_days", days),
            None => dict.set("eta_days", &Variant::nil()),
        }
        dict
    }
}

/// `state.pending_duel`: the route-pirate stance duel waiting on the chart,
/// or null when none is pending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingDuelKey {
    pub captain_id: String,
    pub captain_name: String,
    pub faction_id: String,
    pub personality: String,
    pub strength: i64,
    pub region: String,
    pub stances: Vec<String>,
}

pub(crate) fn pending_duel_key(
    duel: Option<&portlight_sim::model::PendingDuel>,
    stances: &[String],
) -> Option<PendingDuelKey> {
    let duel = duel?;
    Some(PendingDuelKey {
        captain_id: duel.captain_id.clone(),
        captain_name: duel.captain_name.clone(),
        faction_id: duel.faction_id.clone(),
        personality: duel.personality.clone(),
        strength: duel.strength,
        region: duel.region.clone(),
        stances: stances.to_vec(),
    })
}

impl PendingDuelKey {
    pub(crate) fn to_dictionary(&self) -> VarDictionary {
        let mut stances = VarArray::new();
        for stance in &self.stances {
            stances.push(stance.as_str());
        }
        let mut dict = vdict! {
            "captain_id" => self.captain_id.as_str(),
            "captain_name" => self.captain_name.as_str(),
            "faction_id" => self.faction_id.as_str(),
            "personality" => self.personality.as_str(),
            "strength" => self.strength,
            "region" => self.region.as_str(),
        };
        dict.set("stances", &stances);
        dict
    }
}

fn rows_array(rows: &[ContractRow]) -> VarArray {
    let mut out = VarArray::new();
    for row in rows {
        let mut actions = VarArray::new();
        for action in &row.actions {
            actions.push(action.as_str());
        }
        let mut dict = vdict! {
            "id" => row.id.as_str(),
            "title" => row.title.as_str(),
            "detail" => row.detail.as_str(),
            "meta" => row.meta.as_str(),
        };
        dict.set("actions", &actions);
        out.push(&dict);
    }
    out
}

fn read_contracts_view(game: &Gd<Node>, contracts_open: bool) -> ContractsView {
    let mut view = ContractsView::default();
    if let Some(root) = find_named(game, STRIP_ROOT) {
        let shown = root
            .clone()
            .try_cast::<Control>()
            .is_ok_and(|control| control.is_visible_in_tree());
        if shown {
            let row = find_named(&root, STRIP_ROW).unwrap_or(root);
            let mut labels = Vec::new();
            collect_labels(&row, &mut labels);
            view.strip = strip_text(&labels);
        }
    }
    if !contracts_open {
        return view;
    }
    // The list keeps its last build while the desk is closed, so it is read
    // only while the desk is open.
    let Some(list) = find_named(game, CONTRACT_LIST) else {
        return view;
    };
    let mut items = Vec::new();
    for child in list.get_children().iter_shared() {
        if let Ok(label) = child.clone().try_cast::<Label>() {
            items.push(ListItem::Label(label.get_text().to_string()));
            continue;
        }
        if child.clone().try_cast::<Container>().is_err() {
            continue;
        }
        let mut labels = Vec::new();
        collect_labels(&child, &mut labels);
        let mut actions = Vec::new();
        collect_actions(&child, &mut actions);
        items.push(ListItem::Row(contract_row(&labels, actions)));
    }
    (view.board, view.active) = split_rows(items);
    view
}

fn read_day_report_view(game: &Gd<Node>) -> Option<DayReportView> {
    let root = find_named(game, DAY_REPORT_ROOT)?;
    let shown = root
        .clone()
        .try_cast::<Control>()
        .is_ok_and(|control| control.is_visible_in_tree());
    if !shown {
        return None;
    }
    let mut view = DayReportView::default();
    if let Some(title) =
        find_named(&root, DAY_REPORT_TITLE).and_then(|node| node.try_cast::<Label>().ok())
    {
        view.title = title.get_text().to_string();
    }
    // The eyebrow is the column's first label, above the title.
    if let Some(column) = find_named(&root, DAY_REPORT_COLUMN) {
        view.eyebrow = column
            .get_children()
            .iter_shared()
            .find_map(|child| child.try_cast::<Label>().ok())
            .map(|label| label.get_text().to_string())
            .unwrap_or_default();
    }
    if let Some(body) = find_named(&root, DAY_REPORT_BODY) {
        for child in body.get_children().iter_shared() {
            let mut labels = Vec::new();
            collect_labels(&child, &mut labels);
            let name = child.get_name().to_string();
            if let Some(section) = day_report_section(&name, &labels) {
                view.sections.push(section);
            }
        }
    }
    if let Some(footer) = find_named(&root, DAY_REPORT_FOOTER) {
        let footer_shown = footer
            .clone()
            .try_cast::<Control>()
            .is_ok_and(|control| control.is_visible_in_tree());
        if footer_shown {
            collect_labels(&footer, &mut view.footer);
        }
    }
    Some(view)
}

fn read_journal_view(game: &Gd<Node>) -> Option<JournalView> {
    let root = find_named(game, JOURNAL_ROOT)?;
    if !shown(&root) {
        return None;
    }
    let label_text = |name: &str| {
        find_named(&root, name)
            .and_then(|node| node.try_cast::<Label>().ok())
            .map(|label| label.get_text().to_string())
            .unwrap_or_default()
    };
    let mut view = JournalView {
        title: label_text(JOURNAL_TITLE),
        notice: label_text(JOURNAL_NOTICE),
        sections: Vec::new(),
    };
    if let Some(body) = find_named(&root, JOURNAL_BODY) {
        for child in body.get_children().iter_shared() {
            if !shown(&child) {
                continue;
            }
            let mut copy = Vec::new();
            collect_copy(&child, &mut copy);
            let name = child.get_name().to_string();
            if let Some(section) = day_report_section(&name, &copy) {
                view.sections.push(section);
            }
        }
    }
    Some(view)
}

fn shown(node: &Gd<Node>) -> bool {
    node.clone()
        .try_cast::<Control>()
        .is_ok_and(|control| control.is_visible_in_tree())
}

/// Visible label texts and button texts in draw order.
fn collect_copy(node: &Gd<Node>, out: &mut Vec<String>) {
    if let Ok(label) = node.clone().try_cast::<Label>() {
        if label.is_visible_in_tree() {
            let text = label.get_text().to_string();
            if !text.is_empty() {
                out.push(text);
            }
        }
    } else if let Ok(button) = node.clone().try_cast::<Button>() {
        if button.is_visible_in_tree() {
            let text = button.get_text().to_string();
            if !text.is_empty() {
                out.push(text);
            }
        }
    }
    for child in node.get_children().iter_shared() {
        collect_copy(&child, out);
    }
}

/// The drawn text of the chart note (`ChartHint`), when it is on screen.
fn read_chart_hint(game: &Gd<Node>) -> Option<String> {
    let label = find_named(game, crate::hints::HINT_NODE)?
        .try_cast::<Label>()
        .ok()?;
    label
        .is_visible_in_tree()
        .then(|| label.get_text().to_string())
}

/// `state.ui.hint`: the table row whose text the label draws, else null. The
/// muted chart note (no hint) is null.
pub(crate) fn hint_key(drawn: Option<&str>) -> Option<(&'static str, &'static str)> {
    crate::hints::hint_by_text(drawn?).map(|hint| (hint.id, hint.text))
}

fn find_named(root: &Gd<Node>, name: &str) -> Option<Gd<Node>> {
    // Built in code, so these nodes have no owner. `owned` must be false.
    root.find_child_ex(name).recursive(true).owned(false).done()
}

fn collect_labels(node: &Gd<Node>, out: &mut Vec<String>) {
    if let Ok(label) = node.clone().try_cast::<Label>() {
        if label.is_visible_in_tree() {
            // A Day's report body line keeps its copy in meta when the drawn
            // text breaks at a separator.
            let text = crate::day_report::label_copy(&label);
            if !text.is_empty() {
                out.push(text);
            }
        }
    }
    for child in node.get_children().iter_shared() {
        collect_labels(&child, out);
    }
}

fn collect_actions(node: &Gd<Node>, out: &mut Vec<String>) {
    if let Ok(button) = node.clone().try_cast::<Button>() {
        if button.is_visible_in_tree() && !button.is_disabled() && button.has_meta("playtest_id") {
            if let Ok(id) = button.get_meta("playtest_id").try_to::<GString>() {
                let id = id.to_string();
                if !id.is_empty() && !out.contains(&id) {
                    out.push(id);
                }
            }
        }
    }
    for child in node.get_children().iter_shared() {
        collect_actions(&child, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encounter_state_is_null_when_closed() {
        assert_eq!(encounter_key(None, false), None);
        let facts =
            crate::logic::facts_for_catalog_captain(crate::logic::SCRIPTED_CAPTAIN, None, true);
        let facts = facts.expect("catalog captain");
        let open = encounter_key(Some(&facts), false).expect("card is up");
        assert_eq!(open.phase, "approach");
        assert_eq!(open.round, 0);
        assert_eq!(open.log, facts.log);
        assert_eq!(encounter_key(Some(&facts), true), None, "report on top");
    }

    #[test]
    fn encounter_boarding_follows_the_naval_card() {
        let mut facts =
            crate::logic::facts_for_catalog_captain(crate::logic::SCRIPTED_CAPTAIN, None, true)
                .expect("catalog captain");
        facts.boarding = Some((1, 3));
        // Approach: the card draws no Boarding line, so the key is null.
        assert_eq!(encounter_key(Some(&facts), false).unwrap().boarding, None);
        facts.phase = "naval".into();
        assert_eq!(
            encounter_key(Some(&facts), false).unwrap().boarding,
            Some((1, 3))
        );
        facts.boarding = Some((0, 0));
        assert_eq!(encounter_key(Some(&facts), false).unwrap().boarding, None);
    }

    #[test]
    fn voyage_state_reports_progress_and_null_eta() {
        let key = VoyageKey {
            at_sea: true,
            progress: 3,
            distance: 9,
        };
        assert_eq!((key.at_sea, key.progress, key.distance), (true, 3, 9));
        assert_eq!(
            VoyageKey::ETA_DAYS,
            None,
            "eta is not filled in this version"
        );
    }

    #[test]
    fn log_tail_is_capped_at_eight_and_ascii() {
        let lines: Vec<String> = (0..12).map(|n| format!("line {n} \u{2014} x")).collect();
        let tail = log_tail(&lines);
        assert_eq!(tail.len(), LOG_TAIL_MAX);
        assert!(tail[0].starts_with("line 4"), "oldest first, newest kept");
        assert!(tail[7].starts_with("line 11"));
        assert!(tail.iter().all(|line| line.is_ascii()), "{tail:?}");
        assert!(log_tail(&[]).is_empty());
    }

    fn roundtrip_action(action: Action) {
        let id = action_playtest_id(&action);
        let Some(PlaytestCommand::Action(back)) = parse_playtest_id(&id) else {
            panic!("did not parse {id}");
        };
        assert_eq!(action_playtest_id(&back), id, "{id}");
    }

    #[test]
    fn tip_rows_and_payloads_roundtrip() {
        roundtrip_action(Action::HireSailor);
        roundtrip_action(Action::CloseDayReport);
        roundtrip_action(Action::OpenHunt);
        roundtrip_action(Action::OpenCrew);
        roundtrip_action(Action::CloseCrew);
        roundtrip_action(Action::StartCaptain("merchant".into()));
        roundtrip_action(Action::Sail("al_manar".into()));
        roundtrip_action(Action::DepartureSail);
        roundtrip_action(Action::DepartureStay);
        roundtrip_action(Action::Buy("grain".into()));
        roundtrip_action(Action::CycleTradeQty);
        roundtrip_action(Action::AcceptContract("grain_run".into()));
        roundtrip_action(Action::AdjustPoints(PointPool::Trade, -1));
        roundtrip_action(Action::CycleRegion(1));
        roundtrip_action(Action::CrewHire {
            role: "sailor".into(),
            count: 1,
        });
        roundtrip_action(Action::CrewEquipStyle("la_destreza".into()));
        roundtrip_action(Action::CrewBuyGear("cutlass".into()));
        roundtrip_action(Action::CrewMaintainGear("cutlass".into()));
        roundtrip_action(Action::CrewUpgradeGear("cutlass".into()));
        roundtrip_action(Action::Stance(Stance::Parry));
        roundtrip_action(Action::ShipyardArm(ShipyardArm::Buy("sloop".into())));
        roundtrip_action(Action::HarbourPrepare(HarbourIntent::OpenBroker {
            region: "mediterranean".into(),
            tier: "small".into(),
        }));
        roundtrip_action(Action::HarbourPrepare(HarbourIntent::BuyInsurance {
            policy_id: "hull".into(),
            target_id: "ship".into(),
            origin: "porto_novo".into(),
            destination: "al_manar".into(),
        }));
        let hunt = hunt_playtest_id(&HuntAction::Close);
        assert_eq!(hunt, "pier.hunt.close");
        assert!(matches!(
            parse_playtest_id(&hunt),
            Some(PlaytestCommand::Hunt(HuntAction::Close))
        ));
        let ask = hunt_playtest_id(&HuntAction::AskHunt("red".into()));
        assert!(matches!(
            parse_playtest_id(&ask),
            Some(PlaytestCommand::Hunt(HuntAction::AskHunt(id))) if id == "red"
        ));
    }

    #[test]
    fn strip_drops_separators_and_hides_when_empty() {
        let labels = vec![
            "Grain run - 0/5 - 4 days left".to_string(),
            "|".to_string(),
            "+1 more".to_string(),
        ];
        assert_eq!(
            strip_text(&labels),
            "Grain run - 0/5 - 4 days left | +1 more"
        );
        assert_eq!(strip_text(&[]), "");
    }

    #[test]
    fn rows_take_the_offer_id_from_their_buttons() {
        let labels = vec![
            "Grain for Al-Manar".to_string(),
            "Grain x5 to Al-Manar   120 silver".to_string(),
            "9 days left   Trust Unproven   Shortage".to_string(),
        ];
        let board = contract_row(&labels, vec!["contracts.accept.abc123".into()]);
        assert_eq!(board.id, "abc123");
        assert_eq!(board.title, "Grain for Al-Manar");
        assert_eq!(board.meta, "9 days left   Trust Unproven   Shortage");
        let active = contract_row(
            &labels[..2],
            vec![
                "contracts.complete.abc123".into(),
                "contracts.abandon.abc123".into(),
            ],
        );
        assert_eq!(active.id, "abc123");
        assert_eq!(active.meta, "");
        assert_eq!(contract_id_of("contracts.abandon.confirm"), None);
        assert_eq!(contract_id_of("chart.contracts.open"), None);
        let blind = contract_row(&labels, Vec::new());
        assert_eq!(blind.id, "");
    }

    #[test]
    fn board_and_active_split_on_the_desk_heading_texts() {
        // The lens keys on the same constants the Contracts desk draws.
        assert_eq!(SECTION_BOARD, "Board");
        assert_eq!(SECTION_ACTIVE, "Active");
        assert_eq!(SECTION_RECENT, "Recent");
        assert_eq!(list_section(SECTION_BOARD), Some(ListSection::Board));
        assert_eq!(list_section(SECTION_ACTIVE), Some(ListSection::Active));
        assert_eq!(list_section(SECTION_RECENT), Some(ListSection::Recent));
        assert_eq!(list_section("No active contracts."), None);
        let row =
            |id: &str| contract_row(&[id.to_string()], vec![format!("contracts.accept.{id}")]);
        let items = vec![
            ListItem::Row(row("orphan")),
            ListItem::Label(SECTION_BOARD.into()),
            ListItem::Row(row("b1")),
            ListItem::Label("No offers at this port.".into()),
            ListItem::Row(row("b2")),
            ListItem::Label(SECTION_ACTIVE.into()),
            ListItem::Row(row("a1")),
            ListItem::Label(SECTION_RECENT.into()),
            ListItem::Row(row("r1")),
        ];
        let (board, active) = split_rows(items);
        let ids = |rows: &[ContractRow]| rows.iter().map(|row| row.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&board), vec!["b1", "b2"]);
        assert_eq!(ids(&active), vec!["a1"]);
        let (none_board, none_active) = split_rows(vec![ListItem::Row(row("x"))]);
        assert!(none_board.is_empty() && none_active.is_empty());
    }

    #[test]
    fn day_report_sections_come_from_named_boxes() {
        let labels = vec![
            "Arrival".to_string(),
            "Grain run - 0/8 - 5 days left - sell 8 more Grain here".to_string(),
            "Grain 12 to 16 (+33%)".to_string(),
        ];
        let section = day_report_section("Sectionarrival", &labels).unwrap();
        assert_eq!(section.id, "arrival");
        assert_eq!(section.title, "Arrival");
        assert_eq!(section.lines, labels[1..].to_vec());
        assert_eq!(day_report_section("DayReportFooter", &labels), None);
        assert_eq!(day_report_section("Section", &labels), None);
        assert_eq!(day_report_section("Sectionhealth", &[]), None);
        let heading_only = day_report_section("Sectionhealth", &labels[..1]).unwrap();
        assert!(heading_only.lines.is_empty());
    }

    #[test]
    fn day_report_text_lines_go_before_actions() {
        let view = DayReportView {
            title: "Arrived - Al-Manar".into(),
            eyebrow: "Day's report".into(),
            sections: vec![
                DayReportSectionView {
                    id: "arrival".into(),
                    title: "Arrival".into(),
                    lines: vec!["Grain 12 to 16 (+33%)".into()],
                },
                DayReportSectionView {
                    id: "bounties".into(),
                    title: "Bounties".into(),
                    lines: vec!["Claim ready: Raj the Quiet (120 silver) - open Hunt.".into()],
                },
            ],
            footer: vec!["Week: +40 silver".into()],
        };
        let lines = view.text_lines();
        assert_eq!(
            lines,
            vec![
                "Day's report: Arrived - Al-Manar",
                "Arrival:",
                "- Grain 12 to 16 (+33%)",
                "Bounties:",
                "- Claim ready: Raj the Quiet (120 silver) - open Hunt.",
                "Footer:",
                "- Week: +40 silver",
            ]
        );
        let bare = DayReportView {
            title: "Day 3".into(),
            ..DayReportView::default()
        };
        assert_eq!(bare.text_lines(), vec!["Day's report: Day 3"]);
        let text = "Screen: day-report\nActions:\nchart.day_report.close - Close";
        assert_eq!(
            splice_text(text, &bare.text_lines()),
            "Screen: day-report\nDay's report: Day 3\nActions:\nchart.day_report.close - Close"
        );
    }

    #[test]
    fn text_lines_name_strip_board_and_active_before_actions() {
        let view = ContractsView {
            strip: "Grain run - 0/5 - 4 days left - to Al-Manar".into(),
            board: vec![contract_row(
                &[
                    "Spice run".into(),
                    "Spice x3 to Corsair's Rest   90 silver".into(),
                ],
                vec!["contracts.accept.s1".into()],
            )],
            active: Vec::new(),
        };
        let closed = view.text_lines(false);
        assert_eq!(
            closed,
            vec!["Contract strip: Grain run - 0/5 - 4 days left - to Al-Manar".to_string()]
        );
        let open = view.text_lines(true);
        assert_eq!(open[1], "Board:");
        assert_eq!(
            open[2],
            "- Spice run - Spice x3 to Corsair's Rest   90 silver [contracts.accept.s1]"
        );
        assert_eq!(open[3], "Active:");
        assert_eq!(open[4], "- none");
        assert!(ContractsView::default().text_lines(false).is_empty());

        let text = "Screen: chart\nstatus\nActions:\nchart.hire - Hire";
        let spliced = splice_text(text, &closed);
        assert_eq!(
            spliced,
            "Screen: chart\nstatus\nContract strip: Grain run - 0/5 - 4 days left - to Al-Manar\nActions:\nchart.hire - Hire"
        );
        assert_eq!(splice_text(text, &[]), text);
        assert_eq!(splice_text("x", &["y".into()]), "x\ny");
    }

    fn insurance(policy: &str, target: &str, origin: &str, destination: &str) -> Action {
        Action::HarbourPrepare(HarbourIntent::BuyInsurance {
            policy_id: policy.into(),
            target_id: target.into(),
            origin: origin.into(),
            destination: destination.into(),
        })
    }

    /// F12: empty segments are dropped, every form round-trips, and the old
    /// trailing-empty form still parses for one release.
    #[test]
    fn insurance_ids_drop_empty_segments() {
        let cases = [
            (
                insurance("hull_basic", "", "", ""),
                "harbour.prepare.insurance.hull_basic",
            ),
            (
                insurance("contract_basic", "offer-1", "", ""),
                "harbour.prepare.insurance.contract_basic.offer-1",
            ),
            (
                insurance("cargo_voyage", "", "porto_novo", "al_manar"),
                "harbour.prepare.insurance.cargo_voyage.porto_novo.al_manar",
            ),
            (
                insurance("odd", "ship", "porto_novo", ""),
                "harbour.prepare.insurance.odd.ship.porto_novo.",
            ),
        ];
        for (action, id) in cases {
            assert_eq!(action_playtest_id(&action), id);
            roundtrip_action(action);
        }
        for (old, new) in [
            (
                "harbour.prepare.insurance.hull_basic...",
                "harbour.prepare.insurance.hull_basic",
            ),
            (
                "harbour.prepare.insurance.contract_basic.offer-1..",
                "harbour.prepare.insurance.contract_basic.offer-1",
            ),
        ] {
            let Some(PlaytestCommand::Action(back)) = parse_playtest_id(old) else {
                panic!("old form {old} did not parse");
            };
            assert_eq!(action_playtest_id(&back), new);
        }
        assert!(parse_playtest_id("harbour.prepare.insurance.").is_none());
    }

    /// F10: encounter first, then the docked desks, then the new-game pages.
    /// Departure check and Day's report are not blocking overlays.
    #[test]
    fn blocking_overlay_takes_the_top_one() {
        use BlockingOverlay::*;
        assert_eq!(blocking_overlay(&[]), None);
        assert_eq!(blocking_overlay(&[(Journal, false), (Hunt, false)]), None);
        assert_eq!(
            blocking_overlay(&[(Journal, true), (Encounter, true), (Hunt, true)]),
            Some(Encounter)
        );
        assert_eq!(
            blocking_overlay(&[(Encounter, false), (Contracts, true), (Newgame, true)]),
            Some(Contracts)
        );
        assert_eq!(blocking_overlay(&[(Newgame, true)]), Some(Newgame));
    }

    /// F14 label and the strip id.
    #[test]
    fn sail_label_and_strip_id() {
        assert_eq!(sail_offer_label("Corsair's Rest"), "Sail - Corsair's Rest");
        assert!(sail_offer_label("Al-Manar").is_ascii());
        assert!(matches!(
            parse_playtest_id("chart.contract_strip"),
            Some(PlaytestCommand::Action(Action::OpenContracts))
        ));
    }

    /// F11: the Journal lens text goes before `Actions:`.
    #[test]
    fn journal_lens_text_lines() {
        let view = JournalView {
            title: "Captain's Journal".into(),
            notice: String::new(),
            sections: vec![day_report_section(
                "SectionChronicle",
                &["Chronicle".to_string(), "Day 1: Set out.".to_string()],
            )
            .unwrap()],
        };
        assert_eq!(
            view.text_lines(),
            vec![
                "Journal: Captain's Journal",
                "Chronicle:",
                "- Day 1: Set out."
            ]
        );
        let text = "Screen: journal\nActions:\nchart.journal.close - Close";
        assert_eq!(
            splice_text(text, &view.text_lines()[..1]),
            "Screen: journal\nJournal: Captain's Journal\nActions:\nchart.journal.close - Close"
        );
    }

    /// F10-1: the top screen's own actions are always offered. The Day's
    /// report over an encounter offers the report; Departure over the
    /// chart or over a blocking screen offers Departure's own buttons; a
    /// blocking screen alone offers its own.
    #[test]
    fn f10_1_top_screen_actions_are_always_offered() {
        use BlockingOverlay::*;
        assert_eq!(
            offer_scope(Some(Encounter), true, false, false),
            OfferScope::Only(OfferLayer::DayReport)
        );
        assert_eq!(
            offer_scope(Some(Hunt), false, true, false),
            OfferScope::Only(OfferLayer::Departure)
        );
        assert_eq!(
            offer_scope(Some(Journal), false, false, false),
            OfferScope::Only(OfferLayer::Blocking(Journal))
        );
        // Over the chart the scope is everything drawn, which holds the
        // overlay's own Close / Stay / Sail anyway.
        assert_eq!(
            offer_scope(None, true, false, false),
            OfferScope::Everything
        );
        assert_eq!(
            offer_scope(None, false, true, false),
            OfferScope::Everything
        );
    }

    /// F10-2: an input-blocking screen hides the chart behind it. Every
    /// blocking screen narrows the offer to itself, never everything.
    #[test]
    fn f10_2_blocking_screen_hides_the_chart() {
        use BlockingOverlay::*;
        for overlay in [
            Encounter, Hunt, Crew, Contracts, Shipyard, Harbour, Journal, Newgame,
        ] {
            assert_eq!(
                offer_scope(Some(overlay), false, false, false),
                OfferScope::Only(OfferLayer::Blocking(overlay)),
                "{overlay:?}"
            );
        }
        // Encounter outranks a desk left open under it.
        let top = blocking_overlay(&[(Contracts, true), (Encounter, true)]);
        assert_eq!(
            offer_scope(top, false, false, false),
            OfferScope::Only(OfferLayer::Blocking(Encounter))
        );
    }

    /// The ranking is the draw order: of any two open blocking screens the
    /// one drawn on top is offered, and `build_ui` adds the roots bottom
    /// first, so the source order is the reverse of the ranking.
    #[test]
    fn blocking_rank_matches_draw_order() {
        for (i, upper) in BLOCKING_DRAW_ORDER.iter().enumerate() {
            for lower in &BLOCKING_DRAW_ORDER[i + 1..] {
                let top = blocking_overlay(&[(*lower, true), (*upper, true)]);
                assert_eq!(top, Some(*upper), "{upper:?} over {lower:?}");
            }
        }
        let source = include_str!("game.rs");
        let body = &source[source.find("fn build_ui(").expect("build_ui")..];
        let add = |root: &str| {
            body.find(&format!("add_child(&{root}.root)"))
                .unwrap_or_else(|| panic!("{root} root added in build_ui"))
        };
        let roots = [
            "encounter_screen",
            "hunt",
            "crew",
            "harbour",
            "journal",
            "shipyard",
            "contracts",
            "newgame",
        ];
        for pair in roots.windows(2) {
            assert!(
                add(pair[0]) > add(pair[1]),
                "{} must be added after {} (drawn above it)",
                pair[0],
                pair[1]
            );
        }
    }

    /// The Day's report is offered alone over every blocking screen, the
    /// encounter included (a same-tick expiry shows first).
    #[test]
    fn report_outranks_every_blocking_screen() {
        for overlay in BLOCKING_DRAW_ORDER {
            assert_eq!(
                offer_scope(Some(overlay), true, false, false),
                OfferScope::Only(OfferLayer::DayReport),
                "{overlay:?}"
            );
        }
    }

    /// F10-3: one layer at a time. The Day's report over an encounter is the
    /// only layer offered; the encounter returns once the report closes.
    #[test]
    fn f10_3_one_layer_at_a_time() {
        use BlockingOverlay::*;
        let report_over_fight = offer_scope(Some(Encounter), true, false, false);
        assert_eq!(report_over_fight, OfferScope::Only(OfferLayer::DayReport));
        assert_ne!(
            report_over_fight,
            OfferScope::Only(OfferLayer::Blocking(Encounter))
        );
        assert_eq!(
            offer_scope(Some(Encounter), false, false, false),
            OfferScope::Only(OfferLayer::Blocking(Encounter))
        );
        // The top-most non-blocking layer wins when both are up.
        assert_eq!(
            offer_scope(Some(Encounter), true, true, false),
            OfferScope::Only(OfferLayer::Departure)
        );
    }

    /// `state.ui.hint`: a drawn table row maps to its id and text; the
    /// muted chart note and no label are null.
    #[test]
    fn state_ui_hint_key() {
        for hint in crate::hints::FIRST_VOYAGE_HINTS {
            assert_eq!(hint_key(Some(hint.text)), Some((hint.id, hint.text)));
        }
        assert_eq!(hint_key(Some(crate::hints::CHART_NOTE)), None);
        assert_eq!(hint_key(None), None);
    }

    /// RC3 (RV 1): the contract card is modal everywhere and ranks just
    /// under the Day's report. While the report is up the card waits and a
    /// chart press closes the report, never the card.
    #[test]
    fn recap_yields_to_the_report() {
        use BlockingOverlay::*;
        // Over the chart the report keeps F10-4 (everything offered; a
        // press closes the report first, and then the waiting card stops it).
        assert_eq!(offer_scope(None, true, false, true), OfferScope::Everything);
        for blocking in [None, Some(Contracts), Some(Encounter)] {
            if blocking.is_some() {
                assert_eq!(
                    offer_scope(blocking, true, false, true),
                    OfferScope::Only(OfferLayer::DayReport),
                    "{blocking:?}"
                );
            }
            assert_eq!(
                offer_scope(blocking, false, false, true),
                OfferScope::Only(OfferLayer::Recap),
                "{blocking:?}"
            );
        }
        // Departure never ranks above the card (only the report does).
        assert_eq!(
            offer_scope(None, false, true, true),
            OfferScope::Only(OfferLayer::Recap)
        );
        assert_eq!(
            implicit_dismiss(false, true, false, false),
            Some(ImplicitDismiss::CloseDayReport)
        );
        assert!(matches!(
            static_action("recap.close"),
            Some(Action::CloseRecap)
        ));
        assert_eq!(action_playtest_id(&Action::CloseRecap), "recap.close");
    }

    /// RV 2: with a paid card up over the chart only its Close is offered,
    /// so no Market sell (or any chart press) can run under it.
    #[test]
    fn recap_card_is_modal_over_the_chart() {
        assert_eq!(
            offer_scope(None, false, false, true),
            OfferScope::Only(OfferLayer::Recap)
        );
        assert_eq!(
            offer_scope(None, false, false, false),
            OfferScope::Everything
        );
    }

    /// RV 6: over the Contracts desk the abandon card owns the offer, so the
    /// desk's own Close is not offered while it is up.
    #[test]
    fn abandon_card_owns_the_desk() {
        assert_eq!(
            offer_scope(Some(BlockingOverlay::Contracts), false, false, true),
            OfferScope::Only(OfferLayer::Recap)
        );
        assert_eq!(
            offer_scope(Some(BlockingOverlay::Contracts), false, false, false),
            OfferScope::Only(OfferLayer::Blocking(BlockingOverlay::Contracts))
        );
    }

    /// A chart press under the Day's report closes the card first and then
    /// runs. When the action fails, the sim's own failure text is what lands
    /// in the log (markup and dashes cleaned, nothing dropped), so the close
    /// never swallows it.
    #[test]
    fn failed_press_after_close_first_keeps_its_failure_text() {
        use portlight_sim::Session;
        // The press is a known chart action under an open card: close first.
        let command = parse_playtest_id("chart.provisions").expect("known id");
        assert!(matches!(
            command,
            PlaytestCommand::Action(Action::Provision)
        ));
        assert_eq!(
            implicit_dismiss(false, true, false, false),
            Some(ImplicitDismiss::CloseDayReport)
        );
        // Then the action fails: a docked captain with no silver for Stores.
        let mut session = Session::new("Ada", "merchant", 1, None).expect("session");
        while session.provision(5).is_ok() {}
        let err = session
            .provision(5)
            .expect_err("no silver left")
            .to_string();
        assert!(
            err.starts_with("Need ") && err.contains("provisions"),
            "{err}"
        );
        // The log line the game pushes is that text, cleaned, and non-empty.
        let logged = crate::logic::ascii_punctuation(&crate::logic::strip_markup(&err));
        assert_eq!(logged, err);
        assert!(logged.is_ascii());
    }

    /// F10-4: Departure and the Day's report over the chart keep the chart
    /// offered, and a chart press counts as Stay / close first.
    #[test]
    fn f10_4_non_blocking_overlays_keep_the_chart() {
        assert_eq!(
            offer_scope(None, false, true, false),
            OfferScope::Everything
        );
        assert_eq!(
            offer_scope(None, true, false, false),
            OfferScope::Everything
        );
        assert_eq!(offer_scope(None, true, true, false), OfferScope::Everything);
        // A chart press under Departure is Stay in port; its own buttons
        // are not.
        assert_eq!(
            implicit_dismiss(true, false, false, false),
            Some(ImplicitDismiss::StayInPort)
        );
        assert_eq!(implicit_dismiss(true, false, true, false), None);
        // A chart press under the Day's report closes the card first; its
        // own Close is not an implicit dismiss.
        assert_eq!(
            implicit_dismiss(false, true, false, false),
            Some(ImplicitDismiss::CloseDayReport)
        );
        assert_eq!(implicit_dismiss(false, true, false, true), None);
        // Departure on top of the card: Stay first, and its own press
        // leaves the card alone.
        assert_eq!(
            implicit_dismiss(true, true, false, false),
            Some(ImplicitDismiss::StayInPort)
        );
        assert_eq!(implicit_dismiss(true, true, true, false), None);
        assert_eq!(implicit_dismiss(false, false, false, false), None);
    }

    #[test]
    fn state_cargo_key() {
        let lot = |good: &str, qty: i64| portlight_sim::model::CargoItem {
            good_id: good.into(),
            quantity: qty,
            cost_basis: 0,
            acquired_port: String::new(),
            acquired_region: String::new(),
            acquired_day: 0,
        };
        assert_eq!(
            cargo_key(&[lot("grain", 2), lot("silk", 1), lot("grain", 3)]),
            vec![("grain".to_string(), 5), ("silk".to_string(), 1)]
        );
    }

    #[test]
    fn state_encounter_sink_keys() {
        let mut seed = crate::recap::RecapSeed::default();
        assert_eq!(SinkKey::from_seed(&seed), None);
        seed.result = Some(crate::recap::RecapResult::Lost);
        seed.towed_to = "porto_novo".into();
        seed.wreck_silver = 150;
        seed.wreck_cargo = vec![("silk".into(), 15)];
        seed.hull_after = 19;
        seed.claims_paid = 40;
        let key = SinkKey::from_seed(&seed).unwrap();
        assert_eq!(key.towed_to, "porto_novo");
        assert_eq!(key.hull_after, 19);
        assert_eq!(key.claims_paid, 40);
        assert_eq!(key.cargo_lost, vec![("silk".to_string(), 15)]);
    }

    #[test]
    fn state_banked_key() {
        let mut session = crate::harbour_screen::bank_stage_session(&[("silva_bay", 300)]).unwrap();
        assert_eq!(
            banked_key(&session),
            (300, vec![("silva_bay".to_string(), 300)])
        );
        session.deposit_silver(100).unwrap();
        assert_eq!(
            banked_key(&session),
            (
                400,
                vec![
                    ("porto_novo".to_string(), 100),
                    ("silva_bay".to_string(), 300)
                ]
            )
        );
        for (id, action) in [
            ("harbour.bank.deposit", Action::HarbourBankDeposit),
            ("harbour.bank.withdraw", Action::HarbourBankWithdraw),
            (
                "harbour.bank.letter.silva_bay",
                Action::HarbourBankLetter("silva_bay".into()),
            ),
        ] {
            assert_eq!(action_playtest_id(&action), id);
        }
    }

    #[test]
    fn state_policies_key() {
        let mut infra = portlight_sim::model::InfrastructureRecord::default();
        assert_eq!(policies_key(&infra), (Vec::new(), None));
        infra.claims.push(portlight_sim::model::InsuranceClaim {
            policy_id: "p".into(),
            day: 3,
            incident_type: "pirates".into(),
            loss_value: 50,
            payout: 40,
            denied: false,
            denial_reason: String::new(),
        });
        assert_eq!(
            policies_key(&infra).1,
            Some(("pirates".to_string(), 40, false))
        );
    }

    #[test]
    fn state_pending_duel_key() {
        assert_eq!(pending_duel_key(None, &[]), None);
        let duel = portlight_sim::model::PendingDuel {
            captain_id: "gnaw".into(),
            captain_name: "Gnaw".into(),
            faction_id: "iron_wolves".into(),
            personality: "aggressive".into(),
            strength: 4,
            region: "North Atlantic".into(),
        };
        let key = pending_duel_key(Some(&duel), &["thrust".into(), "parry".into()]).unwrap();
        assert_eq!(key.captain_id, "gnaw");
        assert_eq!(key.captain_name, "Gnaw");
        assert_eq!(key.faction_id, "iron_wolves");
        assert_eq!(key.strength, 4);
        assert_eq!(key.stances, vec!["thrust".to_string(), "parry".to_string()]);
    }
}
