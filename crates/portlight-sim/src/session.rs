//! Stepwise game session for a front end.
//!
//! A Godot/gdext node should keep one [`Session`] and call [`Session::buy`],
//! [`Session::sell`], [`Session::depart`], and [`Session::advance`] one turn
//! at a time. Read [`Session::world`] for ports (including `map_x` / `map_y`),
//! the ship, and the voyage. Read [`Session::sail_lanes`] for the picker and
//! [`Session::victory`] for the four victory paths.
//!
//! `run_script` is a thin wrapper over these methods, so the parity harness
//! covers the same path. [`Session::save`] and [`Session::load`] speak the
//! Python version-12 JSON slot. The CLI does not grow a second format.
//!
//! This is the slice of `GameSession` the port compares with Python: new game,
//! buy, sell (including trade reputation and the receipt ledger), depart,
//! advance, and dock work. Advance ticks reputation, ticks contract deadlines,
//! ticks markets while in port (without seasonal `current_day`), sails one day
//! at sea, records inspection and arrival reputation, reprices with the
//! captain's modifiers, and records a victory path when its requirements are
//! all met. A sea day calls `enrich_voyage_day` immediately after `advance_day`.
//! Arrival writes the port visit, the arrival text, and one port consequence
//! before the contract board refreshes. Sell and a sea day evaluate narrative
//! beats. An in-port day does not.
//!
//! [`Session::buy_infrastructure`], [`Session::take_credit`], and
//! [`Session::buy_insurance`] write warehouses, brokers, licenses, policies,
//! and credit onto the house books. A fulfilled contract is written by [`Session::sell`], which
//! also calls [`Session::complete_contract`]'s settlement. A second
//! `complete_contract` does not pay again. Callers do not use
//! [`Session::books_mut`] for that. The new-game board is drawn from
//! `Random(seed + 7919)` and then the session RNG is restored. Arrival and
//! later in-port refreshes draw the session stream and weight offers with
//! [`infrastructure::board_effects`]. Milestone evaluation runs
//! at the end of [`Session::advance`], in the same place as
//! `GameSession._evaluate_campaign`, before victory closure.
//!
//! A pending pirate duel still freezes [`Session::advance`] until
//! [`Session::duel`] or [`Session::resolve_pending_duel`] clears it. That is
//! `portlight duel` and `GameSession._resolve_pending_duel`. Ending an
//! encounter also clears it, matching `cli._clear_encounter`. The voyage event
//! still goes straight to that duel. [`Session::encounter_choice`],
//! [`Session::naval_round`], and [`Session::resolve_boarding`] are the separate
//! approach machine: negotiate, flee, or fight, then naval combat and boarding.
//! [`Session::board`] is the contract board. The script command for the deck
//! melee is still `board`.
//! `advance` does not auto-resolve, matching `auto_resolve_duels = False`.
//! [`Session::spare`] and [`Session::take_all`] return a [`VictoryReceipt`]:
//! the purse, loot lines, standing change, and the companion flavors and
//! departures those calls already applied.

use std::path::{Path, PathBuf};

use crate::campaign::{
    self, ActiveLicense, BrokerSite, CompletedContract, CreditBook, HouseBooks, VictoryPathStatus,
    WarehouseSite,
};
use crate::combat::{self, CombatRound, CombatantState};
use crate::companion;
use crate::content::{self, PricingDef};
use crate::contracts;
use crate::custom_captain::{self, CustomCaptainSpec};
use crate::duel::{self, DuelOutcome};
use crate::economy::{self, TradeReceipt};
use crate::encounter::{self, BoardingOutcome, EncounterState};
use crate::error::SimError;
use crate::fleet;
use crate::infrastructure::{self, dry_dock_service};
use crate::injuries;
use crate::loot;
use crate::memory;
use crate::merchant::merchant_inventory;
use crate::model::{
    ActiveContract, Armor, CargoItem, Consequence, Contract, ContractBoard, ContractOutcome,
    InfrastructureRecord, Injury, InstalledUpgrade, NarrativeState, Officer, PendingDuel,
    PirateEncounterRecord, VoyageStatus, Weapon, World,
};
use crate::naval::{self, NavalRound};
use crate::pyrand::PyRandom;
use crate::reputation::{self, record_trade_outcome};
use crate::save::{self, LoadedGame};
use crate::ship::{self, wage_bill};
use crate::skills;
use crate::training;
use crate::util::py_trunc;
use crate::voyage::{self, sail_lanes, SailLane, VoyageEvent};
use crate::weapon_provenance;
use crate::weapon_quality;
use crate::world::{new_game, new_game_with_def};

/// One turn of [`Session::advance`].
#[derive(Debug, Clone)]
pub struct Turn {
    pub events: Vec<VoyageEvent>,
    pub shocks: Vec<String>,
    /// Contracts that expired on this day. Empty when nothing lapsed.
    pub contracts: Vec<ContractOutcome>,
    /// Infrastructure, credit, and injury-heal messages from this day.
    pub notes: Vec<String>,
    /// A storm or route event sank the ship today (no encounter step).
    pub sink: Option<SinkOutcome>,
}

/// Silver, loot, standing, and companion lines from [`Session::spare`] or
/// [`Session::take_all`].
///
/// The duel purse is `silver_delta`. Loot silver is only in `loot` and
/// `loot_messages`. Companion lines are the flavors and departure text the
/// sim already produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VictoryReceipt {
    pub spared: bool,
    pub silver_delta: i64,
    pub loot: Vec<loot::LootDrop>,
    pub loot_messages: Vec<String>,
    pub standing_delta: i64,
    pub faction_id: String,
    pub enemy_captain_id: String,
    pub enemy_captain_name: String,
    pub reactions: Vec<(String, i64, String)>,
    pub departures: Vec<companion::DepartureEvent>,
}

/// A sale, plus any contracts that sale completed.
///
/// Python `GameSession.sell` credits delivery and resolves fulfilled
/// contracts in the same call. The silver is already on the captain.
#[derive(Debug, Clone)]
pub struct Sale {
    pub receipt: TradeReceipt,
    pub contracts: Vec<ContractOutcome>,
}

/// One step of the approach, naval, boarding, or personal-fight machine.
#[derive(Debug, Clone, Default)]
pub struct EncounterStep {
    pub kind: String,
    pub phase: String,
    pub message: String,
    pub choice: String,
    pub success: bool,
    pub escaped: bool,
    pub hull_damage: i64,
    pub enemy_captain_id: String,
    pub enemy_captain_name: String,
    pub enemy_strength: i64,
    pub turn: i64,
    pub player_action: String,
    pub enemy_action: String,
    pub player_hull_delta: i64,
    pub enemy_hull_delta: i64,
    pub player_crew_delta: i64,
    pub enemy_crew_delta: i64,
    pub boarding_progress: i64,
    pub boarding_threshold: i64,
    pub enemy_sunk: bool,
    pub player_sunk: bool,
    pub boarding_triggered: bool,
    pub flavor: String,
    pub player_hull: i64,
    pub enemy_hull: i64,
    pub player_crew: i64,
    pub enemy_crew: i64,
    pub player_crew_lost: i64,
    pub enemy_crew_lost: i64,
    pub player_advantage: bool,
    pub damage_to_opponent: i64,
    pub damage_to_player: i64,
    pub player_hp: i64,
    pub opponent_hp: i64,
    pub player_stamina_delta: i64,
    pub opponent_stamina_delta: i64,
    pub player_won: bool,
    pub draw: bool,
    pub injury: String,
    pub opponent_injury: String,
    pub style_effect: String,
    pub prize_ok: bool,
    pub prize_reason: String,
    pub player_stamina: i64,
    pub player_stamina_max: i64,
    /// Sinking: the port the wreck was towed to (empty when not towed).
    pub towed_to: String,
    /// Sinking: silver lost with the wreck.
    pub sink_silver_lost: i64,
    /// Sinking: units lost per good, in cargo-list order.
    pub sink_cargo_lost: Vec<(String, i64)>,
    /// Sinking: hull after the tow's floor.
    pub hull_after: i64,
    /// Sinking: silver insurance paid for the wreck's goods.
    pub sink_claims_paid: i64,
    /// Sinking: `fight`, `parting_shot`, `storm`, `pirates` or `event`.
    pub sink_cause: String,
    /// Sinking: the voyage's destination before the tow.
    pub sink_planned_destination: String,
    /// Sinking: the tow's arrival lines (expired policies, settled fees).
    pub sink_notes: Vec<String>,
}

/// What [`Session::sink_and_tow`] did: the step fields of a fight sinking,
/// and the day's [`Turn::sink`] for a storm or route-event sinking.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SinkOutcome {
    /// `fight`, `parting_shot`, `storm`, `pirates` or `event`.
    pub cause: String,
    /// The tow port id; empty when the ship was not at sea.
    pub towed_to: String,
    /// The voyage's destination before the tow.
    pub planned_destination: String,
    pub silver_lost: i64,
    /// Units lost per good, in first-appearance order.
    pub cargo_lost: Vec<(String, i64)>,
    /// Silver cargo insurance paid at the tow port.
    pub claims_paid: i64,
    pub hull_after: i64,
    /// The sim log line(s): the wreck line, then the claim line when paid.
    pub message: String,
    /// The tow's arrival lines: expired voyage policies and settled
    /// deferred fees, in that order.
    pub notes: Vec<String>,
}

/// Takes a wreck's cargo: per good, three quarters of its total across its
/// lots, rounded down, from the oldest lots first (`acquired_day`, then list
/// order). Each lot's cost basis falls pro rata. Returns `(good, lost,
/// cost basis lost)` in first-appearance order; empty lots are removed.
pub fn sink_cargo(cargo: &mut Vec<CargoItem>) -> Vec<(String, i64, i64)> {
    let mut goods: Vec<String> = Vec::new();
    for item in cargo.iter() {
        if !goods.contains(&item.good_id) {
            goods.push(item.good_id.clone());
        }
    }
    let mut lost = Vec::new();
    for good in goods {
        let total: i64 = cargo
            .iter()
            .filter(|item| item.good_id == good)
            .map(|item| 0.max(item.quantity))
            .sum();
        let mut remaining = sink_stack_loss(total);
        if remaining == 0 {
            continue;
        }
        let taken = remaining;
        let mut lots: Vec<usize> = (0..cargo.len())
            .filter(|&i| cargo[i].good_id == good)
            .collect();
        lots.sort_by_key(|&i| (cargo[i].acquired_day, i));
        let mut basis_lost = 0;
        for i in lots {
            if remaining == 0 {
                break;
            }
            let lot = &mut cargo[i];
            let take = remaining.min(0.max(lot.quantity));
            if take == 0 {
                continue;
            }
            let cut = lot.cost_basis * take / lot.quantity;
            lot.cost_basis -= cut;
            lot.quantity -= take;
            basis_lost += cut;
            remaining -= take;
        }
        lost.push((good, taken, basis_lost));
    }
    cargo.retain(|item| item.quantity > 0);
    lost
}

/// Silver a sinking takes: 30%, rounded down, no cap.
pub fn sink_silver_loss(silver: i64) -> i64 {
    0.max(silver) * 3 / 10
}

/// Units a sinking takes from one stack: three quarters, rounded down.
pub fn sink_stack_loss(quantity: i64) -> i64 {
    0.max(quantity) * 3 / 4
}

/// The worst single storm a ship of this class takes, from the storm table
/// and the template's storm resistance.
pub fn worst_storm_damage(template_id: &str) -> i64 {
    let resist = content::content()
        .ship(template_id)
        .map_or(0.0, |def| def.storm_resist);
    voyage::storm_damage(voyage::STORM_RAW_MAX, resist)
}

/// The worst single route pirate event a ship of this class takes.
pub fn worst_route_pirate_damage(template_id: &str) -> i64 {
    let resist = content::content()
        .ship(template_id)
        .map_or(0.0, |def| def.storm_resist);
    voyage::route_pirate_damage(voyage::ROUTE_PIRATE_RAW_MAX, resist)
}

/// The hull a towed wreck is raised to: one more than the worst single storm
/// or route pirate event its class can take, so it reaches its next port
/// through one, but not enough to ride out a fight. Per class from the
/// template's storm resistance (upgrades not counted): sloop 19, cutter 16,
/// brigantine 13, galleon 9, man-of-war 8.
pub fn sink_hull_floor(template_id: &str) -> i64 {
    1.max(worst_storm_damage(template_id).max(worst_route_pirate_damage(template_id)) + 1)
}

/// `Your ship goes down - towed to {Port} - lost {S} silver and {C} cargo.`
/// A storm reads `The storm breaks your ship`, a pirate route event
/// `Pirates hole your ship`. Zero terms are left out; with both zero the
/// lost clause goes.
pub fn sink_message(cause: &str, port: &str, silver: i64, cargo: &[(String, i64)]) -> String {
    let units: i64 = cargo.iter().map(|(_, qty)| qty).sum();
    let mut line = match cause {
        "storm" => "The storm breaks your ship",
        "pirates" => "Pirates hole your ship",
        _ => "Your ship goes down",
    }
    .to_string();
    if !port.is_empty() {
        line.push_str(&format!(" - towed to {port}"));
    }
    let lost = match (silver > 0, units > 0) {
        (true, true) => format!(" - lost {silver} silver and {units} cargo"),
        (true, false) => format!(" - lost {silver} silver"),
        (false, true) => format!(" - lost {units} cargo"),
        (false, false) => String::new(),
    };
    line.push_str(&lost);
    line.push('.');
    line
}

/// The nearer end of the voyage by route distance remaining; a tie (and
/// progress 0) goes back to the origin.
pub fn sink_tow_port(voyage: &crate::model::Voyage) -> String {
    let back = voyage.progress;
    let on = voyage.distance - voyage.progress;
    if on < back {
        voyage.destination_id.clone()
    } else {
        voyage.origin_id.clone()
    }
}

/// Encounter returned by [`Session::tick_sea_captain_agency`].
/// One playable game.
#[derive(Debug, Clone)]
pub struct Session {
    world: World,
    rng: PyRandom,
    trade_seq: u64,
    books: HouseBooks,
    receipts: Vec<TradeReceipt>,
    run_id: String,
    board: ContractBoard,
    encounter: Option<EncounterState>,
    player_combat: Option<CombatantState>,
    opponent_combat: Option<CombatantState>,
    infra: InfrastructureRecord,
    /// Personal-combat win is waiting on spare or take-all.
    pending_victory: bool,
    narrative: NarrativeState,
    oracle_compat: bool,
    /// [`Session::load`] found the slot damaged and read its backup.
    loaded_from_backup: bool,
    /// A new game that has not traded, taken on or lost a companion, or ended
    /// a day: its shelves still carry the prices it opened with.
    at_opening_prices: bool,
}

impl Session {
    /// Start a game. `seed` matches `random.Random(seed)` for every `i128`.
    ///
    /// `starting_port` overrides the captain's home port. `None` uses the
    /// archetype home.
    pub fn new(
        captain_name: &str,
        captain_type: &str,
        seed: i128,
        starting_port: Option<&str>,
    ) -> Result<Self, SimError> {
        Ok(Self::open(new_game(
            captain_name,
            captain_type,
            seed,
            starting_port,
        )?))
    }

    /// Start from a custom captain spec.
    ///
    /// Python validates, builds the template, registers it, then calls
    /// `GameSession.new(..., captain_type="custom")` (`app/cli.py` line 286).
    /// Validation failures use the same sentences, joined by newlines in the
    /// order `validate_spec` returns them. `starting_port` overrides the
    /// spec's home port the way `new_game` does.
    pub fn new_custom(
        spec: &CustomCaptainSpec,
        seed: i128,
        starting_port: Option<&str>,
    ) -> Result<Self, SimError> {
        let errors = custom_captain::validate_spec(spec);
        if !errors.is_empty() {
            return Err(SimError::Sentence(errors.join("\n")));
        }
        let template = custom_captain::build_custom_template(spec);
        let def = template.to_captain_def();
        let world = new_game_with_def(&spec.name, &def, seed, starting_port, true)?;
        Ok(Self::open(world))
    }

    fn open(world: World) -> Self {
        let rng = PyRandom::from_seed(world.seed);
        let run_id = format!("run-{}", world.seed);
        let mut session = Self {
            world,
            rng,
            trade_seq: 0,
            books: HouseBooks::default(),
            receipts: Vec::new(),
            run_id,
            board: ContractBoard::default(),
            encounter: None,
            player_combat: None,
            opponent_combat: None,
            infra: InfrastructureRecord::default(),
            pending_victory: false,
            narrative: NarrativeState::default(),
            oracle_compat: false,
            loaded_from_backup: false,
            at_opening_prices: true,
        };
        session.refresh_new_game_board();
        session.open_shelves();
        session
    }

    /// Choose the rules this game runs under: the shipped rules (`false`, the
    /// default) or the Python-compatible ones the parity scripts check.
    ///
    /// On a new game that has not yet traded or ended a day, this also sets
    /// the opening prices the way those rules have them. See
    /// [`Session::open_shelves`].
    pub fn set_oracle_compat(&mut self, oracle_compat: bool) {
        self.oracle_compat = oracle_compat;
        if self.at_opening_prices {
            self.open_shelves();
        }
        // The books count credit debt against wealth under one set of rules
        // and not under the other.
        self.project_books();
    }

    /// Price a new game's shelves for the rules it runs under.
    ///
    /// Python opens every market without the captain's price terms and
    /// applies them port by port at the first trade, or everywhere at the
    /// first day's end. Until then its shelves show prices the captain is not
    /// charged. The shipped rules show the captain's own prices, under the
    /// scarcity ceiling, from the first day, so the price on a shelf is always
    /// what one unit costs.
    fn open_shelves(&mut self) {
        if self.oracle_compat {
            for port in &mut self.world.ports {
                economy::recalculate_prices(port, None);
            }
        } else {
            reprice_all(&mut self.world, true);
        }
    }

    pub fn is_oracle_compat(&self) -> bool {
        self.oracle_compat
    }

    /// Write this game to a JSON slot under `base_path/saves`: the Python
    /// version-12 shape, or version 13 once a counting-house account is open.
    ///
    /// Silver is clamped at zero first, matching `GameSession._save`. The
    /// MT19937 state is not written. `trade_seq` is the length of the ledger.
    ///
    /// The slot being replaced is kept as `<slot>.json.bak` when it still
    /// reads as a save. A damaged slot is not copied, so it cannot overwrite
    /// the last good backup. A custom captain's template is written under
    /// `custom_captain`, a key the Python game ignores.
    pub fn save(&mut self, base_path: impl AsRef<Path>, slot: &str) -> Result<PathBuf, SimError> {
        if self.world.captain.silver < 0 {
            self.world.captain.silver = 0;
        }
        save::write_save(
            base_path.as_ref(),
            slot,
            &self.world,
            &self.receipts,
            &self.run_id,
            &self.books,
            &self.board,
            save::LiveEncounter {
                encounter: self.encounter.as_ref(),
                player: self.player_combat.as_ref(),
                opponent: self.opponent_combat.as_ref(),
                pending_victory: self.pending_victory,
            },
            &self.infra,
            &self.narrative,
        )
    }

    /// Load a JSON slot, version 1 to 13.
    ///
    /// `Ok(None)` means there is no such slot. A damaged slot is read from
    /// `<slot>.json.bak` when that backup is sound, and
    /// [`Session::loaded_from_backup`] is then true. With no sound backup the
    /// error is [`SimError::SaveCorrupt`]. Python's `load_game` returns `None`
    /// for a damaged file and keeps no backup; this is a deliberate difference,
    /// so that a player is never told a damaged game does not exist.
    ///
    /// A newer version or a broken migration chain returns the Python
    /// `SaveVersionError` text, and the backup is not tried.
    ///
    /// The RNG is reseeded with `Random(seed + day)`, as `GameSession.load`
    /// does, and that is intended: the generator state is not in the file. Two
    /// things follow. Loading the same slot twice gives the same draws, so a
    /// reload replays the day rather than rolling it again. And a loaded game
    /// does not continue the stream of the game that was saved, so the two
    /// differ from the first random draw on.
    ///
    /// Prices are recalculated with the captain's modifiers, matching
    /// `GameSession.load`. A custom captain's template comes back from the
    /// `custom_captain` key. A save without that key, which is every Python
    /// save, loads with no template and reprices as the merchant.
    pub fn load(base_path: impl AsRef<Path>, slot: &str) -> Result<Option<Self>, SimError> {
        let Some(loaded) = save::read_save(base_path.as_ref(), slot)? else {
            return Ok(None);
        };
        Ok(Some(Self::from_loaded(loaded)?))
    }

    /// Save slots under `base_path/saves`, peeked the way `list_save_slots` does.
    ///
    /// Missing directories are an empty list. The files are not migrated and
    /// the version stays whatever is on disk.
    pub fn list_saves(base_path: impl AsRef<Path>) -> Vec<save::SaveSlotSummary> {
        save::list_save_slots(base_path.as_ref())
    }

    /// Catalog captains in Python roster order. Custom creation is
    /// [`Session::new_custom`], not a row in this list.
    pub fn starting_captains() -> Vec<custom_captain::StartingCaptain> {
        custom_captain::starting_captains()
    }

    /// Regions, ports, blocs, factions, and mentors a custom spec may name.
    pub fn custom_captain_options() -> custom_captain::CustomCaptainOptions {
        custom_captain::custom_captain_options()
    }

    fn from_loaded(loaded: LoadedGame) -> Result<Self, SimError> {
        let rng_seed = loaded
            .world
            .seed
            .checked_add(i128::from(loaded.world.day))
            .ok_or(SimError::SaveCorrupt)?;
        let trade_seq = loaded.receipts.len() as u64;
        let mut session = Self {
            world: loaded.world,
            rng: PyRandom::from_seed(rng_seed),
            trade_seq,
            books: loaded.books,
            receipts: loaded.receipts,
            run_id: loaded.run_id,
            board: loaded.board,
            encounter: loaded.encounter,
            player_combat: loaded.player_combat,
            opponent_combat: loaded.opponent_combat,
            infra: loaded.infra,
            pending_victory: loaded.pending_victory,
            narrative: loaded.narrative,
            oracle_compat: false,
            loaded_from_backup: loaded.loaded_from_backup,
            at_opening_prices: false,
        };
        reprice_all(&mut session.world, true);
        session.project_books();
        Ok(session)
    }

    /// True when [`Session::load`] found the slot damaged and read
    /// `<slot>.json.bak` instead. The game is then the one before the last
    /// save, so a caller should tell the player. It stays true for the life of
    /// this session. The next [`Session::save`] writes a sound slot and leaves
    /// the backup that was just read in place.
    pub fn loaded_from_backup(&self) -> bool {
        self.loaded_from_backup
    }

    /// Make a game that was just loaded answer as Python's `GameSession.load`
    /// does.
    ///
    /// Python keeps no custom template in a save, so a custom captain it loads
    /// trades at merchant prices. It has no scarcity ceiling, so its prices
    /// for a nearly empty shelf are higher than the shipped ones. And it
    /// counts silver drawn on a credit line as the captain's own. The parity
    /// loader ([`crate::script::load_snapshot`] and an unmarked script's
    /// `load`) calls this so its snapshot still compares equal to Python's.
    /// The game itself never does.
    pub(crate) fn load_as_python_does(&mut self) {
        self.world.custom_captain = None;
        reprice_all(&mut self.world, false);
        self.books.credit_owed = 0;
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    /// Beats that have fired. Save writes this as `narrative`.
    pub fn narrative(&self) -> &NarrativeState {
        &self.narrative
    }

    /// Warehouses, brokers, licenses, policies, claims, and credit.
    pub fn infrastructure(&self) -> &InfrastructureRecord {
        &self.infra
    }

    /// Install a record and project it onto the house books.
    ///
    /// Purchases go through [`Session::buy_infrastructure`],
    /// [`Session::take_credit`], and [`Session::buy_insurance`]. Load uses
    /// this after reading a version-12 `infrastructure` object.
    pub fn adopt_infrastructure(&mut self, infra: InfrastructureRecord) {
        self.infra = infra;
        self.project_books();
    }

    /// Spare/take-all is waiting on a personal-combat win.
    pub fn pending_victory(&self) -> bool {
        self.pending_victory
    }

    /// Offers, accepted work, and resolved outcomes. Save writes this board.
    /// Breaches are stored here and serialized as `captain.breach_records`.
    pub fn board(&self) -> &ContractBoard {
        &self.board
    }

    pub fn trade_seq(&self) -> u64 {
        self.trade_seq
    }

    /// Receipts in ledger order. `trade_seq` is this length after a load.
    pub fn receipts(&self) -> &[TradeReceipt] {
        &self.receipts
    }

    /// `run-{seed}`, matching `GameSession.new`.
    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    /// Ledger and the contract/infrastructure records victory reads.
    pub fn books(&self) -> &HouseBooks {
        &self.books
    }

    /// Mutable books for systems that grant licenses, warehouses, brokers,
    /// policies, or credit. Trade receipts update the ledger. A fulfilled
    /// contract is written by the settlement shared by [`Session::sell`] and
    /// [`Session::complete_contract`].
    pub fn books_mut(&mut self) -> &mut HouseBooks {
        &mut self.books
    }

    pub fn sail_lanes(&self) -> Vec<SailLane> {
        sail_lanes(&self.world)
    }

    /// The four victory paths, highest candidate strength first.
    pub fn victory(&self) -> Vec<VictoryPathStatus> {
        campaign::compute_victory_progress(&self.world, &self.books)
    }

    pub fn quote_buy(&self, good_id: &str, qty: i64) -> Option<(i64, i64)> {
        let port_id = current_port_id(&self.world)?;
        let port = self.world.port(port_id)?;
        let mods = pricing(&self.world);
        economy::quote_buy(port, good_id, qty, Some(&mods))
    }

    pub fn quote_sell(&self, good_id: &str, qty: i64) -> Option<(i64, i64)> {
        let port_id = current_port_id(&self.world)?;
        let port = self.world.port(port_id)?;
        let mods = pricing(&self.world);
        economy::quote_sell(&self.world.captain, port, good_id, qty, Some(&mods))
    }

    pub fn buy(&mut self, good_id: &str, qty: i64) -> Result<TradeReceipt, SimError> {
        let Some(port_id) = current_port_id(&self.world).map(str::to_string) else {
            return Err(SimError::NotDocked);
        };
        let mods = pricing(&self.world);
        let curve = if self.oracle_compat {
            None
        } else {
            Some(&mods)
        };
        let seq = self.trade_seq;
        let receipt = {
            let world = &mut self.world;
            let port = world
                .ports
                .iter_mut()
                .find(|port| port.id == port_id)
                .ok_or(SimError::NotDocked)?;
            economy::execute_buy_order(&mut world.captain, port, good_id, qty, seq, curve)?
        };
        self.at_opening_prices = false;
        record_receipt(self, &receipt);
        if content::content()
            .good(good_id)
            .is_some_and(|good| good.category == "contraband")
        {
            companion::apply_morale_trigger(&mut self.world.captain, "contraband_trade");
            companion::check_departures(&mut self.world.captain);
        }
        let mods = pricing(&self.world);
        if let Some(port) = self.world.port_mut(&port_id) {
            economy::recalculate_prices_ext(port, Some(&mods), !self.oracle_compat);
        }
        Ok(receipt)
    }

    pub fn sell(&mut self, good_id: &str, qty: i64) -> Result<Sale, SimError> {
        let Some(port_id) = current_port_id(&self.world).map(str::to_string) else {
            return Err(SimError::NotDocked);
        };
        let (flood_before, stock_target, region) = {
            let port = self.world.port(&port_id).ok_or(SimError::NotDocked)?;
            let slot = port.slot(good_id);
            (
                slot.map(|slot| slot.flood_penalty).unwrap_or(0.0),
                slot.map(|slot| slot.stock_target).unwrap_or(50),
                port.region.clone(),
            )
        };
        let (source_port, source_region) = self
            .world
            .captain
            .cargo
            .iter()
            .find(|item| item.good_id == good_id)
            .map(|item| (item.acquired_port.clone(), item.acquired_region.clone()))
            .unwrap_or_default();
        let pre_sale_basis = economy::estimate_cost_basis(&self.world.captain, good_id, qty);
        let mods = pricing(&self.world);
        let curve = if self.oracle_compat {
            None
        } else {
            Some(&mods)
        };
        let seq = self.trade_seq;
        let (receipt, slices) = {
            let world = &mut self.world;
            let port = world
                .ports
                .iter_mut()
                .find(|port| port.id == port_id)
                .ok_or(SimError::NotDocked)?;
            economy::execute_sell_order(&mut world.captain, port, good_id, qty, seq, curve)?
        };
        self.at_opening_prices = false;
        record_receipt(self, &receipt);
        // What the units sold cost. Python estimates it from the hold as it
        // stands after the sale, which falls back to the good's base price
        // once the hold is empty, so a sale at a loss could be recorded as a
        // profit. The shipped rules read the cost the sale itself gave up.
        let cost_basis = if self.oracle_compat {
            economy::estimate_cost_basis(&self.world.captain, good_id, receipt.quantity)
        } else {
            slices.iter().fold(0i64, |sum, slice| {
                sum.saturating_add(slice.cost_basis.max(0))
            })
        };
        let margin_pct = if cost_basis > 0 {
            (receipt.total_price - cost_basis) as f64 / cost_basis.max(1) as f64 * 100.0
        } else {
            50.0
        };
        let category = content::content()
            .good(good_id)
            .map(|good| good.category.as_str())
            .unwrap_or("commodity");
        record_trade_outcome(
            &mut self.world.captain.standing,
            &self.world.captain.captain_type,
            self.world.day,
            &port_id,
            &region,
            good_id,
            category,
            receipt.quantity,
            margin_pct,
            stock_target,
            flood_before,
        );
        if category == "contraband" {
            companion::apply_morale_trigger(&mut self.world.captain, "contraband_trade");
        }
        if receipt.total_price < pre_sale_basis {
            companion::apply_morale_trigger(&mut self.world.captain, "losing_trade");
        } else if receipt.total_price > pre_sale_basis {
            companion::apply_morale_trigger(&mut self.world.captain, "profitable_trade");
        }
        companion::check_departures(&mut self.world.captain);
        let mut credited = Vec::new();
        if slices.is_empty() {
            credited.extend(contracts::check_delivery(
                &mut self.board,
                &port_id,
                good_id,
                receipt.quantity,
                &source_port,
                &source_region,
            ));
        } else {
            for slice in &slices {
                credited.extend(contracts::check_delivery(
                    &mut self.board,
                    &port_id,
                    good_id,
                    slice.quantity,
                    &slice.acquired_port,
                    &slice.acquired_region,
                ));
            }
        }
        let contracts = if credited.is_empty() {
            Vec::new()
        } else {
            self.settle_fulfilled()
        };
        let mods = pricing(&self.world);
        if let Some(port) = self.world.port_mut(&port_id) {
            economy::recalculate_prices_ext(port, Some(&mods), !self.oracle_compat);
        }
        self.evaluate_narrative(&[]);
        Ok(Sale { receipt, contracts })
    }

    pub fn depart(&mut self, destination_id: &str) -> Result<(), SimError> {
        voyage::depart(&mut self.world, destination_id, false)
    }

    /// Hire crew at the current port. `role` defaults to `"sailor"` when empty.
    ///
    /// Sailors cost `port.crew_cost`. Specialists cost `wage * 10` and receive
    /// a region-flavored name and trait, matching `GameSession.hire_crew`.
    pub fn hire_crew(&mut self, count: i64, role: &str) -> Result<(), SimError> {
        let role = if role.is_empty() { "sailor" } else { role };
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or(SimError::MustBeDockedToHire)?;
        let (crew_cost, region) = {
            let port = self
                .world
                .port(&port_id)
                .ok_or(SimError::MustBeDockedToHire)?;
            (port.crew_cost, port.region.clone())
        };
        if count <= 0 {
            return Err(SimError::QuantityMustBeAPositiveNumber);
        }
        let ship = self.world.captain.ship.as_ref().ok_or(SimError::NoShip)?;
        let space = ship::resolve_crew_max(ship) - ship.crew;
        if space <= 0 {
            return Err(SimError::CrewFull);
        }
        let spec = role_spec(&role.to_lowercase())
            .ok_or_else(|| SimError::UnknownRole(role.to_string()))?;
        let mut count = count;
        if let Some(max) = spec.max_per_ship {
            let current = role_count(ship, spec.role);
            let avail = max - current;
            if avail <= 0 {
                return Err(SimError::RoleMaximum {
                    name: spec.name.to_string(),
                    max,
                });
            }
            count = count.min(avail);
        }
        count = count.min(space);
        let cost_per = if spec.role == "sailor" {
            crew_cost
        } else {
            spec.wage * 10
        };
        let cost = count.saturating_mul(cost_per);
        if cost > self.world.captain.silver {
            return Err(SimError::NeedCrewSilver {
                cost,
                count,
                name: spec.name.to_string(),
                each: cost_per,
                have: self.world.captain.silver,
            });
        }
        self.world.captain.silver -= cost;
        let ship = self.world.captain.ship.as_mut().ok_or(SimError::NoShip)?;
        let current = role_count(ship, spec.role);
        set_role_count(ship, spec.role, current + count);
        ship.sync_crew();
        if spec.role != "sailor" {
            for _ in 0..count {
                ship.officers.push(Officer {
                    name: officer_name(&region, &mut self.rng),
                    role: spec.role.to_string(),
                    origin_port: port_id.clone(),
                    trait_name: officer_trait(&mut self.rng),
                });
            }
        }
        Ok(())
    }

    /// Buy `days` of provisions at the current port.
    ///
    /// Cost per day is `max(1, int(provision_cost * service_modifier))`.
    pub fn provision(&mut self, days: i64) -> Result<(), SimError> {
        if days <= 0 {
            return Err(SimError::QuantityMustBeAPositiveNumber);
        }
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or(SimError::MustBeDockedToProvision)?;
        let provision_cost = self
            .world
            .port(&port_id)
            .ok_or(SimError::MustBeDockedToProvision)?
            .provision_cost;
        let mult = reputation::service_modifier(&self.world.captain.standing, &port_id);
        let per_day = 1.max(py_trunc(provision_cost as f64 * mult));
        let cost = days.saturating_mul(per_day);
        if cost > self.world.captain.silver {
            return Err(SimError::NeedProvisions {
                cost,
                days,
                per_day,
                have: self.world.captain.silver,
            });
        }
        self.world.captain.silver -= cost;
        self.world.captain.provisions = self.world.captain.provisions.saturating_add(days);
        Ok(())
    }

    /// Work the docks for a day. Returns silver earned (3 to 5).
    ///
    /// This is `GameSession.work`: one `randint(3, 5)` on the session RNG,
    /// then `captain.day` is copied onto `world.day`. Markets, provisions,
    /// wages, and reputation do not tick.
    pub fn work(&mut self) -> Result<i64, SimError> {
        if current_port_id(&self.world).is_none() {
            return Err(SimError::MustBeDockedToWork);
        }
        let earned = economy::work_docks(&mut self.world.captain, &mut self.rng);
        self.world.day = self.world.captain.day;
        Ok(earned)
    }

    /// Hunt or forage. `GameSession.hunt` (`session.py` line 1335).
    ///
    /// At sea when the voyage is `at_sea`, otherwise in port. Applies the
    /// yield from [`crate::hunting::hunt`] and copies `captain.day` onto
    /// `world.day`. Markets, wages, and provisions do not tick.
    pub fn hunt(&mut self) -> Result<crate::hunting::HuntResult, SimError> {
        let at_sea = self.world.voyage.status == VoyageStatus::AtSea;
        let location = if at_sea { "sea" } else { "port" };
        if at_sea {
            if let Some(ship) = self.world.captain.ship.as_ref() {
                if ship.morale < 20 {
                    return Err(SimError::Sentence(
                        "Crew morale too low for hunting at sea (need 20+).".into(),
                    ));
                }
            }
        }
        let crew_count = self
            .world
            .captain
            .ship
            .as_ref()
            .map(|ship| ship.crew)
            .unwrap_or(1);
        let result =
            crate::hunting::hunt(&mut self.world.captain, location, crew_count, &mut self.rng);
        self.world.day = self.world.captain.day;
        if result.success {
            if result.provisions_gained > 0 {
                self.world.captain.provisions = self
                    .world
                    .captain
                    .provisions
                    .saturating_add(result.provisions_gained);
            }
            if result.pelts_gained > 0 {
                if let Some(existing) = self
                    .world
                    .captain
                    .cargo
                    .iter_mut()
                    .find(|item| item.good_id == "pelts")
                {
                    existing.quantity = existing.quantity.saturating_add(result.pelts_gained);
                } else {
                    let acquired_port = current_port_id(&self.world).unwrap_or("").to_string();
                    let acquired_day = self.world.captain.day;
                    self.world.captain.cargo.push(CargoItem {
                        good_id: "pelts".to_string(),
                        quantity: result.pelts_gained,
                        cost_basis: 0,
                        acquired_port,
                        acquired_region: String::new(),
                        acquired_day,
                    });
                }
            }
            if result.silver_gained > 0 {
                self.world.captain.silver = self
                    .world
                    .captain
                    .silver
                    .saturating_add(result.silver_gained);
            }
        }
        if result.crew_lost > 0 {
            if let Some(ship) = self.world.captain.ship.as_mut() {
                naval::apply_crew_casualties(ship, result.crew_lost, 1);
            }
            companion::apply_morale_trigger(&mut self.world.captain, "crew_killed");
        }
        if result.hull_damage > 0 {
            if let Some(ship) = self.world.captain.ship.as_mut() {
                ship.hull = 1.max(ship.hull - result.hull_damage);
            }
        }
        if result.morale_cost > 0 {
            if let Some(ship) = self.world.captain.ship.as_mut() {
                ship.morale = 0.max(ship.morale - result.morale_cost);
            }
        }
        Ok(result)
    }

    /// `generate_bounty_board` on the session RNG. Listing does not save the board.
    pub fn bounty_board(&mut self) -> Vec<crate::bounty::BountyTarget> {
        crate::bounty::generate_bounty_board(&self.world.captain_memories, &mut self.rng, 3)
    }

    /// `accept_bounty` (`engine/bounty.py` line 120). The CLI saves after a success.
    pub fn accept_bounty(&mut self, target_id: &str) -> Result<(), SimError> {
        crate::bounty::accept_bounty(&mut self.world.captain, target_id).map_err(SimError::Sentence)
    }

    /// `GameSession.hunt_bounty_cmd` (`session.py` line 1402).
    ///
    /// Spawns the locked encounter, writes `pending_duel`, and keeps the
    /// encounter on the session so a later `encounter` command does not re-roll.
    pub fn hunt_bounty(&mut self, target_id: &str) -> Result<EncounterState, SimError> {
        if let Some(ship) = self.world.captain.ship.as_ref() {
            let floor = sink_hull_floor(&ship.template_id);
            if ship.hull <= floor {
                return Err(SimError::HullTooLowToHunt {
                    need: floor + 1,
                    have: ship.hull,
                });
            }
        }
        let enc = crate::bounty::hunt_bounty(&self.world, target_id, &mut self.rng)
            .map_err(SimError::Sentence)?;
        self.world.pending_duel = Some(PendingDuel {
            captain_id: enc.enemy_captain_id.clone(),
            captain_name: enc.enemy_captain_name.clone(),
            faction_id: enc.enemy_faction_id.clone(),
            personality: enc.enemy_personality.clone(),
            strength: enc.enemy_strength,
            region: enc.enemy_region.clone(),
        });
        self.encounter = Some(enc.clone());
        self.player_combat = None;
        self.opponent_combat = None;
        self.pending_victory = false;
        Ok(enc)
    }

    /// The silver a claim of a bounty with this table reward pays this captain:
    /// the table reward times the template's `bounty_reward_mult`. Cards and
    /// notices show this, so a hunter sees what the claim will pay.
    ///
    /// This is the one place the multiplier is read: `claim_bounty` and every
    /// card that shows a reward go through it.
    pub fn bounty_payout(&self, table_reward: i64) -> i64 {
        crate::bounty::paid_reward(table_reward, self.bounty_reward_mult())
    }

    fn bounty_reward_mult(&self) -> f64 {
        crate::custom_captain::captain_template(&self.world).bounty_reward_mult
    }

    /// `claim_bounty` (`engine/bounty.py` line 165). Pays the table reward.
    pub fn claim_bounty(&mut self, target_id: &str) -> Result<i64, SimError> {
        let reward_mult = self.bounty_reward_mult();
        crate::bounty::claim_bounty(
            &mut self.world.captain,
            &self.world.captain_memories,
            target_id,
            reward_mult,
        )
        .map_err(SimError::Sentence)
    }

    /// Assign `captain.wanted_level`.
    ///
    /// `GameSession.advance` and `abandon_contract_cmd` omit the captain, so
    /// play never writes this field. The voyage bounty-hunter check still
    /// reads it. The parity script uses this assignment to reach that check.
    pub fn set_wanted_level(&mut self, level: i64) {
        self.world.captain.wanted_level = level;
    }

    /// Fight the pending pirate with the given stances (`portlight duel`).
    ///
    /// Clears the challenge and applies `silver_delta`.
    pub fn duel(&mut self, stances: &[String]) -> Result<DuelOutcome, SimError> {
        if self.world.pending_duel.is_none() {
            return Err(SimError::NoPendingDuel);
        }
        let mut parsed = Vec::with_capacity(stances.len());
        for stance in stances {
            let stance = stance.trim().to_lowercase();
            if !matches!(stance.as_str(), "thrust" | "slash" | "parry") {
                return Err(SimError::InvalidStance(stance));
            }
            parsed.push(stance);
        }
        if parsed.len() < 3 {
            return Err(SimError::TooFewStances);
        }
        self.finish_duel(parsed)
    }

    /// `GameSession._resolve_pending_duel`: five random stances, then the same
    /// silver and clear as [`Session::duel`].
    pub fn resolve_pending_duel(&mut self) -> Result<DuelOutcome, SimError> {
        if self.world.pending_duel.is_none() {
            return Err(SimError::NoPendingDuel);
        }
        let stances = duel::auto_stances(&mut self.rng);
        self.finish_duel(stances)
    }

    /// Pay off the pending pirate challenge to clear `pending_duel` without fighting.
    pub fn pay_off_duel(&mut self) -> Result<i64, SimError> {
        let pending = self
            .world
            .pending_duel
            .clone()
            .ok_or(SimError::NoPendingDuel)?;
        let cost = 15 + pending.strength.max(1) * 5;
        if self.world.captain.silver < cost {
            return Err(SimError::NeedSilver {
                need: cost,
                have: self.world.captain.silver,
            });
        }
        self.world.captain.silver -= cost;
        self.world.captain.encounters.push(PirateEncounterRecord {
            captain_id: pending.captain_id,
            faction_id: pending.faction_id,
            day: self.world.day,
            outcome: "pay_off".to_string(),
            region: pending.region,
        });
        self.world.pending_duel = None;
        Ok(cost)
    }

    fn finish_duel(&mut self, stances: Vec<String>) -> Result<DuelOutcome, SimError> {
        let pending = self
            .world
            .pending_duel
            .clone()
            .ok_or(SimError::NoPendingDuel)?;
        let crew = self
            .world
            .captain
            .ship
            .as_ref()
            .map(|ship| ship.crew)
            .unwrap_or(5);
        let outcome = duel::resolve_duel(
            &stances,
            &pending.captain_id,
            &pending.captain_name,
            &pending.personality,
            pending.strength,
            &mut self.rng,
            crew,
        );
        self.world.captain.silver = 0.max(self.world.captain.silver + outcome.silver_delta);
        if !self.oracle_compat && !pending.faction_id.is_empty() && outcome.standing_delta != 0 {
            if let Some(slot) = self
                .world
                .captain
                .standing
                .underworld
                .iter_mut()
                .find(|(id, _)| id == &pending.faction_id)
            {
                let min_standing = if slot.1 < 0 { -100 } else { 0 };
                slot.1 = (slot.1 + outcome.standing_delta).clamp(min_standing, 100);
            } else {
                self.world.captain.standing.underworld.push((
                    pending.faction_id.clone(),
                    outcome.standing_delta.clamp(0, 100),
                ));
            }
        }
        let outcome_str = if outcome.player_won {
            "duel_win"
        } else if outcome.draw {
            "duel_draw"
        } else {
            "duel_loss"
        };
        self.world.captain.encounters.push(PirateEncounterRecord {
            captain_id: pending.captain_id.clone(),
            faction_id: pending.faction_id.clone(),
            day: self.world.day,
            outcome: outcome_str.to_string(),
            region: pending.region.clone(),
        });
        if outcome.player_won {
            self.world.captain.duels_won += 1;
            companion::apply_morale_trigger(&mut self.world.captain, "combat_won");
            if self.is_nemesis_or_bounty(&pending.captain_id) {
                companion::apply_morale_trigger(&mut self.world.captain, "nemesis_defeated");
            }
        } else if !outcome.draw {
            self.world.captain.duels_lost += 1;
            companion::apply_morale_trigger(&mut self.world.captain, "combat_lost");
        }
        self.world.pending_duel = None;
        Ok(outcome)
    }

    /// Respond to an approach: `negotiate`, `flee`, or `fight`.
    ///
    /// Opens an encounter for the voyage destination when none is active.
    /// `captain_id` locks a catalog pirate. `band_strength` builds a ship with
    /// [`naval::generate_enemy_ship`] for that strength, including the 1–3 band
    /// that has no named captain. A failed flee applies the broadside and
    /// opens naval combat. It does not enter [`crate::duel`].
    pub fn encounter_choice(&mut self, choice: &str) -> Result<EncounterStep, SimError> {
        self.encounter_choice_with(choice, None, None)
    }

    pub fn encounter_choice_with(
        &mut self,
        choice: &str,
        captain_id: Option<&str>,
        band_strength: Option<i64>,
    ) -> Result<EncounterStep, SimError> {
        let choice = choice.trim().to_lowercase();
        if !matches!(choice.as_str(), "negotiate" | "flee" | "fight") {
            return Err(SimError::ChooseApproach);
        }
        self.ensure_encounter(captain_id, band_strength)?;
        if self.encounter.as_ref().map(|enc| enc.phase.as_str()) != Some("approach") {
            return Err(SimError::NoActiveEncounter);
        }
        if self.world.captain.ship.is_none() {
            return Err(SimError::NoShip);
        }
        match choice.as_str() {
            "negotiate" => self.choose_negotiate(),
            "flee" => self.choose_flee(),
            "fight" => self.choose_fight(),
            _ => Err(SimError::ChooseApproach),
        }
    }

    /// Hunt-fight marker: the enemy is an active, unclaimed bounty. Returns the
    /// flagship's template crew minimum when the fight is a hunt, else `None`.
    /// Derived from saved state; no new Session field.
    fn hunt_crew_min(&self) -> Option<i64> {
        let enc = self.encounter.as_ref()?;
        let captain = &self.world.captain;
        if captain
            .active_bounties
            .iter()
            .any(|id| id == &enc.enemy_captain_id)
            && !captain
                .claimed_bounties
                .iter()
                .any(|id| id == &enc.enemy_captain_id)
        {
            captain.ship.as_ref().map(ship::template_crew_min)
        } else {
            None
        }
    }

    /// One naval action: `broadside`, `close`, `evade`, `rake`, or `flee`.
    ///
    /// Stops when the enemy sinks or the boarding threshold is met.
    /// [`Session::resolve_boarding`] resolves the deck melee. Cannon math uses the
    /// session RNG.
    pub fn naval_round(&mut self, action: &str) -> Result<EncounterStep, SimError> {
        let action = action.trim().to_lowercase();
        let phase = self.encounter.as_ref().map(|enc| enc.phase.clone());
        if phase.as_deref() != Some("naval") {
            return Err(SimError::NotInNavalCombat);
        }
        let cannons = self
            .world
            .captain
            .ship
            .as_ref()
            .map(ship::resolve_cannons)
            .unwrap_or(0);
        let valid = naval::valid_actions(cannons);
        if !valid.contains(&action.as_str()) {
            return Err(SimError::InvalidAction(valid.join(", ")));
        }
        if action == "flee" {
            return self.naval_flee();
        }
        let mut round = {
            let ship = self.combat_ship()?;
            let encounter = self.encounter.as_mut().ok_or(SimError::NotInNavalCombat)?;
            encounter::resolve_naval_turn(encounter, &action, &ship, &mut self.rng)
        };
        // Hunt fights: enemy rake roll still drawn and hull damage kept; crew result dropped.
        if self.hunt_crew_min().is_some() {
            round.player_crew_delta = 0;
        }
        let crew_lost = 0.max(-round.player_crew_delta);
        if let Some(ship) = self.world.captain.ship.as_mut() {
            ship.hull = 0.max(ship.hull + round.player_hull_delta);
            naval::apply_crew_loss(ship, crew_lost);
        }
        if crew_lost > 0 {
            companion::apply_morale_trigger(&mut self.world.captain, "crew_killed");
        }
        let enemy_sunk = self
            .encounter
            .as_ref()
            .is_some_and(|enc| enc.enemy_ship_hull <= 0);
        let boarding_triggered = self
            .encounter
            .as_ref()
            .is_some_and(|enc| enc.boarding_progress >= enc.boarding_threshold);
        let player_sunk = self.player_lost_ship();
        let crew_gone = self
            .world
            .captain
            .ship
            .as_ref()
            .is_some_and(|ship| ship.crew <= 0);
        let mut prize_ok = false;
        let mut prize_reason = String::new();
        if enemy_sunk {
            let (ok, reason) = naval::can_capture_prize(&self.world.captain, self.enemy_strength());
            prize_ok = ok;
            prize_reason = reason;
        }
        let mut step = self.naval_step(
            round,
            enemy_sunk,
            player_sunk,
            boarding_triggered,
            prize_ok,
            prize_reason.clone(),
        );
        if enemy_sunk {
            self.world.captain.naval_victories += 1;
            companion::apply_morale_trigger(&mut self.world.captain, "combat_won");
            if let Some(id) = self
                .encounter
                .as_ref()
                .map(|enc| enc.enemy_captain_id.clone())
            {
                if self.is_nemesis_or_bounty(&id) {
                    companion::apply_morale_trigger(&mut self.world.captain, "nemesis_defeated");
                }
            }
            if prize_ok {
                if let Some(enc) = self.encounter.as_mut() {
                    enc.phase = "capture_available".to_string();
                }
                step.phase = "capture_available".into();
            } else if let Some(enc) = self.encounter.clone() {
                encounter::remember(&mut self.world.captain, &enc, self.world.day, "attack");
                self.clear_encounter();
                step.phase = "resolved".into();
            }
        } else if player_sunk || (crew_gone && !boarding_triggered) {
            if crew_gone && !player_sunk {
                self.plunder();
            }
            self.world.captain.naval_defeats += 1;
            companion::apply_morale_trigger(&mut self.world.captain, "combat_lost");
            self.clear_encounter();
            step.phase = "resolved".into();
            step.player_sunk = player_sunk;
            if player_sunk {
                let outcome = self.sink_and_tow("fight", "pirates");
                self.apply_sink_to_step(&mut step, outcome);
            }
        }
        Ok(step)
    }

    /// Resolve the boarding melee and open the personal fight.
    ///
    /// The script command is still `board`. The method is not `board` because
    /// that name is the contract-board getter.
    pub fn resolve_boarding(&mut self) -> Result<EncounterStep, SimError> {
        if self.encounter.as_ref().map(|enc| enc.phase.as_str()) != Some("boarding") {
            return Err(SimError::NotBoarding);
        }
        let crew = self
            .world
            .captain
            .ship
            .as_ref()
            .map(|ship| ship.crew)
            .unwrap_or(0);
        let hunt_min = self.hunt_crew_min();
        let outcome = {
            let encounter = self.encounter.as_mut().ok_or(SimError::NotBoarding)?;
            encounter::resolve_boarding_phase(encounter, crew, hunt_min, &mut self.rng)
        };
        if let Some(ship) = self.world.captain.ship.as_mut() {
            naval::apply_crew_loss(ship, outcome.player_crew_lost);
        }
        if outcome.player_crew_lost > 0 {
            companion::apply_morale_trigger(&mut self.world.captain, "crew_killed");
        }
        self.player_combat = None;
        self.opponent_combat = None;
        Ok(self.board_step(outcome))
    }

    /// One action of the personal fight (`engine/combat.py`).
    pub fn fight(&mut self, action: &str) -> Result<EncounterStep, SimError> {
        let action = action.trim().to_lowercase();
        if self.encounter.as_ref().map(|enc| enc.phase.as_str()) != Some("duel") {
            return Err(SimError::NotInPersonalCombat);
        }
        self.ensure_combatants();
        let valid = self
            .player_combat
            .as_ref()
            .map(combat::available_actions)
            .unwrap_or_default();
        if !valid.iter().any(|item| item == &action) {
            return Err(SimError::InvalidAction(valid.join(", ")));
        }
        let mut round = {
            let encounter = self
                .encounter
                .as_mut()
                .ok_or(SimError::NotInPersonalCombat)?;
            let player = self
                .player_combat
                .as_mut()
                .ok_or(SimError::NotInPersonalCombat)?;
            let opponent = self
                .opponent_combat
                .as_mut()
                .ok_or(SimError::NotInPersonalCombat)?;
            encounter::resolve_duel_turn(encounter, &action, player, opponent, &mut self.rng)
        };
        let party_bonus = companion::party_combat_bonus(&self.world.captain);
        if round.damage_to_opponent > 0 && party_bonus.damage_bonus > 0 {
            round.damage_to_opponent += party_bonus.damage_bonus;
            if let Some(opponent) = self.opponent_combat.as_mut() {
                opponent.hp -= party_bonus.damage_bonus;
            }
        }
        if round.damage_to_player > 0 && party_bonus.interception_chance > 0.0 {
            let (intercepted, intercept_line) =
                companion::roll_interception(&mut self.world.captain, &mut self.rng);
            if intercepted {
                if let Some(player) = self.player_combat.as_mut() {
                    player.hp = (player.hp + round.damage_to_player).min(player.hp_max);
                    if round.injury_inflicted.is_some() {
                        player.injury_ids.pop();
                        round.injury_inflicted = None;
                    }
                }
                round.damage_to_player = 0;
                if round.flavor.is_empty() {
                    round.flavor = intercept_line;
                } else {
                    round.flavor.push(' ');
                    round.flavor.push_str(&intercept_line);
                }
            }
        }
        let player_hp = self.player_combat.as_ref().map(|c| c.hp).unwrap_or(0);
        let opponent_hp = self.opponent_combat.as_ref().map(|c| c.hp).unwrap_or(0);
        if let Some(enc) = self.encounter.as_mut() {
            if player_hp <= 0 || opponent_hp <= 0 {
                enc.phase = "resolved".to_string();
            } else {
                enc.phase = "duel".to_string();
            }
        }
        let finished = self.encounter.as_ref().map(|enc| enc.phase.as_str()) == Some("resolved");
        let mut player_won = false;
        let mut draw = false;
        if finished {
            player_won = opponent_hp <= 0 && player_hp > 0;
            draw = player_hp <= 0 && opponent_hp <= 0;
        }
        let mut step = self.fight_step(round, player_hp, opponent_hp, player_won, draw);
        if finished {
            self.finish_personal_fight(&step, player_won, draw);
            if !player_won {
                step.phase = "resolved".into();
            }
        }
        Ok(step)
    }

    /// Mercy after a personal-combat win. Less silver, more underworld standing.
    ///
    /// The receipt is the purse, standing change, and companion lines this
    /// call already applied. Spare rolls no loot.
    pub fn spare(&mut self) -> Result<VictoryReceipt, SimError> {
        self.finalize_victory(true)
    }

    /// Take the defeated captain's silver and loot.
    ///
    /// The receipt includes the purse, `apply_loot` messages, standing change,
    /// and companion lines. Loot silver is not folded into `silver_delta`.
    pub fn take_all(&mut self) -> Result<VictoryReceipt, SimError> {
        self.finalize_victory(false)
    }

    /// Wounds on the captain. Healing stays inside [`Session::advance`].
    pub fn injuries(&self) -> &[Injury] {
        &self.world.captain.injuries
    }

    /// Mark fleet hulls at the current port as in transit. `depart` calls this.
    pub fn form_convoy(&mut self) -> Result<(), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or_else(|| SimError::Sentence("Must be docked".into()))?;
        fleet::form_convoy(&mut self.world.captain, &port_id);
        Ok(())
    }

    /// `GameSession.repair` with no amount: restore the flagship's missing hull.
    ///
    /// Python has no escort hull repair. `dry_dock` restores template `hull_max`
    /// and is a different call. Arrival only docks the convoy.
    pub fn repair_fleet(&mut self) -> Result<(i64, i64), SimError> {
        self.repair(None)
    }

    /// `GameSession.repair` (`session.py` line 996). Restores the flagship only.
    ///
    /// `amount` is hull points. `None` restores every missing point, which is
    /// what [`Session::repair_fleet`] calls. A non-positive amount is rejected
    /// only after the "already perfect" check, matching Python's order.
    /// Python's `repair` does not take a ship name. The named-ship yard job is
    /// `dry_dock` (line 1028), already reached through `buy_infrastructure`.
    pub fn repair(&mut self, amount: Option<i64>) -> Result<(i64, i64), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or_else(|| SimError::Sentence("Must be docked to repair".into()))?;
        let repair_cost = self
            .world
            .port(&port_id)
            .ok_or_else(|| SimError::Sentence("Must be docked to repair".into()))?
            .repair_cost;
        let ship = self.world.captain.ship.as_ref().ok_or(SimError::NoShip)?;
        let damage = ship.hull_max.saturating_sub(ship.hull);
        if damage <= 0 {
            return Err(SimError::Sentence(
                "Ship is already in perfect condition".into(),
            ));
        }
        let mut points = if let Some(asked) = amount {
            if asked <= 0 {
                return Err(SimError::QuantityMustBeAPositiveNumber);
            }
            asked.min(damage)
        } else {
            damage
        };
        let mult = reputation::service_modifier(&self.world.captain.standing, &port_id);
        let cost_per = 1.max(py_trunc(repair_cost as f64 * mult));
        let mut cost = points * cost_per;
        if cost > self.world.captain.silver {
            let affordable = if cost_per > 0 {
                self.world.captain.silver / cost_per
            } else {
                0
            };
            if affordable == 0 {
                return Err(SimError::Sentence("Can't afford any repairs".into()));
            }
            points = affordable;
            cost = points * cost_per;
        }
        self.world.captain.silver -= cost;
        let ship = self.world.captain.ship.as_mut().ok_or(SimError::NoShip)?;
        ship.hull += points;
        Ok((points, cost))
    }

    /// `GameSession.rename_ship`. The flagship when `ship_name` is omitted,
    /// otherwise the first fleet hull whose name or template id matches.
    /// The stored name is stripped and capped at 30 characters.
    pub fn rename_ship(&mut self, new_name: &str, ship_name: Option<&str>) -> Result<(), SimError> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err(SimError::Sentence("Name cannot be empty".into()));
        }
        let new_name: String = trimmed.chars().take(30).collect();
        if let Some(ship_name) = ship_name {
            let needle = ship_name.to_lowercase();
            let found = self.world.captain.fleet.iter_mut().find(|owned| {
                owned.ship.name.to_lowercase() == needle
                    || owned.ship.template_id.to_lowercase() == needle
            });
            let Some(owned) = found else {
                return Err(SimError::Sentence(format!(
                    "No ship named '{ship_name}' in fleet"
                )));
            };
            owned.ship.name = new_name;
            return Ok(());
        }
        let ship = self.world.captain.ship.as_mut().ok_or(SimError::NoShip)?;
        ship.name = new_name;
        Ok(())
    }

    /// `GameSession.dock_current_ship`. The flagship joins the fleet at this
    /// port and the first hull already docked here becomes the flagship.
    pub fn dock_current_ship(&mut self) -> Result<(), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or_else(|| SimError::Sentence("Must be docked".into()))?;
        fleet::dock_flagship(&mut self.world.captain, &port_id).map_err(SimError::Sentence)
    }

    /// `GameSession.board_fleet_ship`. Swap the flagship with a hull docked
    /// here, matched by display name or template id.
    pub fn board_fleet_ship(&mut self, ship_name: &str) -> Result<(), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or_else(|| SimError::Sentence("Must be docked".into()))?;
        fleet::board_ship(&mut self.world.captain, ship_name, &port_id).map_err(SimError::Sentence)
    }

    /// `GameSession.sell_fleet_ship`. A shipyard buys a docked hull for
    /// `int(template_price * 0.3 * hull / hull_max)`. Cargo blocks the sale.
    pub fn sell_fleet_ship(&mut self, ship_name: &str) -> Result<(i64, String), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or_else(|| SimError::Sentence("Must be docked".into()))?;
        let port_name = self
            .world
            .port(&port_id)
            .map(|port| port.name.clone())
            .unwrap_or_else(|| port_id.clone());
        let shipyard = self
            .world
            .port(&port_id)
            .is_some_and(|port| port.has_feature("shipyard"));
        if !shipyard {
            return Err(SimError::Sentence(format!("{port_name} has no shipyard")));
        }
        fleet::sell_docked_ship(&mut self.world.captain, ship_name, &port_id)
            .map_err(SimError::Sentence)
    }

    /// `GameSession.fire_crew`. Specialists lose named officers from the end
    /// of the list. Sailors have no officer records.
    pub fn fire_crew(&mut self, count: i64, role: &str) -> Result<(), SimError> {
        if count <= 0 {
            return Err(SimError::QuantityMustBeAPositiveNumber);
        }
        if current_port_id(&self.world).is_none() {
            return Err(SimError::Sentence("Must be docked to fire crew".into()));
        }
        let ship = self.world.captain.ship.as_ref().ok_or(SimError::NoShip)?;
        let spec = role_spec(&role.to_lowercase())
            .ok_or_else(|| SimError::Sentence(format!("Unknown role: {role}")))?;
        let current = role_count(ship, spec.role);
        if current <= 0 {
            return Err(SimError::Sentence(format!("No {role}s to fire")));
        }
        let fired = count.min(current);
        let ship = self.world.captain.ship.as_mut().ok_or(SimError::NoShip)?;
        set_role_count(ship, spec.role, current - fired);
        ship.sync_crew();
        if spec.role != "sailor" && fired > 0 {
            let mut to_remove = fired;
            let mut kept = Vec::new();
            for officer in ship.officers.iter().rev() {
                if officer.role == spec.role && to_remove > 0 {
                    to_remove -= 1;
                } else {
                    kept.push(officer.clone());
                }
            }
            kept.reverse();
            ship.officers = kept;
        }
        Ok(())
    }

    /// `GameSession.abandon_contract_cmd`. The engine call does not receive
    /// the captain, so it does not write a breach or raise wanted level.
    /// Trust, standing, and heat stay on the outcome record.
    pub fn abandon_contract(&mut self, offer_id: &str) -> Result<ContractOutcome, SimError> {
        contracts::abandon_contract(&mut self.board, offer_id, self.world.day, None)
    }

    /// Take the sunk enemy as a prize, or pass `0` to let it go under.
    pub fn capture(&mut self, crew_to_prize: i64) -> Result<EncounterStep, SimError> {
        if self.encounter.as_ref().map(|enc| enc.phase.as_str()) != Some("capture_available") {
            return Err(SimError::CannotCapture(
                "No ship available to capture.".into(),
            ));
        }
        if crew_to_prize <= 0 {
            let mut step = self.blank_step("capture");
            step.message = "You let the prize go under.".into();
            step.phase = "resolved".into();
            self.clear_encounter();
            return Ok(step);
        }
        let enc = self
            .encounter
            .clone()
            .ok_or_else(|| SimError::CannotCapture("No ship available to capture.".into()))?;
        let (ok, reason) = naval::can_capture_prize(&self.world.captain, enc.enemy_strength);
        if !ok {
            return Err(SimError::CannotCapture(reason));
        }
        let catalog = content::content();
        let prize_min = catalog
            .ship(naval::prize_template_id(enc.enemy_strength))
            .map(|ship| ship.crew_min)
            .unwrap_or(3);
        let current_min = self
            .world
            .captain
            .ship
            .as_ref()
            .and_then(|ship| catalog.ship(&ship.template_id))
            .map(|ship| ship.crew_min)
            .unwrap_or(3);
        if crew_to_prize < prize_min {
            return Err(SimError::CannotCapture(format!(
                "Need at least {prize_min} crew for the prize ship."
            )));
        }
        let have = self
            .world
            .captain
            .ship
            .as_ref()
            .map(|ship| ship.crew)
            .unwrap_or(0);
        let leftover = have.saturating_sub(crew_to_prize);
        if leftover < current_min {
            return Err(SimError::CannotCapture(format!(
                "Would leave your flagship with {leftover} crew (need {current_min})."
            )));
        }
        let dock = self.world.voyage.destination_id.clone();
        let owned = naval::capture_prize(
            &mut self.world.captain,
            &enc.enemy_captain_name,
            enc.enemy_strength,
            enc.enemy_ship_hull,
            crew_to_prize,
            &dock,
            &mut self.rng,
        );
        let name = owned.ship.name.clone();
        self.world.captain.fleet.push(owned);
        encounter::remember(&mut self.world.captain, &enc, self.world.day, "attack");
        self.clear_encounter();
        let mut step = self.blank_step("capture");
        step.message = format!("Prize captured! {name} added to your fleet.");
        step.phase = "resolved".into();
        step.prize_ok = true;
        step.prize_reason = name;
        step.player_crew = self
            .world
            .captain
            .ship
            .as_ref()
            .map(|ship| ship.crew)
            .unwrap_or(0);
        Ok(step)
    }

    fn ensure_encounter(
        &mut self,
        captain_id: Option<&str>,
        band_strength: Option<i64>,
    ) -> Result<(), SimError> {
        let active = self
            .encounter
            .as_ref()
            .is_some_and(|enc| !enc.phase.is_empty() && enc.phase != "resolved");
        if active {
            return Ok(());
        }
        if let Some(id) = captain_id {
            if content::content().pirate(id).is_none() {
                return Err(SimError::UnknownPirate(id.to_string()));
            }
        }
        let created = if let Some(strength) = band_strength {
            Some(encounter::create_band_encounter(
                &self.world,
                strength,
                &mut self.rng,
            ))
        } else {
            encounter::create_encounter(&self.world, &mut self.rng, captain_id)
        };
        let Some(created) = created else {
            return Err(SimError::NoPirateCaptain);
        };
        self.encounter = Some(created);
        self.player_combat = None;
        self.opponent_combat = None;
        self.pending_victory = false;
        Ok(())
    }

    fn choose_negotiate(&mut self) -> Result<EncounterStep, SimError> {
        let (success, mut message) = {
            let standing_type = self.world.captain.captain_type.clone();
            let encounter = self.encounter.as_mut().ok_or(SimError::NoActiveEncounter)?;
            encounter::resolve_negotiate(
                encounter,
                &self.world.captain.standing,
                &standing_type,
                &mut self.rng,
            )
        };
        if success {
            let allied = message.contains("ally");
            let outcome = if allied { "alliance" } else { "trade" };
            if let Some(enc) = self.encounter.clone() {
                encounter::remember(&mut self.world.captain, &enc, self.world.day, outcome);
            }
            let step = self.choice_step("negotiate", true, false, 0, message);
            self.clear_encounter();
            Ok(step)
        } else {
            let fight = {
                let ship = self.combat_ship()?;
                let encounter = self.encounter.as_mut().ok_or(SimError::NoActiveEncounter)?;
                encounter::begin_fight(encounter, &ship)
            };
            message.push('\n');
            message.push_str(&fight);
            Ok(self.choice_step("negotiate", false, false, 0, message))
        }
    }

    fn choose_flee(&mut self) -> Result<EncounterStep, SimError> {
        let (escaped, damage, mut message) = {
            let ship = self.combat_ship()?;
            let encounter = self.encounter.as_mut().ok_or(SimError::NoActiveEncounter)?;
            encounter::resolve_flee(encounter, &ship, &mut self.rng)
        };
        if damage > 0 {
            if let Some(ship) = self.world.captain.ship.as_mut() {
                ship.hull = 0.max(ship.hull - damage);
            }
        }
        if self.player_lost_ship() {
            // Hull 0 from the flee's shot is a sinking, escaped or not.
            let mut step = self.choice_step("flee", escaped, escaped, damage, message);
            self.world.captain.naval_defeats += 1;
            companion::apply_morale_trigger(&mut self.world.captain, "combat_lost");
            self.clear_encounter();
            step.phase = "resolved".into();
            step.player_sunk = true;
            let outcome =
                self.sink_and_tow(if escaped { "parting_shot" } else { "fight" }, "pirates");
            self.apply_sink_to_step(&mut step, outcome);
            return Ok(step);
        }
        if escaped {
            if let Some(enc) = self.encounter.clone() {
                encounter::remember(&mut self.world.captain, &enc, self.world.day, "fled");
            }
            companion::apply_morale_trigger(&mut self.world.captain, "fled_combat");
            let step = self.choice_step("flee", true, true, damage, message);
            self.clear_encounter();
            Ok(step)
        } else {
            let fight = {
                let ship = self.combat_ship()?;
                let encounter = self.encounter.as_mut().ok_or(SimError::NoActiveEncounter)?;
                encounter::begin_fight(encounter, &ship)
            };
            message.push('\n');
            message.push_str(&fight);
            Ok(self.choice_step("flee", false, false, damage, message))
        }
    }

    fn choose_fight(&mut self) -> Result<EncounterStep, SimError> {
        let message = {
            let ship = self.combat_ship()?;
            let encounter = self.encounter.as_mut().ok_or(SimError::NoActiveEncounter)?;
            encounter::begin_fight(encounter, &ship)
        };
        Ok(self.choice_step("fight", true, false, 0, message))
    }

    fn naval_flee(&mut self) -> Result<EncounterStep, SimError> {
        let (escaped, damage) = {
            let ship = self.combat_ship()?;
            let encounter = self.encounter.as_ref().ok_or(SimError::NotInNavalCombat)?;
            let enemy = encounter::enemy_ship(encounter);
            naval::attempt_flee(&ship, &enemy, &mut self.rng)
        };
        if let Some(ship) = self.world.captain.ship.as_mut() {
            ship.hull = 0.max(ship.hull - damage);
        }
        if let Some(enc) = self.encounter.as_mut() {
            enc.naval_turns += 1;
        }
        let mut message = if escaped {
            let mut msg = "You break away!".to_string();
            if damage > 0 {
                msg.push_str(&format!(
                    " A parting shot catches your hull for {damage} damage."
                ));
            }
            msg
        } else {
            format!("Flee failed! Their broadside rakes you for {damage} hull damage.")
        };
        let player_sunk = self.player_lost_ship();
        let crew_gone = self
            .world
            .captain
            .ship
            .as_ref()
            .is_some_and(|ship| ship.crew <= 0);
        let mut step = self.choice_step("flee", escaped, escaped, damage, message.clone());
        step.kind = "naval".into();
        step.turn = self
            .encounter
            .as_ref()
            .map(|enc| enc.naval_turns)
            .unwrap_or(0);
        step.player_sunk = player_sunk;
        // Hull 0 first: a parting shot that empties the hull is a sinking,
        // not an escape (as at the approach).
        if escaped && !player_sunk {
            if let Some(enc) = self.encounter.clone() {
                encounter::remember(&mut self.world.captain, &enc, self.world.day, "fled");
            }
            companion::apply_morale_trigger(&mut self.world.captain, "fled_combat");
            self.clear_encounter();
            step.phase = "resolved".into();
        } else if player_sunk || crew_gone {
            if crew_gone && !player_sunk {
                self.plunder();
                message.push_str(" No crew left to sail.");
                step.message = message;
            }
            self.world.captain.naval_defeats += 1;
            companion::apply_morale_trigger(&mut self.world.captain, "combat_lost");
            self.clear_encounter();
            step.phase = "resolved".into();
            if player_sunk {
                let outcome =
                    self.sink_and_tow(if escaped { "parting_shot" } else { "fight" }, "pirates");
                self.apply_sink_to_step(&mut step, outcome);
            }
        }
        Ok(step)
    }

    /// A sunk ship. Order: cargo (per good, FIFO across lots), silver,
    /// cargo claims at the tow port, tow to the nearer end, hull floor,
    /// arrival bookkeeping. Same day, no RNG. `cause` names the sinking;
    /// `incident` is the claim's incident type.
    fn sink_and_tow(&mut self, cause: &str, incident: &str) -> SinkOutcome {
        let day = self.world.day;
        // (1) Cargo.
        let lost = sink_cargo(&mut self.world.captain.cargo);
        // (2) Silver.
        let silver_lost = sink_silver_loss(self.world.captain.silver);
        self.world.captain.silver -= silver_lost;
        let planned = self.world.voyage.destination_id.clone();
        let at_sea = matches!(
            self.world.voyage.status,
            VoyageStatus::AtSea | VoyageStatus::Arrived
        );
        let towed_to = if at_sea {
            sink_tow_port(&self.world.voyage)
        } else {
            String::new()
        };
        // (3) Cargo claims, paid at the tow port; worth the base price but
        // never more than the lost units cost. No hull claim.
        let mut claims_paid = 0;
        for (good_id, qty, basis) in &lost {
            let Some(good) = content::content().good(good_id) else {
                continue;
            };
            let value = (good.base_price * qty).min(*basis);
            let category = good.category.clone();
            let claims = infrastructure::resolve_wreck_claim(
                &mut self.infra,
                &mut self.world.captain,
                incident,
                value,
                day,
                &category,
                if at_sea { &towed_to } else { &planned },
            );
            claims_paid += claims.iter().map(|claim| claim.payout).sum::<i64>();
        }
        // (4) Tow.
        if at_sea && !towed_to.is_empty() {
            self.world.voyage.destination_id = towed_to.clone();
            self.world.voyage.progress = self.world.voyage.distance;
            self.world.voyage.status = VoyageStatus::Arrived;
        }
        // (5) Hull floor.
        let mut hull_after = 0;
        if let Some(ship) = self.world.captain.ship.as_mut() {
            ship.hull = ship
                .hull
                .max(sink_hull_floor(&ship.template_id).min(ship.hull_max));
            hull_after = ship.hull;
        }
        // (6) Arrival bookkeeping; no visit is recorded.
        let mut notes = Vec::new();
        if self.world.voyage.status == VoyageStatus::Arrived {
            let fees_before: i64 = self
                .world
                .captain
                .deferred_fees
                .iter()
                .map(|fee| fee.amount)
                .sum();
            let silver_before = self.world.captain.silver;
            let _ = voyage::arrive(&mut self.world);
            notes.extend(infrastructure::expire_voyage_policies(&mut self.infra));
            let fees_after: i64 = self
                .world
                .captain
                .deferred_fees
                .iter()
                .map(|fee| fee.amount)
                .sum();
            let paid = fees_before - fees_after;
            if paid > 0 && silver_before - self.world.captain.silver == paid {
                notes.push(format!("Paid {paid} silver in deferred fees."));
            }
        }
        let cargo_lost: Vec<(String, i64)> =
            lost.into_iter().map(|(good, qty, _)| (good, qty)).collect();
        let port = self
            .world
            .port(&towed_to)
            .map(|port| port.name.clone())
            .unwrap_or_default();
        let mut message = sink_message(cause, &port, silver_lost, &cargo_lost);
        if claims_paid > 0 {
            message.push_str(&format!(
                " Insurance paid {claims_paid} silver for the wreck."
            ));
        }
        SinkOutcome {
            cause: cause.to_string(),
            towed_to,
            planned_destination: planned,
            silver_lost,
            cargo_lost,
            claims_paid,
            hull_after,
            message,
            notes,
        }
    }

    fn apply_sink_to_step(&self, step: &mut EncounterStep, outcome: SinkOutcome) {
        if step.message.is_empty() {
            step.message = outcome.message;
        } else {
            step.message = format!("{} {}", step.message.trim_end(), outcome.message);
        }
        step.towed_to = outcome.towed_to;
        step.sink_silver_lost = outcome.silver_lost;
        step.sink_cargo_lost = outcome.cargo_lost;
        step.hull_after = outcome.hull_after;
        step.sink_claims_paid = outcome.claims_paid;
        step.sink_cause = outcome.cause;
        step.sink_planned_destination = outcome.planned_destination;
        step.sink_notes = outcome.notes;
    }

    fn plunder(&mut self) {
        for item in &mut self.world.captain.cargo {
            item.quantity = 0.max(item.quantity - item.quantity / 2);
        }
        self.world.captain.cargo.retain(|item| item.quantity > 0);
        let silver_loss = self.world.captain.silver / 4;
        self.world.captain.silver -= silver_loss;
    }

    fn player_lost_ship(&self) -> bool {
        self.world
            .captain
            .ship
            .as_ref()
            .is_some_and(|ship| ship.hull <= 0)
    }

    fn enemy_strength(&self) -> i64 {
        self.encounter
            .as_ref()
            .map(|enc| enc.enemy_strength)
            .unwrap_or(0)
    }

    fn is_nemesis_or_bounty(&self, captain_id: &str) -> bool {
        if self
            .world
            .captain
            .active_bounties
            .iter()
            .any(|id| id == captain_id)
        {
            return true;
        }
        self.world
            .captain_memories
            .iter()
            .find(|mem| mem.captain_id == captain_id)
            .is_some_and(|mem| {
                memory::derive_breakpoint(&mem.relationship) == "nemesis"
                    || mem.times_defeated_by_player >= 1
            })
    }

    fn ensure_combatants(&mut self) {
        if self.player_combat.is_some() && self.opponent_combat.is_some() {
            return;
        }
        let Some(enc) = self.encounter.clone() else {
            return;
        };
        let (player, opponent) = encounter::create_duel_combatants(&enc, &self.world.captain);
        self.player_combat = Some(player);
        self.opponent_combat = Some(opponent);
    }

    /// `cli._clear_encounter` (`cli.py` 1903).
    ///
    /// `self.encounter` is the persisted `encounter_phase` and `encounter_state`
    /// blob. Dropping it leaves phase `""` and state `{}`. `pending_duel` goes
    /// with them, so a finished hunt does not leave a stance duel behind.
    fn clear_encounter(&mut self) {
        self.encounter = None;
        self.player_combat = None;
        self.opponent_combat = None;
        self.pending_victory = false;
        self.world.pending_duel = None;
    }

    fn combat_ship(&self) -> Result<crate::model::Ship, SimError> {
        self.world
            .captain
            .ship
            .as_ref()
            .map(ship::resolved_ship)
            .ok_or(SimError::NoShip)
    }

    fn finish_personal_fight(&mut self, step: &EncounterStep, player_won: bool, draw: bool) {
        if !step.injury.is_empty() {
            let day = self.world.day;
            self.world
                .captain
                .injuries
                .push(injuries::create_injury(&step.injury, day));
            companion::apply_morale_trigger(&mut self.world.captain, "injury_sustained");
        }
        self.degrade_equipped();
        self.sync_combat_ammo();
        if player_won {
            companion::apply_morale_trigger(&mut self.world.captain, "combat_won");
            self.pending_victory = true;
        } else if draw {
            self.world.captain.duels_won += 1;
            self.clear_encounter();
        } else {
            let loss = 15 + self.enemy_strength() * 3;
            self.world.captain.silver = 0.max(self.world.captain.silver - loss);
            self.world.captain.duels_lost += 1;
            companion::apply_morale_trigger(&mut self.world.captain, "combat_lost");
            self.clear_encounter();
        }
    }

    fn degrade_equipped(&mut self) {
        let melee = self
            .world
            .captain
            .melee
            .as_ref()
            .map(|weapon| weapon.id.clone());
        let armor = self
            .world
            .captain
            .armor
            .as_ref()
            .map(|armor| armor.id.clone());
        let bonus = skills::degrade_threshold_bonus(skills::skill_level(
            &self.world.captain.skills,
            "blacksmith",
        ));
        let captain = &mut self.world.captain;
        if let Some(id) = melee {
            let _ = weapon_quality::tick_weapon_degradation(
                &mut captain.weapon_quality,
                &mut captain.weapon_usage,
                &id,
                "melee",
                1,
                bonus,
            );
        }
        if let Some(id) = armor {
            let _ = weapon_quality::tick_weapon_degradation(
                &mut captain.weapon_quality,
                &mut captain.weapon_usage,
                &id,
                "armor",
                1,
                bonus,
            );
        }
    }

    fn sync_combat_ammo(&mut self) {
        let Some(player) = self.player_combat.as_ref() else {
            return;
        };
        let ammo = player.ammo;
        let mechanical = player.mechanical_ammo;
        let throwing_left = player.throwing_weapons;
        if let Some(weapon) = self.world.captain.firearm.as_mut() {
            weapon.ammo = ammo;
        }
        if let Some(weapon) = self.world.captain.mechanical.as_mut() {
            weapon.ammo = mechanical;
        }
        if !self.world.captain.throwing.is_empty() {
            let total: i64 = self
                .world
                .captain
                .throwing
                .iter()
                .map(|weapon| weapon.ammo.max(0))
                .sum();
            let mut spent = total - throwing_left;
            for weapon in &mut self.world.captain.throwing {
                if spent <= 0 {
                    break;
                }
                let take = spent.min(weapon.ammo);
                weapon.ammo -= take;
                spent -= take;
            }
            self.world.captain.throwing.retain(|weapon| weapon.ammo > 0);
        }
    }

    fn finalize_victory(&mut self, spared: bool) -> Result<VictoryReceipt, SimError> {
        if !self.pending_victory || self.encounter.is_none() {
            if self.encounter.as_ref().map(|enc| enc.phase.as_str()) == Some("capture_available") {
                return Err(SimError::Sentence(
                    "Prize waiting. Use portlight capture <crew> (or 0 to decline).".into(),
                ));
            }
            return Err(SimError::Sentence(if spared {
                "No defeated opponent to spare. Win a duel first.".into()
            } else {
                "No defeated opponent. Win a duel first.".into()
            }));
        }
        let enc = self.encounter.clone().ok_or(SimError::NoActiveEncounter)?;
        let was_nemesis = self.is_nemesis_or_bounty(&enc.enemy_captain_id);
        let silver_gain = if spared {
            20 + enc.enemy_strength * 3
        } else {
            20 + enc.enemy_strength * 7
        };
        self.world.captain.silver += silver_gain;
        self.world.captain.duels_won += 1;
        let crew_killed = 0.max(enc.enemy_ship_crew_max - enc.enemy_ship_crew);
        let memory =
            memory::get_or_create_memory(&mut self.world.captain_memories, &enc.enemy_captain_id);
        memory::record_encounter(
            memory,
            self.world.day,
            &enc.enemy_region,
            "player_won",
            spared,
            false,
            crew_killed,
        );
        let standing_delta = record_duel_standing(
            &mut self.world.captain.standing,
            &enc.enemy_faction_id,
            true,
            spared,
        );
        if let Some(weapon_id) = self
            .world
            .captain
            .melee
            .as_ref()
            .map(|weapon| weapon.id.clone())
        {
            if self.world.captain.provenance_mut(&weapon_id).is_none() {
                self.world.captain.weapon_provenance.push((
                    weapon_id.clone(),
                    weapon_provenance::create_provenance(&weapon_id, "", "", 0),
                ));
            }
            if let Some(prov) = self.world.captain.provenance_mut(&weapon_id) {
                weapon_provenance::record_kill(
                    prov,
                    Some(&enc.enemy_captain_id),
                    Some(&enc.enemy_captain_name),
                );
            }
        }
        let (loot, loot_messages) = if spared {
            (Vec::new(), Vec::new())
        } else {
            let drops = loot::roll_loot(
                enc.enemy_strength,
                Some(&enc.enemy_captain_id),
                &mut self.rng,
                2,
            );
            let messages = loot::apply_loot(&mut self.world.captain, &drops);
            (drops, messages)
        };
        let trigger = if spared { "spared_enemy" } else { "took_all" };
        let mut reactions = companion::apply_morale_trigger(&mut self.world.captain, trigger);
        if was_nemesis {
            reactions.extend(companion::apply_morale_trigger(
                &mut self.world.captain,
                "nemesis_defeated",
            ));
        }
        let departures = companion::check_departures(&mut self.world.captain);
        let receipt = VictoryReceipt {
            spared,
            silver_delta: silver_gain,
            loot,
            loot_messages,
            standing_delta,
            faction_id: enc.enemy_faction_id,
            enemy_captain_id: enc.enemy_captain_id,
            enemy_captain_name: enc.enemy_captain_name,
            reactions,
            departures,
        };
        self.clear_encounter();
        Ok(receipt)
    }

    fn blank_step(&self, kind: &str) -> EncounterStep {
        let enc = self.encounter.as_ref();
        let ship = self.world.captain.ship.as_ref();
        EncounterStep {
            kind: kind.to_string(),
            phase: enc.map(|e| e.phase.clone()).unwrap_or_default(),
            message: String::new(),
            choice: String::new(),
            success: false,
            escaped: false,
            hull_damage: 0,
            enemy_captain_id: enc.map(|e| e.enemy_captain_id.clone()).unwrap_or_default(),
            enemy_captain_name: enc
                .map(|e| e.enemy_captain_name.clone())
                .unwrap_or_default(),
            enemy_strength: enc.map(|e| e.enemy_strength).unwrap_or(0),
            turn: 0,
            player_action: String::new(),
            enemy_action: String::new(),
            player_hull_delta: 0,
            enemy_hull_delta: 0,
            player_crew_delta: 0,
            enemy_crew_delta: 0,
            boarding_progress: enc.map(|e| e.boarding_progress).unwrap_or(0),
            boarding_threshold: enc.map(|e| e.boarding_threshold).unwrap_or(0),
            enemy_sunk: false,
            player_sunk: false,
            boarding_triggered: false,
            flavor: String::new(),
            player_hull: ship.map(|s| s.hull).unwrap_or(0),
            enemy_hull: enc.map(|e| e.enemy_ship_hull).unwrap_or(0),
            player_crew: ship.map(|s| s.crew).unwrap_or(0),
            enemy_crew: enc.map(|e| e.enemy_ship_crew).unwrap_or(0),
            player_crew_lost: 0,
            enemy_crew_lost: 0,
            player_advantage: false,
            damage_to_opponent: 0,
            damage_to_player: 0,
            player_hp: self.player_combat.as_ref().map(|c| c.hp).unwrap_or(0),
            opponent_hp: self.opponent_combat.as_ref().map(|c| c.hp).unwrap_or(0),
            player_stamina_delta: 0,
            opponent_stamina_delta: 0,
            player_won: false,
            draw: false,
            injury: String::new(),
            opponent_injury: String::new(),
            style_effect: String::new(),
            prize_ok: false,
            prize_reason: String::new(),
            player_stamina: 0,
            player_stamina_max: 0,
            towed_to: String::new(),
            sink_silver_lost: 0,
            sink_cargo_lost: Vec::new(),
            hull_after: 0,
            sink_claims_paid: 0,
            sink_cause: String::new(),
            sink_planned_destination: String::new(),
            sink_notes: Vec::new(),
        }
    }

    fn choice_step(
        &self,
        choice: &str,
        success: bool,
        escaped: bool,
        hull_damage: i64,
        message: String,
    ) -> EncounterStep {
        let mut step = self.blank_step("choice");
        step.choice = choice.to_string();
        step.success = success;
        step.escaped = escaped;
        step.hull_damage = hull_damage;
        step.message = message;
        step
    }

    fn naval_step(
        &self,
        round: NavalRound,
        enemy_sunk: bool,
        player_sunk: bool,
        boarding_triggered: bool,
        prize_ok: bool,
        prize_reason: String,
    ) -> EncounterStep {
        let mut step = self.blank_step("naval");
        step.turn = round.turn;
        step.player_action = round.player_action;
        step.enemy_action = round.enemy_action;
        step.player_hull_delta = round.player_hull_delta;
        step.enemy_hull_delta = round.enemy_hull_delta;
        step.player_crew_delta = round.player_crew_delta;
        step.enemy_crew_delta = round.enemy_crew_delta;
        step.boarding_progress = round.boarding_progress;
        step.flavor = round.flavor;
        step.enemy_sunk = enemy_sunk;
        step.player_sunk = player_sunk;
        step.boarding_triggered = boarding_triggered;
        step.prize_ok = prize_ok;
        step.prize_reason = prize_reason;
        if (enemy_sunk || player_sunk) && self.encounter.is_none() {
            step.phase = "resolved".into();
        }
        step
    }

    fn board_step(&self, outcome: BoardingOutcome) -> EncounterStep {
        let mut step = self.blank_step("board");
        step.player_crew_lost = outcome.player_crew_lost;
        step.enemy_crew_lost = outcome.enemy_crew_lost;
        step.player_advantage = outcome.player_advantage;
        step.flavor = outcome.flavor.clone();
        step.message = outcome.flavor;
        step
    }

    fn fight_step(
        &self,
        round: CombatRound,
        player_hp: i64,
        opponent_hp: i64,
        player_won: bool,
        draw: bool,
    ) -> EncounterStep {
        let mut step = self.blank_step("fight");
        if self.encounter.is_none() {
            step.phase = "resolved".into();
        }
        step.turn = round.turn;
        step.player_action = round.player_action;
        step.enemy_action = round.opponent_action;
        step.damage_to_opponent = round.damage_to_opponent;
        step.damage_to_player = round.damage_to_player;
        step.player_stamina_delta = round.player_stamina_delta;
        step.opponent_stamina_delta = round.opponent_stamina_delta;
        step.flavor = round.flavor.clone();
        step.message = round.flavor;
        step.player_hp = player_hp;
        step.opponent_hp = opponent_hp;
        step.player_won = player_won;
        step.draw = draw;
        step.injury = round.injury_inflicted.unwrap_or_default();
        step.opponent_injury = round.opponent_injury.unwrap_or_default();
        step.style_effect = round.style_effect.unwrap_or_default();
        if let Some(player) = self.player_combat.as_ref() {
            step.player_stamina = player.stamina;
            step.player_stamina_max = player.stamina_max;
        }
        step
    }

    /// Buy a warehouse, broker office, license, or dry-dock the current ship.
    ///
    /// `kind` is `warehouse`, `broker`, `license`, or `dry_dock`.
    /// Warehouse args are `[tier]`. Broker args are `[region, tier]`.
    /// License args are `[id]`. Dry dock takes an optional fleet ship name;
    /// a name searches the fleet, which this slice does not own.
    pub fn buy_infrastructure(&mut self, kind: &str, args: &[&str]) -> Result<(), SimError> {
        match kind {
            "warehouse" => {
                let tier = args.first().copied().unwrap_or("");
                if tier.is_empty() {
                    return Err(SimError::UsageBuyInfrastructure);
                }
                self.lease_warehouse(tier)
            }
            "broker" => {
                if args.len() < 2 {
                    return Err(SimError::UsageBuyInfrastructure);
                }
                self.open_broker(args[0], args[1])
            }
            "license" => {
                let id = args.first().copied().unwrap_or("");
                if id.is_empty() {
                    return Err(SimError::UsageBuyInfrastructure);
                }
                self.purchase_license(id)
            }
            "dry_dock" => self.dry_dock(args.first().copied()),
            _ => Err(SimError::UsageBuyInfrastructure),
        }
    }

    /// Open `tier` when the player does not already hold it, then draw `amount`.
    ///
    /// `tier` `emergency` is `emergency_loan` and does not open a line.
    /// `amount` of 0 only opens the line.
    pub fn take_credit(&mut self, tier: &str, amount: i64) -> Result<i64, SimError> {
        if tier == "emergency" {
            let received = infrastructure::emergency_loan(&mut self.world.captain, amount)?;
            return Ok(received);
        }
        let Some(spec) = content::content().credit_tier(tier).cloned() else {
            return Err(SimError::Rejected(format!("Unknown credit tier: {tier}")));
        };
        let (current_rank, active, current_name) = self
            .infra
            .credit
            .as_ref()
            .map(|credit| {
                (
                    credit_rank(&credit.tier),
                    credit.active,
                    credit.tier.clone(),
                )
            })
            .unwrap_or((0, false, "none".to_string()));
        let requested = credit_rank(tier);
        if active && current_rank > requested {
            return Err(SimError::Rejected(format!(
                "Already have {current_name} or better"
            )));
        }
        if !active || current_rank < requested {
            let day = self.world.day;
            infrastructure::open_credit_line(
                &mut self.infra,
                &spec,
                &self.world.captain.standing,
                day,
            )?;
        } else if amount == 0 {
            return Err(SimError::Rejected(format!(
                "Already have {current_name} or better"
            )));
        }
        if amount > 0 {
            infrastructure::draw_credit(&mut self.infra, &mut self.world.captain, amount)?;
        }
        self.project_books();
        Ok(amount)
    }

    /// `repay_credit`. Interest is paid before principal.
    pub fn repay_credit(&mut self, amount: i64) -> Result<(), SimError> {
        infrastructure::repay_credit(&mut self.infra, &mut self.world.captain, amount)?;
        self.project_books();
        Ok(())
    }

    /// Buy `policy_id`. Heat is the customs heat of the current port, or of
    /// the voyage destination while at sea.
    pub fn buy_insurance(
        &mut self,
        policy_id: &str,
        target_id: &str,
        voyage_origin: &str,
        voyage_destination: &str,
    ) -> Result<(), SimError> {
        let Some(spec) = content::content().policy(policy_id).cloned() else {
            return Err(SimError::Rejected(format!("Unknown policy: {policy_id}")));
        };
        let region = self.insurance_region();
        let heat = self.world.captain.standing.heat_of(&region);
        let day = self.world.day;
        infrastructure::purchase_policy(
            &mut self.infra,
            &mut self.world.captain,
            &spec,
            day,
            heat,
            target_id,
            voyage_origin,
            voyage_destination,
        )?;
        self.project_books();
        Ok(())
    }

    /// Move cargo from the ship into the warehouse at the current port.
    pub fn deposit_cargo(&mut self, good_id: &str, quantity: i64) -> Result<i64, SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or_else(|| SimError::Rejected("Must be docked to deposit".to_string()))?;
        let day = self.world.day;
        infrastructure::deposit_cargo(
            &mut self.infra,
            &port_id,
            &mut self.world.captain,
            good_id,
            quantity,
            day,
        )
    }

    /// Bank `amount` carried silver at this port's counting house. Returns
    /// the account's new balance.
    pub fn deposit_silver(&mut self, amount: i64) -> Result<i64, SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or(SimError::MustBeDockedToBank)?;
        let day = self.world.day;
        let balance = crate::bank::deposit(
            &mut self.infra,
            &mut self.world.captain,
            &port_id,
            amount,
            day,
        )?;
        self.project_books();
        Ok(balance)
    }

    /// Withdraw from this port's account. Returns `(received, fee)`.
    pub fn withdraw_silver(&mut self, amount: i64) -> Result<(i64, i64), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or(SimError::MustBeDockedToBank)?;
        let drawn =
            crate::bank::withdraw(&mut self.infra, &mut self.world.captain, &port_id, amount)?;
        self.project_books();
        Ok(drawn)
    }

    /// Draw on the account at `source_port` by letter of credit. Returns
    /// `(received, fee)`.
    pub fn draw_letter(&mut self, source_port: &str, amount: i64) -> Result<(i64, i64), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or(SimError::MustBeDockedToBank)?;
        let drawn = crate::bank::draw_letter(
            &mut self.infra,
            &mut self.world.captain,
            &port_id,
            source_port,
            amount,
        )?;
        self.project_books();
        Ok(drawn)
    }

    /// `(port_id, balance)` per account, in port-id order.
    pub fn bank_balances(&self) -> Vec<(String, i64)> {
        self.infra
            .bank
            .iter()
            .map(|account| (account.port_id.clone(), account.balance))
            .collect()
    }

    /// Silver across every counting-house account.
    pub fn banked_total(&self) -> i64 {
        self.infra.banked_total()
    }

    /// Move cargo from the warehouse at the current port onto the ship.
    pub fn withdraw_cargo(
        &mut self,
        good_id: &str,
        quantity: i64,
        source_port: Option<&str>,
    ) -> Result<i64, SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or_else(|| SimError::Rejected("Must be docked to withdraw".to_string()))?;
        infrastructure::withdraw_cargo(
            &mut self.infra,
            &port_id,
            &mut self.world.captain,
            good_id,
            quantity,
            source_port,
        )
    }

    /// One session day. In port this ticks markets. At sea this sails.
    ///
    /// Order matches `GameSession.advance`: reputation, contract expiry and
    /// the contract-failure claim, infrastructure upkeep, credit, injury
    /// healing, then the in-port day or the sea day. A heal tick in port, or
    /// at sea with a surgeon's bay, appends catalog `Healed:` / `Healing:`
    /// lines to [`Turn::notes`]. A day with nothing to heal adds none. A
    /// pending duel returns no events and does not spend the day. Call
    /// [`Session::duel`] or [`Session::resolve_pending_duel`] first.
    pub fn advance(&mut self) -> Result<Turn, SimError> {
        if !self.oracle_compat && self.world.pending_duel.is_some() {
            return Ok(Turn {
                events: Vec::new(),
                shocks: Vec::new(),
                contracts: Vec::new(),
                notes: Vec::new(),
                sink: None,
            });
        }
        reputation::tick_reputation(&mut self.world.captain.standing);
        // Same position as GameSession.advance: after the reputation tick,
        // before infrastructure upkeep. The captain is omitted, so a default
        // does not record a breach.
        let contracts = self.expire_contracts();
        let _ = self.file_contract_claims(&contracts);
        let mut notes = self.tick_upkeep();
        notes.extend(self.heal_injuries());
        let sailed = self.world.voyage.status == VoyageStatus::AtSea;
        let mut day_sink: Option<SinkOutcome> = None;
        let mut turn = if !sailed {
            // The shipped rules restock a slow shelf by the calendar, so they
            // are told the day. Python's are not.
            let shipped_day = (!self.oracle_compat).then_some(self.world.day);
            let shocks =
                economy::tick_markets_ext(&mut self.world.ports, 1, &mut self.rng, 0, shipped_day);
            self.world.day = self.world.day.saturating_add(1);
            self.world.captain.day = self.world.captain.day.saturating_add(1);
            if self.world.captain.provisions > 0 {
                self.world.captain.provisions -= 1;
            }
            if let Some(ship) = self.world.captain.ship.as_ref() {
                let wage = wage_bill(ship) + fleet::fleet_daily_wages(&self.world.captain);
                if wage > 0 && self.world.captain.silver >= wage {
                    self.world.captain.silver -= wage;
                }
            }
            Turn {
                events: Vec::new(),
                shocks,
                contracts: Vec::new(),
                notes,
                sink: None,
            }
        } else {
            let provisions_before = self.world.captain.provisions;
            let wage_shortfall_before = self.world.captain.ship.as_ref().is_some_and(|s| {
                let wage = wage_bill(s) + fleet::fleet_daily_wages(&self.world.captain);
                wage > 0 && self.world.captain.silver < wage
            });
            let breaches = self.board.breaches.len() as i64;
            let mut events = voyage::advance_day_ext(
                &mut self.world,
                &mut self.rng,
                breaches,
                self.oracle_compat,
            )?;
            events = crate::sea_culture::enrich_voyage_day(
                &mut self.world,
                events,
                &mut self.rng,
                &self.receipts,
                self.books.total_sells,
                &self.board,
            );
            let destination = self.world.voyage.destination_id.clone();
            let claim_notes =
                record_sea_consequences(&mut self.world, &mut self.infra, &events, &destination);
            if !self.oracle_compat {
                notes.extend(claim_notes);
                if provisions_before <= 0 && events.iter().any(|event| event.crew_delta < 0) {
                    notes.push("Crew suffered from 0 provisions at sea.".to_string());
                } else if wage_shortfall_before && events.iter().any(|event| event.crew_delta < 0) {
                    notes.push("Unpaid wages caused crew desertion at sea.".to_string());
                }
            }
            if events.iter().any(|event| event.crew_delta < 0) {
                companion::apply_morale_trigger(&mut self.world.captain, "crew_killed");
            }
            if self.world.voyage.days_elapsed > 0 && self.world.voyage.days_elapsed % 10 == 0 {
                companion::apply_morale_trigger(&mut self.world.captain, "long_voyage");
            }
            if self.player_lost_ship()
                && matches!(
                    self.world.voyage.status,
                    VoyageStatus::AtSea | VoyageStatus::Arrived
                )
            {
                // Hull 0 from a storm or route event is a sinking too (not a
                // naval defeat), after the day has ticked and before the report.
                let event = events
                    .iter()
                    .rev()
                    .find(|event| event.hull_delta < 0)
                    .map_or("event", |event| event.event_type.as_str());
                let cause = match event {
                    "storm" | "pirates" => event,
                    _ => "event",
                };
                let incident = event;
                let outcome = self.sink_and_tow(cause, incident);
                notes.push(outcome.message.clone());
                notes.extend(outcome.notes.iter().cloned());
                day_sink = Some(outcome);
            }
            if self.world.voyage.status == VoyageStatus::Arrived {
                let _ = voyage::arrive(&mut self.world);
                companion::apply_morale_trigger(&mut self.world.captain, "port_arrival");
                notes.extend(infrastructure::expire_voyage_policies(&mut self.infra));
                if let Some(port) = self.world.port(&self.world.voyage.destination_id) {
                    let port_id = port.id.clone();
                    let region = port.region.clone();
                    reputation::record_port_arrival(
                        &mut self.world.captain.standing,
                        &port_id,
                        &region,
                    );
                    crate::culture::record_port_visit(&port_id, &region, &mut self.world.culture);
                    if self
                        .world
                        .culture
                        .active_festivals
                        .iter()
                        .any(|fest| fest.port_id == port_id)
                    {
                        self.world.culture.festivals_visited += 1;
                    }
                    let arrival =
                        crate::port_arrival_engine::generate_arrival(&self.world, &port_id);
                    let lines = crate::port_arrival_engine::format_arrival_text(&arrival);
                    if !lines.is_empty() {
                        events.push(VoyageEvent::annotated(
                            voyage::EventType::Nothing,
                            lines.join("\n"),
                            "[arrival]",
                        ));
                    }
                    let found = crate::consequences::check_port_consequences(
                        &self.world,
                        &port_id,
                        &self.receipts,
                        self.books.total_sells,
                        &self.board,
                        &mut self.rng,
                    );
                    for consequence in &found {
                        crate::consequences::apply_consequence(&mut self.world, consequence);
                        events.push(VoyageEvent::annotated(
                            voyage::EventType::Nothing,
                            format!(
                                "{}{}",
                                consequence.text,
                                crate::consequences::port_effect_note(consequence)
                            ),
                            format!("[consequence:{}]", consequence.effect_type),
                        ));
                    }
                }
                self.refresh_contract_board();
            }
            Turn {
                events,
                shocks: Vec::new(),
                contracts: Vec::new(),
                notes,
                sink: None,
            }
        };
        for dep in companion::check_departures(&mut self.world.captain) {
            turn.notes.push(format!(
                "{} leaves: {}",
                dep.companion_name, dep.departure_line
            ));
        }
        turn.contracts = contracts;
        turn.sink = day_sink;
        self.project_books();
        self.at_opening_prices = false;
        reprice_all(&mut self.world, !self.oracle_compat);
        let milestones = campaign::evaluate_milestones(&self.world, &self.books);
        self.books.completed_milestones.extend(milestones);
        let newly = campaign::evaluate_victory_closure(&self.world, &self.books);
        self.books.completed_paths.extend(newly);
        if sailed {
            let events = turn.events.clone();
            self.evaluate_narrative(&events);
        }
        Ok(turn)
    }

    /// Arrival prose for the docked port, or the voyage destination while at sea.
    ///
    /// Deterministic. Python builds this inside the arrival branch of `advance`
    /// and also exposes the same text through `generate_arrival`.
    pub fn arrival_narrative(&self) -> Vec<String> {
        let port_id =
            current_port_id(&self.world).unwrap_or(self.world.voyage.destination_id.as_str());
        let experience = crate::port_arrival_engine::generate_arrival(&self.world, port_id);
        crate::port_arrival_engine::format_arrival_text(&experience)
    }

    /// One history-gated consequence, applied immediately.
    ///
    /// At sea this is `check_sea_consequences`. In port it is
    /// `check_port_consequences`. `advance` already runs those checks at
    /// Python's call sites, so a second call draws the session RNG again.
    pub fn evaluate_consequences(&mut self) -> Vec<Consequence> {
        if self.world.voyage.status == VoyageStatus::AtSea {
            let found = crate::consequences::check_sea_consequences(
                &self.world,
                &self.receipts,
                self.books.total_sells,
                &self.board,
                &mut self.rng,
            );
            for consequence in &found {
                crate::consequences::apply_consequence(&mut self.world, consequence);
            }
            found
        } else {
            let port_id = current_port_id(&self.world)
                .unwrap_or(self.world.voyage.destination_id.as_str())
                .to_string();
            let found = crate::consequences::check_port_consequences(
                &self.world,
                &port_id,
                &self.receipts,
                self.books.total_sells,
                &self.board,
                &mut self.rng,
            );
            for consequence in &found {
                crate::consequences::apply_consequence(&mut self.world, consequence);
            }
            found
        }
    }

    fn evaluate_narrative(&mut self, events: &[VoyageEvent]) {
        let port_id = current_port_id(&self.world).map(str::to_string);
        crate::narrative::evaluate_narrative(
            &mut self.narrative,
            &self.world,
            &self.board,
            &self.infra,
            &self.books,
            &self.receipts,
            port_id.as_deref(),
            events,
        );
    }

    /// Offers on the board at the current port.
    ///
    /// A later day redraws through [`Session::refresh_contract_board`], which
    /// consumes the session RNG. The isolated `Random(seed + 7919)` draw is
    /// only the new-game refresh.
    pub fn available_contracts(&mut self) -> Vec<Contract> {
        self.refresh_contract_board();
        self.board.offers.clone()
    }

    /// Accept an offer. The offer leaves the board.
    pub fn accept_contract(&mut self, offer_id: &str) -> Result<ActiveContract, SimError> {
        contracts::accept_offer(&mut self.board, offer_id, self.world.day)
    }

    /// Resolve a fulfilled contract and write it onto the house books.
    ///
    /// This is the same settlement [`Session::sell`] runs after `check_delivery`.
    /// A second call returns the recorded outcome and does not pay again.
    pub fn complete_contract(&mut self, offer_id: &str) -> Result<ContractOutcome, SimError> {
        if let Some(contract) = self
            .board
            .active
            .iter()
            .find(|contract| contract.offer_id == offer_id)
        {
            if contract.status != "accepted" {
                return Err(SimError::NoActiveContract);
            }
            if contract.delivered_quantity < contract.required_quantity {
                return Err(SimError::ContractNotFulfilled);
            }
            return self
                .settle_fulfilled()
                .into_iter()
                .find(|outcome| outcome.contract_id == offer_id)
                .ok_or(SimError::ContractNotFulfilled);
        }
        self.board
            .completed
            .iter()
            .find(|outcome| outcome.contract_id == offer_id)
            .cloned()
            .ok_or(SimError::NoActiveContract)
    }

    /// `resolve_completed`: pay every fulfilled obligation and record it.
    fn settle_fulfilled(&mut self) -> Vec<ContractOutcome> {
        let outcomes = contracts::resolve_completed(&mut self.board, self.world.day);
        for outcome in &outcomes {
            self.note_contract_on_books(outcome);
        }
        outcomes
    }

    fn expire_contracts(&mut self) -> Vec<ContractOutcome> {
        let outcomes = contracts::tick_contracts(&mut self.board, self.world.day, None);
        for outcome in &outcomes {
            self.note_contract_on_books(outcome);
        }
        outcomes
    }

    /// `GameSession.advance` files a `contract_failure` claim for expiry and
    /// abandonment before infrastructure upkeep.
    fn file_contract_claims(&mut self, outcomes: &[ContractOutcome]) -> Vec<String> {
        let day = self.world.day;
        let mut notes = Vec::new();
        for outcome in outcomes {
            if outcome.outcome_type != "expired" && outcome.outcome_type != "abandoned" {
                continue;
            }
            let loss = outcome.trust_delta.abs() * 50 + outcome.standing_delta.abs() * 30;
            let claims = infrastructure::resolve_claim(
                &mut self.infra,
                &mut self.world.captain,
                "contract_failure",
                loss,
                day,
                "",
                &outcome.contract_id,
                "",
            );
            notes.extend(format_claim_notes(&claims));
        }
        notes
    }

    fn tick_upkeep(&mut self) -> Vec<String> {
        let day = self.world.day;
        let mut notes =
            infrastructure::tick_infrastructure(&mut self.infra, &mut self.world.captain, day);
        let seized = notes
            .iter()
            .any(|message| message.to_lowercase().contains("seized"));
        if seized {
            let claims = infrastructure::resolve_claim(
                &mut self.infra,
                &mut self.world.captain,
                "cargo_damage",
                100,
                day,
                "",
                "",
                "",
            );
            if !self.oracle_compat {
                notes.extend(format_claim_notes(&claims));
            }
        }
        let credit_notes =
            infrastructure::tick_credit(&mut self.infra, &mut self.world.captain, day);
        for message in &credit_notes {
            if message.contains("DEFAULT") {
                let trust = self.world.captain.standing.commercial_trust;
                self.world.captain.standing.commercial_trust = 0.max(trust - 15);
            }
        }
        notes.extend(credit_notes);
        notes
    }

    fn project_books(&mut self) {
        self.books.banked = self.infra.banked_total();
        self.books.credit_owed = match self.infra.credit.as_ref() {
            Some(credit) if !self.oracle_compat => credit
                .outstanding
                .saturating_add(credit.interest_accrued)
                .max(0),
            _ => 0,
        };
        self.books.warehouses = self
            .infra
            .warehouses
            .iter()
            .map(|lease| WarehouseSite {
                port_id: lease.port_id.clone(),
                active: lease.active,
            })
            .collect();
        self.books.brokers = self
            .infra
            .brokers
            .iter()
            .map(|broker| BrokerSite {
                region: broker.region.clone(),
                active: broker.active,
                tier: broker.tier.clone(),
            })
            .collect();
        self.books.licenses = self
            .infra
            .licenses
            .iter()
            .map(|license| ActiveLicense {
                license_id: license.license_id.clone(),
                active: license.active,
            })
            .collect();
        self.books.policies = self.infra.policies.len() as i64;
        self.books.claims_paid = self
            .infra
            .claims
            .iter()
            .filter(|claim| !claim.denied && claim.payout > 0)
            .count() as i64;
        self.books.credit = self.infra.credit.as_ref().and_then(|credit| {
            let visible = credit.active
                || credit.outstanding != 0
                || credit.interest_accrued != 0
                || credit.defaults != 0
                || credit.total_borrowed != 0
                || credit.total_repaid != 0;
            if !visible {
                return None;
            }
            Some(CreditBook {
                total_borrowed: credit.total_borrowed,
                defaults: credit.defaults,
                active: credit.active,
                total_repaid: credit.total_repaid,
            })
        });
    }

    fn lease_warehouse(&mut self, tier: &str) -> Result<(), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or_else(|| SimError::Rejected("Must be docked to lease a warehouse".to_string()))?;
        let catalog = content::content();
        let Some(spec) = catalog.warehouse_tier(tier).cloned() else {
            return Err(SimError::Rejected(format!(
                "Unknown warehouse tier: {tier}"
            )));
        };
        if !catalog
            .port_warehouse_tiers(&port_id)
            .iter()
            .any(|offered| offered == tier)
        {
            let name = self
                .world
                .port(&port_id)
                .map(|port| port.name.clone())
                .unwrap_or(port_id);
            return Err(SimError::Rejected(format!(
                "{tier} warehouse is not available at {name}"
            )));
        }
        let day = self.world.day;
        infrastructure::lease_warehouse(
            &mut self.infra,
            &mut self.world.captain,
            &port_id,
            &spec,
            day,
        )?;
        self.project_books();
        Ok(())
    }

    fn open_broker(&mut self, region: &str, tier: &str) -> Result<(), SimError> {
        let Some(spec) = content::content().broker(region, tier).cloned() else {
            return Err(SimError::Rejected(format!(
                "Unknown broker: {region} {tier}"
            )));
        };
        let day = self.world.day;
        infrastructure::open_broker_office(
            &mut self.infra,
            &mut self.world.captain,
            region,
            &spec,
            day,
        )?;
        self.project_books();
        Ok(())
    }

    fn purchase_license(&mut self, license_id: &str) -> Result<(), SimError> {
        let Some(spec) = content::content().license(license_id).cloned() else {
            return Err(SimError::Rejected(format!("Unknown license: {license_id}")));
        };
        let day = self.world.day;
        let standing = self.world.captain.standing.clone();
        infrastructure::purchase_license(
            &mut self.infra,
            &mut self.world.captain,
            &spec,
            &standing,
            day,
        )?;
        self.project_books();
        Ok(())
    }

    fn dry_dock(&mut self, ship_name: Option<&str>) -> Result<(), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or_else(|| SimError::Rejected("Must be docked".to_string()))?;
        let port_name = self
            .world
            .port(&port_id)
            .map(|port| port.name.clone())
            .unwrap_or_else(|| port_id.clone());
        let has_yard = self
            .world
            .port(&port_id)
            .is_some_and(|port| port.has_feature("shipyard"));
        if !has_yard {
            return Err(SimError::Rejected(format!("{port_name} has no shipyard")));
        }
        let repair = self
            .world
            .port(&port_id)
            .map(|port| port.repair_cost)
            .unwrap_or(0);
        let service = dry_dock_service(&self.world.captain.standing, &port_id);
        if let Some(name) = ship_name {
            return self.dry_dock_fleet_ship(&port_id, name, repair, service);
        }
        infrastructure::dry_dock(&mut self.world.captain, repair, service)?;
        Ok(())
    }

    /// `GameSession.dry_dock` when a fleet hull is named.
    ///
    /// The ship must be docked at this port. The match is the display name or
    /// the template id, case-insensitive. Cost and the hull restore are
    /// `_do_dry_dock`: template `hull_max` at 5× the repair rate.
    fn dry_dock_fleet_ship(
        &mut self,
        port_id: &str,
        name: &str,
        repair_cost: i64,
        service: f64,
    ) -> Result<(), SimError> {
        let wanted = name.to_lowercase();
        let index = self.world.captain.fleet.iter().position(|owned| {
            owned.docked_port_id == port_id
                && (owned.ship.name.to_lowercase() == wanted
                    || owned.ship.template_id.to_lowercase() == wanted)
        });
        let Some(index) = index else {
            return Err(SimError::Rejected(format!(
                "No ship named '{name}' docked at this port"
            )));
        };
        let (template_id, hull_max, hull) = {
            let ship = &self.world.captain.fleet[index].ship;
            (ship.template_id.clone(), ship.hull_max, ship.hull)
        };
        let Some(template_hull) = content::content()
            .ship(&template_id)
            .map(|ship| ship.hull_max)
        else {
            return Err(SimError::Rejected("Unknown ship template".to_string()));
        };
        let degradation = template_hull - hull_max;
        if degradation <= 0 {
            return Err(SimError::Rejected("Ship hull is not degraded".to_string()));
        }
        let cost_per = 1.max(py_trunc(repair_cost as f64 * service * 5.0));
        let cost = degradation * cost_per;
        if cost > self.world.captain.silver {
            return Err(SimError::Rejected(format!(
                "Need {cost} silver for dry dock ({degradation} points at {cost_per}/point), have {}",
                self.world.captain.silver
            )));
        }
        self.world.captain.silver -= cost;
        let ship = &mut self.world.captain.fleet[index].ship;
        ship.hull_max = template_hull;
        ship.hull = (hull + degradation).min(ship.hull_max);
        Ok(())
    }

    fn insurance_region(&self) -> String {
        if self.world.voyage.status == VoyageStatus::AtSea {
            return self
                .world
                .port(&self.world.voyage.destination_id)
                .map(|port| port.region.clone())
                .unwrap_or_else(|| "Mediterranean".to_string());
        }
        current_port_id(&self.world)
            .and_then(|port_id| self.world.port(port_id))
            .map(|port| port.region.clone())
            .unwrap_or_else(|| "Mediterranean".to_string())
    }

    fn heal_injuries(&mut self) -> Vec<String> {
        if self.world.captain.injuries.is_empty() {
            return Vec::new();
        }
        let in_port = self.world.voyage.status != VoyageStatus::AtSea;
        let bay = self.world.captain.ship.as_ref().is_some_and(|ship| {
            ship.upgrades
                .iter()
                .any(|upgrade| upgrade.upgrade_id == "surgeons_bay")
        });
        let party_bonus = companion::party_combat_bonus(&self.world.captain);
        let surgeon_aboard = party_bonus.heal_rate_bonus > 0.0;
        if !(in_port || bay || surgeon_aboard) {
            return Vec::new();
        }
        let extra_days = py_trunc(party_bonus.heal_rate_bonus).max(0);
        let before = self.world.captain.injuries.clone();
        let medicines = self
            .world
            .captain
            .cargo
            .iter()
            .any(|item| item.good_id == "medicines");
        let after = injuries::heal_injury_tick(&before, 1 + extra_days, true, medicines);
        let notes = heal_notes(&before, &after);
        self.world.captain.injuries = after;
        notes
    }

    /// Buy a hull at a shipyard. The old hull joins the fleet until
    /// [`naval::max_fleet_size`] is full, then it sells for 40%.
    pub fn buy_ship(&mut self, ship_id: &str) -> Result<(), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or_else(|| SimError::Sentence("Must be docked".into()))?;
        let port_name = self
            .world
            .port(&port_id)
            .ok_or_else(|| SimError::Sentence("Must be docked".into()))?
            .name
            .clone();
        let shipyard = self
            .world
            .port(&port_id)
            .is_some_and(|port| port.has_feature("shipyard"));
        if !shipyard {
            return Err(SimError::Sentence(format!("{port_name} has no shipyard")));
        }
        let template = content::content()
            .ship(ship_id)
            .cloned()
            .ok_or_else(|| SimError::Sentence(format!("Unknown ship: {ship_id}")))?;
        let current_id = self
            .world
            .captain
            .ship
            .as_ref()
            .map(|ship| ship.template_id.clone())
            .ok_or(SimError::NoShip)?;
        if template.id == current_id {
            return Err(SimError::Sentence("You already have this ship".into()));
        }
        if template.price > self.world.captain.silver {
            return Err(SimError::NeedSilver {
                need: template.price,
                have: self.world.captain.silver,
            });
        }
        let trust = self.world.captain.standing.commercial_trust;
        let fleet_limit = naval::max_fleet_size(trust);
        let fleet_count = self.world.captain.fleet.len() as i64 + 1;
        if fleet_count < fleet_limit {
            let old = self.world.captain.ship.take().ok_or(SimError::NoShip)?;
            self.world.captain.fleet.push(crate::model::FleetShip {
                ship: old,
                docked_port_id: port_id,
                cargo: Vec::new(),
            });
        } else if let Some(old) = self.world.captain.ship.as_ref() {
            let price = content::content()
                .ship(&old.template_id)
                .map(|ship| ship.price)
                .unwrap_or(0);
            self.world.captain.silver += py_trunc(price as f64 * 0.4);
        }
        self.world.captain.silver -= template.price;
        self.world.captain.ship = Some(crate::model::Ship::from_template(&template));
        trim_cargo(&mut self.world.captain.cargo, template.cargo_capacity);
        Ok(())
    }

    pub fn install_upgrade(&mut self, upgrade_id: &str) -> Result<(), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or_else(|| SimError::Sentence("Must be docked".into()))?;
        let port_name = self
            .world
            .port(&port_id)
            .ok_or_else(|| SimError::Sentence("Must be docked".into()))?
            .name
            .clone();
        if !self
            .world
            .port(&port_id)
            .is_some_and(|port| port.has_feature("shipyard"))
        {
            return Err(SimError::Sentence(format!("{port_name} has no shipyard")));
        }
        let template = content::content()
            .upgrade(upgrade_id)
            .cloned()
            .ok_or_else(|| SimError::Sentence(format!("Unknown upgrade: {upgrade_id}")))?;
        let ship = self.world.captain.ship.as_ref().ok_or(SimError::NoShip)?;
        if ship.upgrades.len() as i64 >= ship.upgrade_slots {
            return Err(SimError::Sentence(format!(
                "No upgrade slots remaining ({}/{} used)",
                ship.upgrade_slots, ship.upgrade_slots
            )));
        }
        if template.price > self.world.captain.silver {
            return Err(SimError::NeedSilver {
                need: template.price,
                have: self.world.captain.silver,
            });
        }
        self.world.captain.silver -= template.price;
        let day = self.world.day;
        self.world
            .captain
            .ship
            .as_mut()
            .ok_or(SimError::NoShip)?
            .upgrades
            .push(InstalledUpgrade {
                upgrade_id: upgrade_id.to_string(),
                installed_day: day,
            });
        Ok(())
    }

    pub fn remove_upgrade(&mut self, upgrade_id: &str) -> Result<(), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or_else(|| SimError::Sentence("Must be docked".into()))?;
        let port_name = self
            .world
            .port(&port_id)
            .ok_or_else(|| SimError::Sentence("Must be docked".into()))?
            .name
            .clone();
        if !self
            .world
            .port(&port_id)
            .is_some_and(|port| port.has_feature("shipyard"))
        {
            return Err(SimError::Sentence(format!("{port_name} has no shipyard")));
        }
        let ship = self.world.captain.ship.as_mut().ok_or(SimError::NoShip)?;
        if let Some(index) = ship
            .upgrades
            .iter()
            .position(|upgrade| upgrade.upgrade_id == upgrade_id)
        {
            ship.upgrades.remove(index);
            return Ok(());
        }
        Err(SimError::Sentence(format!(
            "Upgrade not installed: {upgrade_id}"
        )))
    }

    pub fn transfer_cargo(
        &mut self,
        good_id: &str,
        qty: i64,
        from_ship: &str,
        to_ship: &str,
    ) -> Result<(), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or_else(|| SimError::Sentence("Must be docked".into()))?;
        fleet::transfer_cargo(
            &mut self.world.captain,
            good_id,
            qty,
            from_ship,
            to_ship,
            &port_id,
        )
        .map_err(SimError::Sentence)
    }

    /// Buy one item from a merchant at the current port (`buy_from_merchant`).
    ///
    /// The price is catalog cost times that merchant's markup. Purchase does
    /// not write provenance or a quality tier. Python creates provenance on a
    /// named kill, and combat treats a missing tier as standard.
    pub fn buy_gear(&mut self, gear_id: &str) -> Result<(), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or_else(|| SimError::Sentence("Must be docked".into()))?;
        let region = self
            .world
            .port(&port_id)
            .map(|port| port.region.clone())
            .ok_or_else(|| SimError::Sentence("Must be docked".into()))?;
        let merchants = content::content().merchants_at(&port_id);
        if merchants.is_empty() {
            return Err(SimError::Sentence("Unknown merchant".into()));
        }
        let stocked = merchants.iter().find(|merchant| {
            merchant_inventory(merchant, &region)
                .iter()
                .any(|item| item.item_id == gear_id)
        });
        let merchant = stocked.copied().unwrap_or(merchants[0]);
        let inventory = merchant_inventory(merchant, &region);
        let Some(entry) = inventory.into_iter().find(|item| item.item_id == gear_id) else {
            return Err(SimError::Sentence(format!(
                "{} doesn't sell {gear_id}",
                merchant.name
            )));
        };
        if entry.item_type == "ammo" {
            if let Some(ammo) = content::content().ammo(gear_id) {
                let has_launcher = match ammo.weapon_type.as_str() {
                    "firearm" => self.world.captain.firearm.is_some(),
                    "mechanical" => self.world.captain.mechanical.is_some(),
                    _ => false,
                };
                if !has_launcher {
                    return Err(SimError::Rejected(format!(
                        "Need a {} weapon before buying {}.",
                        ammo.weapon_type, ammo.name
                    )));
                }
            }
        }
        let total = entry.silver_cost;
        if total > self.world.captain.silver {
            return Err(SimError::NeedSilver {
                need: total,
                have: self.world.captain.silver,
            });
        }
        self.world.captain.silver -= total;
        apply_purchased_item(&mut self.world.captain, &entry.item_type, gear_id, 1);
        Ok(())
    }

    /// `portlight maintain`. The blacksmith discount is applied here, as in
    /// the CLI, not inside `weapon_quality.maintain_weapon`.
    pub fn maintain_weapon(&mut self, weapon_id: &str) -> Result<(), SimError> {
        let _port = current_port_id(&self.world)
            .ok_or_else(|| SimError::Sentence("Must be docked".into()))?;
        if !self.oracle_compat && !captain_owns_weapon(&self.world.captain, weapon_id) {
            return Err(SimError::Rejected(format!("You do not own '{weapon_id}'.")));
        }
        let base = weapon_quality::maintenance_cost(&self.world.captain.weapon_quality, weapon_id);
        let level = skills::skill_level(&self.world.captain.skills, "blacksmith");
        let cost = skills::apply_maintenance_discount(base, level);
        if self.world.captain.silver < cost {
            return Err(SimError::Sentence(format!(
                "Maintenance costs {cost} silver. You have {}.",
                self.world.captain.silver
            )));
        }
        self.world.captain.silver -= cost;
        self.world.captain.set_usage(weapon_id, 0);
        Ok(())
    }

    /// `portlight smith`. Upgrades weapon quality by one tier at a shipyard
    /// port, applying the blacksmith upgrade discount and advancing the
    /// calendar by the tier's upgrade days.
    pub fn upgrade_weapon(&mut self, weapon_id: &str) -> Result<String, SimError> {
        let port_id = current_port_id(&self.world)
            .ok_or_else(|| SimError::Sentence("Must be docked".into()))?;
        let at_smith = self
            .world
            .port(port_id)
            .is_some_and(|port| port.features.iter().any(|feature| feature == "shipyard"));
        if !at_smith {
            return Err(SimError::Rejected(
                "No smith at this port. Visit a port with a shipyard.".into(),
            ));
        }
        if !self.oracle_compat && !captain_owns_weapon(&self.world.captain, weapon_id) {
            return Err(SimError::Rejected(format!("You do not own '{weapon_id}'.")));
        }
        let current = self.world.captain.quality_of(weapon_id).to_string();
        let Some(new_quality) = weapon_quality::next_tier(&current).map(str::to_string) else {
            return Err(SimError::Rejected(
                "Already masterwork quality. This weapon cannot be improved further.".into(),
            ));
        };
        let base = weapon_quality::upgrade_cost(&current);
        let level = skills::skill_level(&self.world.captain.skills, "blacksmith");
        let cost = skills::apply_upgrade_discount(base, level);
        if self.world.captain.silver < cost {
            return Err(SimError::Rejected(format!(
                "Upgrade costs {cost} silver. You have {}.",
                self.world.captain.silver
            )));
        }
        let days = weapon_quality::upgrade_days(&current);
        self.world.captain.silver -= cost;
        self.world.captain.set_quality(weapon_id, &new_quality);
        self.world.captain.set_usage(weapon_id, 0);
        sync_equipped_quality(&mut self.world.captain, weapon_id, &new_quality);
        for _ in 0..days {
            self.advance()?;
        }
        Ok(new_quality)
    }

    /// `portlight field-repair`. Restores a worn or rusted weapon up to the
    /// captain's field-repair cap and resets usage.
    pub fn field_repair_weapon(&mut self, weapon_id: &str) -> Result<(), SimError> {
        if !self.oracle_compat && !captain_owns_weapon(&self.world.captain, weapon_id) {
            return Err(SimError::Rejected(format!("You do not own '{weapon_id}'.")));
        }
        let level = skills::skill_level(&self.world.captain.skills, "blacksmith");
        let mut quality: std::collections::BTreeMap<String, String> =
            self.world.captain.weapon_quality.iter().cloned().collect();
        let mut usage: std::collections::BTreeMap<String, i64> =
            self.world.captain.weapon_usage.iter().cloned().collect();
        skills::field_repair_weapon(weapon_id, &mut quality, &mut usage, level)
            .map_err(SimError::Rejected)?;
        if let Some(new_q) = quality.get(weapon_id) {
            self.world.captain.set_quality(weapon_id, new_q);
            sync_equipped_quality(&mut self.world.captain, weapon_id, new_q);
        }
        if let Some(&u) = usage.get(weapon_id) {
            self.world.captain.set_usage(weapon_id, u);
        }
        Ok(())
    }

    fn note_contract_on_books(&mut self, outcome: &ContractOutcome) {
        self.world.captain.silver = self
            .world
            .captain
            .silver
            .saturating_add(outcome.silver_delta);
        if !self.oracle_compat {
            self.world.captain.standing.commercial_trust =
                (self.world.captain.standing.commercial_trust + outcome.trust_delta).clamp(0, 100);
            if let Some(region) = self
                .world
                .port(&outcome.destination_port_id)
                .map(|port| port.region.clone())
            {
                if outcome.standing_delta != 0 {
                    let cur = self.world.captain.standing.regional_of(&region);
                    self.world
                        .captain
                        .standing
                        .set_regional(&region, (cur + outcome.standing_delta).clamp(0, 100));
                }
                if outcome.heat_delta != 0 {
                    let cur = self.world.captain.standing.heat_of(&region);
                    self.world
                        .captain
                        .standing
                        .set_heat(&region, (cur + outcome.heat_delta).clamp(0, 100));
                }
            }
        }
        self.books.completed_contracts.push(CompletedContract {
            outcome_type: outcome.outcome_type.clone(),
            family: Some(outcome.family.clone()),
            summary: outcome.summary.clone(),
        });
    }

    /// `GameSession._refresh_board`. Draws `self.rng`, the session stream.
    ///
    /// Offer weights use [`infrastructure::board_effects`] for the port's
    /// region. Arrival and a later in-port view both use this. Only
    /// [`Session::refresh_new_game_board`] substitutes `Random(seed + 7919)`.
    fn refresh_contract_board(&mut self) {
        let Some(port_id) = current_port_id(&self.world).map(str::to_string) else {
            return;
        };
        if self.board.last_refresh_day == self.world.day {
            return;
        }
        let captain_type = self.world.captain.captain_type.clone();
        let rank = self
            .world
            .captain
            .ship
            .as_ref()
            .map(|ship| content::ship_class_rank(&ship.template_id))
            .unwrap_or(0);
        let max_offers = self.board.max_offers;
        let offers = {
            let Session {
                world, rng, infra, ..
            } = self;
            let region = world
                .port(&port_id)
                .map(|port| port.region.clone())
                .unwrap_or_default();
            let effects = infrastructure::board_effects(infra, &region);
            contracts::generate_offers(
                world,
                &port_id,
                &captain_type,
                Some(rank),
                max_offers,
                rng,
                &effects,
            )
        };
        self.board.offers = offers;
        self.board.last_refresh_day = self.world.day;
    }

    /// New-game board only: save the session RNG, draw `Random(seed + 7919)`, restore.
    fn refresh_new_game_board(&mut self) {
        let seed = self.world.seed;
        let saved = std::mem::replace(&mut self.rng, PyRandom::from_seed(seed.wrapping_add(7919)));
        self.refresh_contract_board();
        self.rng = saved;
    }

    /// Learn a fighting style at the current port (`portlight train`).
    ///
    /// On success the style's silver is spent, then the clock advances
    /// `training_days` times through [`Session::advance`].
    pub fn train_crew(&mut self, style_id: &str) -> Result<(), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or(SimError::MustBeDockedToTrain)?;
        let injured = injuries::injured_body_parts(&self.world.captain.injuries);
        if let Some(error) = training::can_learn_style(
            &self.world.captain.learned_styles,
            &injured,
            self.world.captain.silver,
            &port_id,
            style_id,
        ) {
            return Err(SimError::Rejected(error));
        }
        let days = training::learn_style(
            &mut self.world.captain.learned_styles,
            &mut self.world.captain.silver,
            style_id,
        );
        for _ in 0..days {
            self.advance()?;
        }
        Ok(())
    }

    /// Equip or unequip a learned fighting style (`portlight equip-style`).
    ///
    /// Passing `None` or an empty string clears `active_style`.
    pub fn equip_style(&mut self, style_id: Option<&str>) -> Result<(), SimError> {
        let Some(id) = style_id.filter(|id| !id.is_empty()) else {
            self.world.captain.active_style = None;
            return Ok(());
        };
        if !self.world.captain.learned_styles.iter().any(|s| s == id) {
            return Err(SimError::Rejected(format!("You haven't learned {id}.")));
        }
        let injured = injuries::injured_body_parts(&self.world.captain.injuries);
        if !training::style_usable(id, &injured) {
            return Err(SimError::Rejected(
                "Your injuries prevent using this style.".into(),
            ));
        }
        self.world.captain.active_style = Some(id.to_string());
        Ok(())
    }

    /// Recruit a companion at the current port (`portlight recruit`).
    ///
    /// Hire cost is subtracted here, then [`companion::recruit`] records the
    /// companion. That is the CLI order.
    pub fn recruit_companion(&mut self, companion_id: &str) -> Result<(), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or(SimError::MustBeDockedToRecruit)?;
        if let Some(error) = companion::can_recruit(&self.world.captain, companion_id, &port_id) {
            return Err(SimError::Rejected(error));
        }
        let cost = content::content()
            .companion(companion_id)
            .expect("can_recruit accepted this companion")
            .hire_cost;
        self.world.captain.silver -= cost;
        companion::recruit(&mut self.world.captain, companion_id, self.world.day);
        if companion::party_combat_bonus(&self.world.captain).trade_bonus > 0.0 {
            self.at_opening_prices = false;
            reprice_all(&mut self.world, !self.oracle_compat);
        }
        Ok(())
    }

    /// Dismiss a companion from the party (`portlight dismiss`).
    pub fn dismiss_companion(&mut self, companion_id: &str) -> Result<(), SimError> {
        if let Some(error) = companion::dismiss(&mut self.world.captain, companion_id) {
            return Err(SimError::Rejected(error));
        }
        self.at_opening_prices = false;
        reprice_all(&mut self.world, !self.oracle_compat);
        Ok(())
    }

    /// Learn the next level of a skill (`portlight learn-skill`).
    ///
    /// Python spends silver and training days, not a separate point currency.
    /// This method is that spend: pay the level cost, then advance one session
    /// day per training day.
    pub fn spend_skill_point(&mut self, skill_id: &str) -> Result<(), SimError> {
        let port_id = current_port_id(&self.world)
            .map(str::to_string)
            .ok_or(SimError::MustBeDockedToLearnSkill)?;
        let skill_id = skills::resolve_skill_id(skill_id);
        if let Some(error) = skills::can_learn_skill(
            &self.world.captain.skills,
            self.world.captain.silver,
            &port_id,
            &skill_id,
        ) {
            return Err(SimError::Rejected(error));
        }
        let (silver, days) = skills::learn_skill(
            &mut self.world.captain.skills,
            self.world.captain.silver,
            &skill_id,
        );
        self.world.captain.silver = silver;
        for _ in 0..days {
            self.advance()?;
        }
        Ok(())
    }

    /// `GameSession.tick_sea_captain_agency`.
    ///
    /// The CLI and the TUI call this after each sea day. It is not part of
    /// [`Session::advance`]. In port, or with no world at sea, the result is
    /// `(None, false, [])`.
    ///
    /// Silver gifts are applied immediately. An ambush or challenge consumes
    /// the same RNG draws as `create_encounter` (faction, captain, then one
    /// `random()` for ship speed), writes [`PendingDuel`], and returns the
    /// encounter. `ambush` is true only when the verb is `ambush`; that
    /// encounter's phase is `naval`.
    pub fn tick_sea_captain_agency(
        &mut self,
    ) -> (Option<EncounterState>, bool, Vec<(String, String)>) {
        if self.world.voyage.status != VoyageStatus::AtSea {
            return (None, false, Vec::new());
        }
        let region = encounter::voyage_region(&self.world);
        let actions = memory::tick_captain_agency(
            &self.world.captain_memories,
            &region,
            self.world.captain.silver,
            self.world.day,
            &mut self.rng,
        );
        let mut notices = Vec::new();
        let mut encounter = None;
        let mut ambush = false;
        for action in actions {
            notices.push((action.effect_type.clone(), action.message));
            if action.effect_type == "silver" {
                self.world.captain.silver += action.effect_value;
            } else if action.effect_type == "encounter" && encounter.is_none() {
                let Some(mut rolled) =
                    encounter::create_encounter(&self.world, &mut self.rng, None)
                else {
                    continue;
                };
                rolled.enemy_captain_id = action.captain_id.clone();
                rolled.enemy_captain_name = action.captain_name.clone();
                if let Some(captain) = content::content().pirate(&action.captain_id) {
                    rolled.enemy_faction_id = captain.faction_id.clone();
                    rolled.enemy_personality = captain.personality.clone();
                    rolled.enemy_strength = captain.strength;
                }
                rolled.enemy_region = region.clone();
                if action.verb == "ambush" {
                    rolled.phase = "naval".to_string();
                    ambush = true;
                }
                self.world.pending_duel = Some(PendingDuel {
                    captain_id: rolled.enemy_captain_id.clone(),
                    captain_name: rolled.enemy_captain_name.clone(),
                    faction_id: rolled.enemy_faction_id.clone(),
                    personality: rolled.enemy_personality.clone(),
                    strength: rolled.enemy_strength,
                    region: rolled.enemy_region.clone(),
                });
                self.player_combat = None;
                self.opponent_combat = None;
                self.encounter = Some(rolled.clone());
                encounter = Some(rolled);
                break;
            }
        }
        (encounter, ambush, notices)
    }

    /// Seed one captain memory. Encounter resolution will call the same
    /// record; the `remember` script command uses this so a sea-day golden
    /// can fire agency without the encounter machine.
    pub fn remember_captain(&mut self, captain_id: &str, outcome: &str) -> Result<(), SimError> {
        if content::content().pirate(captain_id).is_none() {
            return Err(SimError::UnknownPirate(captain_id.to_string()));
        }
        let region = encounter::voyage_region(&self.world);
        let day = self.world.day;
        let memory = memory::get_or_create_memory(&mut self.world.captain_memories, captain_id);
        memory::record_encounter(memory, day, &region, outcome, false, false, 0);
        Ok(())
    }
}

fn injury_catalog_name(injury_id: &str) -> Option<String> {
    content::content()
        .injury(injury_id)
        .map(|def| def.name.clone())
}

fn same_wound(before: &Injury, after: &Injury) -> bool {
    if before.injury_id != after.injury_id || before.acquired_day != after.acquired_day {
        return false;
    }
    match (before.heal_remaining, after.heal_remaining) {
        (None, None) => true,
        (Some(old), Some(new)) => new <= old,
        _ => false,
    }
}

/// Catalog lines for wounds that closed or lost days. Permanent wounds and
/// unchanged wounds stay quiet.
fn heal_notes(before: &[Injury], after: &[Injury]) -> Vec<String> {
    let mut notes = Vec::new();
    let mut after_index = 0;
    for injury in before {
        let matched = after
            .get(after_index)
            .is_some_and(|next| same_wound(injury, next));
        if matched {
            let next = &after[after_index];
            after_index += 1;
            if let (Some(old), Some(remaining)) = (injury.heal_remaining, next.heal_remaining) {
                if remaining < old {
                    if let Some(name) = injury_catalog_name(&injury.injury_id) {
                        notes.push(format!("Healing: {name} ({remaining} days left)."));
                    }
                }
            }
        } else if injury.heal_remaining.is_some() {
            if let Some(name) = injury_catalog_name(&injury.injury_id) {
                notes.push(format!("Healed: {name}."));
            }
        }
    }
    notes
}

/// `merchant._apply_item`. Does not stamp quality or provenance.
fn apply_purchased_item(
    captain: &mut crate::model::Captain,
    item_type: &str,
    item_id: &str,
    qty: i64,
) {
    let catalog = content::content();
    match item_type {
        "melee" => {
            let Some(weapon) = catalog.melee_weapon(item_id) else {
                return;
            };
            captain.melee = Some(Weapon {
                id: weapon.id.clone(),
                name: weapon.name.clone(),
                kind: "melee".into(),
                quality: "standard".into(),
                ammo: 0,
            });
        }
        "armor" => {
            let Some(armor) = catalog.armor(item_id) else {
                return;
            };
            captain.armor = Some(Armor {
                id: armor.id.clone(),
                name: armor.name.clone(),
                armor_type: armor.armor_type.clone(),
                damage_reduction: armor.damage_reduction,
                dodge_penalty: armor.dodge_penalty,
                stamina_penalty: armor.stamina_penalty,
                quality: "standard".into(),
            });
        }
        "ranged" => {
            let Some(weapon) = catalog.ranged_weapon(item_id) else {
                return;
            };
            let carried = Weapon {
                id: weapon.id.clone(),
                name: weapon.name.clone(),
                kind: weapon.weapon_type.clone(),
                quality: "standard".into(),
                ammo: 0,
            };
            match weapon.weapon_type.as_str() {
                "firearm" => {
                    let mut carried = carried;
                    carried.ammo = captain.firearm.as_ref().map_or(0, |w| w.ammo);
                    captain.firearm = Some(carried);
                }
                "mechanical" => {
                    let mut carried = carried;
                    carried.ammo = captain.mechanical.as_ref().map_or(0, |w| w.ammo);
                    captain.mechanical = Some(carried);
                }
                "thrown" => {
                    if let Some(existing) =
                        captain.throwing.iter_mut().find(|item| item.id == item_id)
                    {
                        existing.ammo += qty;
                    } else {
                        let mut carried = carried;
                        carried.ammo = qty;
                        captain.throwing.push(carried);
                    }
                }
                _ => {}
            }
        }
        "ammo" => {
            let Some(ammo) = catalog.ammo(item_id) else {
                return;
            };
            let gained = ammo.quantity * qty;
            match ammo.weapon_type.as_str() {
                "firearm" => {
                    if let Some(weapon) = captain.firearm.as_mut() {
                        weapon.ammo += gained;
                    }
                }
                "mechanical" => {
                    if let Some(weapon) = captain.mechanical.as_mut() {
                        weapon.ammo += gained;
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}

fn sync_equipped_quality(captain: &mut crate::model::Captain, weapon_id: &str, new_quality: &str) {
    if let Some(melee) = captain.melee.as_mut().filter(|w| w.id == weapon_id) {
        melee.quality = new_quality.to_string();
    }
    if let Some(armor) = captain.armor.as_mut().filter(|a| a.id == weapon_id) {
        armor.quality = new_quality.to_string();
    }
    if let Some(firearm) = captain.firearm.as_mut().filter(|w| w.id == weapon_id) {
        firearm.quality = new_quality.to_string();
    }
    if let Some(mech) = captain.mechanical.as_mut().filter(|w| w.id == weapon_id) {
        mech.quality = new_quality.to_string();
    }
}

fn record_duel_standing(
    standing: &mut crate::model::Standing,
    faction_id: &str,
    player_won: bool,
    spared: bool,
) -> i64 {
    let delta = if player_won {
        if spared {
            5
        } else {
            2
        }
    } else {
        -2
    };
    if let Some(slot) = standing
        .underworld
        .iter_mut()
        .find(|(id, _)| id == faction_id)
    {
        let min_standing = if slot.1 < 0 { -100 } else { 0 };
        slot.1 = (slot.1 + delta).clamp(min_standing, 100);
    } else {
        standing
            .underworld
            .push((faction_id.to_string(), delta.clamp(0, 100)));
    }
    delta
}

fn trim_cargo(cargo: &mut Vec<crate::model::CargoItem>, mut capacity: i64) {
    if capacity < 0 {
        capacity = 0;
    }
    while !cargo.is_empty() && cargo.iter().map(|item| item.quantity).sum::<i64>() > capacity {
        let last_qty = cargo.last().map(|item| item.quantity).unwrap_or(0);
        if last_qty <= 0 {
            cargo.pop();
            continue;
        }
        let overflow = cargo.iter().map(|item| item.quantity).sum::<i64>() - capacity;
        let drop = last_qty.min(overflow);
        let last = cargo.last_mut().unwrap();
        if drop <= 0 {
            break;
        }
        let original_qty = last.quantity;
        last.quantity -= drop;
        if original_qty > 0 && last.cost_basis != 0 {
            last.cost_basis =
                py_trunc(last.cost_basis as f64 * last.quantity as f64 / original_qty as f64);
        }
        if last.quantity <= 0 {
            cargo.pop();
        }
    }
}

fn record_receipt(session: &mut Session, receipt: &TradeReceipt) {
    session.trade_seq += 1;
    session
        .books
        .note_receipt(receipt.action, receipt.total_price);
    session.receipts.push(receipt.clone());
}

/// `GameSession._pricing` (`app/session.py` lines 540–543) plus Quartermaster
/// companion `trade_bonus`.
///
/// Reads [`custom_captain::captain_template`], so a missing custom template
/// and an unknown captain type both price as the merchant.
fn pricing(world: &World) -> PricingDef {
    let mut mods = custom_captain::captain_template(world).pricing.clone();
    let trade_bonus = companion::party_combat_bonus(&world.captain).trade_bonus;
    if trade_bonus > 0.0 {
        mods.sell_price_mult += trade_bonus;
        mods.buy_price_mult = (mods.buy_price_mult - trade_bonus).max(0.5);
    }
    mods
}

fn current_port_id(world: &World) -> Option<&str> {
    if world.voyage.status == VoyageStatus::InPort {
        Some(world.voyage.destination_id.as_str())
    } else {
        None
    }
}

fn credit_rank(tier: &str) -> i64 {
    match tier {
        "merchant_line" => 1,
        "house_credit" => 2,
        "premier_commercial" => 3,
        _ => 0,
    }
}

fn captain_owns_weapon(captain: &crate::model::Captain, weapon_id: &str) -> bool {
    captain.melee.as_ref().is_some_and(|w| w.id == weapon_id)
        || captain.armor.as_ref().is_some_and(|a| a.id == weapon_id)
        || captain.firearm.as_ref().is_some_and(|w| w.id == weapon_id)
        || captain
            .mechanical
            .as_ref()
            .is_some_and(|w| w.id == weapon_id)
        || captain.throwing.iter().any(|w| w.id == weapon_id)
        || captain.weapon_quality.iter().any(|(id, _)| id == weapon_id)
}

fn format_claim_notes(claims: &[crate::model::InsuranceClaim]) -> Vec<String> {
    claims
        .iter()
        .filter_map(|claim| {
            if claim.payout > 0 {
                Some(format!(
                    "Insurance claim paid: +{} silver ({})",
                    claim.payout, claim.policy_id
                ))
            } else if !claim.denial_reason.is_empty() {
                Some(format!(
                    "Insurance claim denied ({}): {}",
                    claim.policy_id, claim.denial_reason
                ))
            } else {
                None
            }
        })
        .collect()
}

fn record_sea_consequences(
    world: &mut World,
    infra: &mut InfrastructureRecord,
    events: &[VoyageEvent],
    destination: &str,
) -> Vec<String> {
    let region = world
        .port(&world.voyage.destination_id)
        .map(|port| port.region.clone())
        .unwrap_or_else(|| "Mediterranean".to_string());
    let port_id = world.voyage.origin_id.clone();
    let day = world.day;
    let mut notes = Vec::new();
    for event in events {
        if event.event_type == voyage::EventType::Inspection {
            let seized = !event.cargo_lost.is_empty();
            reputation::record_inspection_outcome(
                &mut world.captain.standing,
                day,
                &port_id,
                &region,
                event.silver_delta.abs(),
                seized,
            );
        }
        notes.extend(settle_event_insurance(
            world,
            infra,
            event,
            destination,
            day,
        ));
    }
    notes
}

fn settle_event_insurance(
    world: &mut World,
    infra: &mut InfrastructureRecord,
    event: &VoyageEvent,
    destination: &str,
    day: i64,
) -> Vec<String> {
    let incident = event.event_type.as_str();
    let mut notes = Vec::new();
    if event.hull_delta < 0 {
        let claims = infrastructure::resolve_claim(
            infra,
            &mut world.captain,
            incident,
            event.hull_delta.abs() * 3,
            day,
            "",
            "",
            destination,
        );
        notes.extend(format_claim_notes(&claims));
    }
    for (good_id, qty) in &event.cargo_lost {
        let Some(good) = content::content().good(good_id) else {
            continue;
        };
        let category = good.category.clone();
        let value = good.base_price * qty;
        let claims = infrastructure::resolve_claim(
            infra,
            &mut world.captain,
            incident,
            value,
            day,
            &category,
            "",
            destination,
        );
        notes.extend(format_claim_notes(&claims));
    }
    notes
}

/// Set every port's shelf prices from its stock and the captain's modifiers.
///
/// `cap_scarcity` is on under the shipped rules, so a price set here is the
/// price the next order is charged. Python has no ceiling.
fn reprice_all(world: &mut World, cap_scarcity: bool) {
    let mods = pricing(world);
    for port in &mut world.ports {
        economy::recalculate_prices_ext(port, Some(&mods), cap_scarcity);
    }
}

struct RoleSpec {
    role: &'static str,
    name: &'static str,
    wage: i64,
    max_per_ship: Option<i64>,
}

fn role_spec(role: &str) -> Option<RoleSpec> {
    Some(match role {
        "sailor" => RoleSpec {
            role: "sailor",
            name: "Sailor",
            wage: 1,
            max_per_ship: None,
        },
        "gunner" => RoleSpec {
            role: "gunner",
            name: "Gunner",
            wage: 2,
            max_per_ship: Some(3),
        },
        "navigator" => RoleSpec {
            role: "navigator",
            name: "Navigator",
            wage: 3,
            max_per_ship: Some(1),
        },
        "surgeon" => RoleSpec {
            role: "surgeon",
            name: "Surgeon",
            wage: 3,
            max_per_ship: Some(1),
        },
        "marine" => RoleSpec {
            role: "marine",
            name: "Marine",
            wage: 2,
            max_per_ship: Some(4),
        },
        "quartermaster" => RoleSpec {
            role: "quartermaster",
            name: "Quartermaster",
            wage: 2,
            max_per_ship: Some(1),
        },
        _ => return None,
    })
}

fn role_count(ship: &crate::model::Ship, role: &str) -> i64 {
    match role {
        "sailor" => ship.sailors,
        "gunner" => ship.gunners,
        "navigator" => ship.navigators,
        "surgeon" => ship.surgeons,
        "marine" => ship.marines,
        "quartermaster" => ship.quartermasters,
        _ => 0,
    }
}

fn set_role_count(ship: &mut crate::model::Ship, role: &str, count: i64) {
    let count = count.max(0);
    match role {
        "sailor" => ship.sailors = count,
        "gunner" => ship.gunners = count,
        "navigator" => ship.navigators = count,
        "surgeon" => ship.surgeons = count,
        "marine" => ship.marines = count,
        "quartermaster" => ship.quartermasters = count,
        _ => {}
    }
}

fn officer_name(region: &str, rng: &mut PyRandom) -> String {
    let pool = content::content().officer_pool(region);
    pool[rng.choice_index(pool.len())].clone()
}

fn officer_trait(rng: &mut PyRandom) -> String {
    let traits = &content::content().officer_names.traits;
    traits[rng.choice_index(traits.len())].clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::recalculate_prices;

    /// What a claim pays each captain type, from the same table reward.
    fn claim_paid(captain_type: &str, target: &str) -> i64 {
        let mut session = Session::new("Ada", captain_type, 1, None).unwrap();
        session
            .world
            .captain
            .active_bounties
            .push(target.to_string());
        crate::memory::get_or_create_memory(&mut session.world.captain_memories, target)
            .times_defeated_by_player = 1;
        let before = session.world.captain.silver;
        let paid = session.claim_bounty(target).unwrap();
        assert_eq!(session.world.captain.silver, before + paid);
        paid
    }

    #[test]
    fn bounty_claim_reward_follows_the_captain_template() {
        // raj_the_quiet pays 120; scarlet_ana 150 (the table).
        for (target, table) in [("raj_the_quiet", 120), ("scarlet_ana", 150)] {
            for other in [
                "merchant",
                "navigator",
                "privateer",
                "corsair",
                "scholar",
                "merchant_prince",
                "dockhand",
                "smuggler",
            ] {
                assert_eq!(claim_paid(other, target), table, "{other} {target}");
            }
            let mult = crate::content::content()
                .captain("bounty_hunter")
                .unwrap()
                .bounty_reward_mult;
            let hunter = claim_paid("bounty_hunter", target);
            // The payout shown on a card is what the claim pays.
            for ty in ["bounty_hunter", "merchant"] {
                let session = Session::new("Ada", ty, 1, None).unwrap();
                assert_eq!(session.bounty_payout(table), claim_paid(ty, target), "{ty}");
            }
            if cfg!(feature = "python-base") {
                assert_eq!(mult, 1.0);
                assert_eq!(hunter, table);
            } else {
                assert_eq!(mult, 1.25);
                assert_eq!(
                    hunter,
                    crate::util::py_round(table as f64 * 1.25),
                    "{target}"
                );
            }
        }
    }

    #[test]
    fn the_payout_function_equals_the_claim_for_every_bounty_and_type() {
        // One assertion over the whole table: what a card shows (bounty_payout)
        // is what the claim pays, for every bounty and every starting captain.
        let types: Vec<String> = Session::starting_captains()
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(types.len(), 9);
        let table = crate::bounty::table_rewards();
        assert_eq!(table.len(), 8);
        for ty in &types {
            for (id, reward) in &table {
                let shown = Session::new("Ada", ty, 1, None)
                    .unwrap()
                    .bounty_payout(*reward);
                assert_eq!(claim_paid(ty, id), shown, "{ty} {id}");
            }
        }
    }

    #[test]
    fn hunter_and_privateer_claim_fixtures() {
        // Privateer pays the table; the hunter pays 25% more, half to even.
        assert_eq!(claim_paid("privateer", "raj_the_quiet"), 120);
        assert_eq!(claim_paid("privateer", "scarlet_ana"), 150);
        let (raj, ana) = if cfg!(feature = "python-base") {
            (120, 150)
        } else {
            (150, 188)
        };
        assert_eq!(claim_paid("bounty_hunter", "raj_the_quiet"), raj);
        assert_eq!(claim_paid("bounty_hunter", "scarlet_ana"), ana);
    }

    #[test]
    fn a_claim_changes_nothing_but_the_silver_for_the_hunter() {
        // Same bookkeeping as any other type: the bounty leaves the active
        // list and joins the claimed list; only the amount differs.
        for ty in ["bounty_hunter", "privateer"] {
            let mut session = Session::new("Ada", ty, 1, None).unwrap();
            session
                .world
                .captain
                .active_bounties
                .push("raj_the_quiet".to_string());
            crate::memory::get_or_create_memory(
                &mut session.world.captain_memories,
                "raj_the_quiet",
            )
            .times_defeated_by_player = 1;
            session.claim_bounty("raj_the_quiet").unwrap();
            assert!(session.world.captain.active_bounties.is_empty());
            assert_eq!(
                session.world.captain.claimed_bounties,
                vec!["raj_the_quiet"]
            );
            assert_eq!(
                session
                    .claim_bounty("raj_the_quiet")
                    .unwrap_err()
                    .to_string(),
                "No active bounty for this target"
            );
        }
    }

    fn price_rows(port: &crate::model::Port) -> Vec<(String, i64, i64)> {
        port.market
            .iter()
            .map(|slot| (slot.good_id.clone(), slot.buy_price, slot.sell_price))
            .collect()
    }

    fn assert_market(port: &crate::model::Port, mods: Option<&PricingDef>) {
        let mut expected = port.clone();
        recalculate_prices(&mut expected, mods);
        assert_eq!(price_rows(port), price_rows(&expected));
    }

    #[test]
    fn provision_uses_the_service_modifier() {
        let mut session = Session::new("Ada", "merchant", 1, Some("silva_bay")).unwrap();
        session.provision(4).unwrap();
        assert_eq!(session.world.captain.silver, 550 - 8);
        assert_eq!(session.world.captain.provisions, 34);

        session.world.captain.standing.set_port("silva_bay", 30);
        let before = session.world.captain.silver;
        session.provision(4).unwrap();
        assert_eq!(session.world.captain.silver, before - 4);

        assert!(
            (reputation::service_modifier(&session.world.captain.standing, "silva_bay") - 0.8)
                .abs()
                < 1e-9
        );
        session.world.captain.standing.set_port("silva_bay", 15);
        assert!(
            (reputation::service_modifier(&session.world.captain.standing, "silva_bay") - 0.9)
                .abs()
                < 1e-9
        );
        session.world.captain.standing.set_port("silva_bay", 5);
        assert!(
            (reputation::service_modifier(&session.world.captain.standing, "silva_bay") - 0.95)
                .abs()
                < 1e-9
        );
        session.world.captain.standing.set_port("silva_bay", 4);
        assert!(
            (reputation::service_modifier(&session.world.captain.standing, "silva_bay") - 1.0)
                .abs()
                < 1e-9
        );
    }

    #[test]
    fn upgraded_ship_save_round_trip() {
        let dir = std::env::temp_dir().join(format!("pl-upgraded-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mut session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        session.world.captain.silver = 5000;
        let vessel = session.world.captain.ship.as_mut().unwrap();
        vessel.upgrade_slots = 2;
        let (base_crew, base_hull) = (vessel.crew_max, vessel.hull_max);
        session.install_upgrade("hammock_deck").unwrap();
        session.install_upgrade("iron_strapping").unwrap();
        session
            .hire_crew(
                base_crew + 5 - session.world.captain.ship.as_ref().unwrap().crew,
                "sailor",
            )
            .unwrap();
        let vessel = session.world.captain.ship.as_mut().unwrap();
        vessel.hull = base_hull + 12;
        let expected = (vessel.crew, vessel.sailors, vessel.hull);
        assert_eq!(vessel.crew, base_crew + 5);
        for _ in 0..2 {
            session.save(&dir, "upgraded").unwrap();
            session = Session::load(&dir, "upgraded").unwrap().unwrap();
            assert!(!session.loaded_from_backup());
            let loaded = session.world.captain.ship.as_ref().unwrap();
            assert_eq!((loaded.crew, loaded.sailors, loaded.hull), expected);
            assert_eq!((loaded.crew_max, loaded.hull_max), (base_crew, base_hull));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_clamps_negative_silver() {
        let mut session = Session::new("Ada", "merchant", 1, None).unwrap();
        session.world.captain.silver = -3;
        let dir = std::env::temp_dir().join(format!("portlight-clamp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        session.save(&dir, "default").unwrap();
        assert_eq!(session.world().captain.silver, 0);
        let loaded = Session::load(&dir, "default").unwrap().unwrap();
        assert_eq!(loaded.world().captain.silver, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `GameSession.captain_template` (`app/session.py` lines 488–496) falls
    /// back to `CAPTAIN_TEMPLATES[MERCHANT]` on `KeyError` or `ValueError`.
    /// `_pricing` (lines 540–543) is what `buy`, `sell`, and `_recalc` read,
    /// including the reprice in `load` (line 536). A custom captain loaded
    /// from a save with no template has none registered, so those three trade
    /// at merchant prices. Voyage lookups do not. Every Python save is such a
    /// save. A Rust save keeps the template under `custom_captain`
    /// (`tests/save_recovery.rs`), so this test takes that key out first.
    #[test]
    fn custom_captain_loaded_without_a_template_trades_at_merchant_prices() {
        let spec = CustomCaptainSpec {
            trade_points: 7,
            sailing_points: 1,
            shadow_points: 1,
            reputation_points: 1,
            ..CustomCaptainSpec::default()
        };
        let mut session = Session::new_custom(&spec, 7, None).unwrap();
        let custom = custom_captain::build_custom_template(&spec);
        let merchant = content::content()
            .captain("merchant")
            .unwrap()
            .pricing
            .clone();
        assert_eq!(
            pricing(&session.world).buy_price_mult,
            custom.pricing.buy_price_mult
        );
        assert_ne!(custom.pricing.buy_price_mult, merchant.buy_price_mult);

        let port_id = session.world.voyage.destination_id.clone();
        session.buy("grain", 1).unwrap();
        let dock = session.world.port(&port_id).unwrap();
        assert_market(dock, Some(&custom.pricing));
        let custom_rows = price_rows(dock);
        let custom_quote = dock.slot("grain").unwrap().buy_price;
        let mut merchant_view = dock.clone();
        recalculate_prices(&mut merchant_view, Some(&merchant));
        assert_ne!(custom_rows, price_rows(&merchant_view));
        let second = session.buy("grain", 1).unwrap();
        assert_eq!(second.unit_price, custom_quote);

        let dir =
            std::env::temp_dir().join(format!("portlight-custom-pricing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = session.save(&dir, "default").unwrap();
        let mut raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(raw
            .as_object_mut()
            .unwrap()
            .remove("custom_captain")
            .is_some());
        std::fs::write(&path, serde_json::to_string_pretty(&raw).unwrap()).unwrap();
        let mut loaded = Session::load(&dir, "default").unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(loaded.world.captain.captain_type, "custom");
        assert!(loaded.world.custom_captain.is_none());
        assert!(custom_captain::active_captain(&loaded.world).is_none());
        assert_eq!(
            custom_captain::captain_template(&loaded.world).id,
            "merchant"
        );
        assert_eq!(
            pricing(&loaded.world).buy_price_mult,
            merchant.buy_price_mult
        );
        assert_eq!(
            pricing(&loaded.world).sell_price_mult,
            merchant.sell_price_mult
        );
        for port in &loaded.world.ports {
            assert_market(port, Some(&merchant));
        }
        let home = loaded.world.port(&port_id).unwrap().clone();
        let mut still_custom = home.clone();
        recalculate_prices(&mut still_custom, Some(&custom.pricing));
        assert_ne!(price_rows(&home), price_rows(&still_custom));

        let grain_buy = home.slot("grain").unwrap().buy_price;
        let bought = loaded.buy("grain", 1).unwrap();
        assert_eq!(bought.unit_price, grain_buy);
        assert_market(loaded.world.port(&port_id).unwrap(), Some(&merchant));

        let grain_sell = loaded
            .world
            .port(&port_id)
            .unwrap()
            .slot("grain")
            .unwrap()
            .sell_price;
        let sold = loaded.sell("grain", 1).unwrap();
        assert_eq!(sold.receipt.unit_price, grain_sell);
        assert_market(loaded.world.port(&port_id).unwrap(), Some(&merchant));

        loaded.world.captain.captain_type = "not_a_captain".to_string();
        loaded.world.custom_captain = Some(custom.to_captain_def());
        assert_eq!(
            pricing(&loaded.world).buy_price_mult,
            merchant.buy_price_mult
        );
        assert!(custom_captain::active_captain(&loaded.world).is_none());
        if let Some(port) = loaded.world.port_mut(&port_id) {
            for slot in &mut port.market {
                slot.buy_price = 7;
                slot.sell_price = 7;
            }
        }
        loaded.buy("grain", 1).unwrap();
        assert_market(loaded.world.port(&port_id).unwrap(), Some(&merchant));
        let mut unmodified = loaded.world.port(&port_id).unwrap().clone();
        recalculate_prices(&mut unmodified, None);
        assert_ne!(
            price_rows(loaded.world.port(&port_id).unwrap()),
            price_rows(&unmodified)
        );
    }

    #[test]
    fn new_game_board_restores_the_session_rng_and_a_later_refresh_draws_it() {
        let mut session = Session::new("Ada", "merchant", 42, None).unwrap();
        let mut expected = PyRandom::from_seed(42);
        assert_eq!(session.rng.random(), expected.random());
        session.available_contracts();
        assert_eq!(session.rng.random(), expected.random());

        session.world.day += 1;
        session.board.last_refresh_day = 0;
        let mut replay = session.rng.clone();
        let port_id = session.world.voyage.destination_id.clone();
        let captain_type = session.world.captain.captain_type.clone();
        let rank =
            content::ship_class_rank(&session.world.captain.ship.as_ref().unwrap().template_id);
        session.available_contracts();
        let region = session
            .world
            .port(&port_id)
            .map(|port| port.region.clone())
            .unwrap_or_default();
        let effects = infrastructure::board_effects(&session.infra, &region);
        let _ = contracts::generate_offers(
            &session.world,
            &port_id,
            &captain_type,
            Some(rank),
            session.board.max_offers,
            &mut replay,
            &effects,
        );
        assert_eq!(session.board.offers.len(), 5);
        assert_eq!(session.rng.random(), replay.random());
    }

    fn arrival_offer_ids(buy_broker: bool) -> Vec<String> {
        let mut session = Session::new("Ada", "merchant", 3, Some("porto_novo")).unwrap();
        if buy_broker {
            session
                .buy_infrastructure("broker", &["Mediterranean", "local"])
                .unwrap();
        }
        session.depart("silva_bay").unwrap();
        for _ in 0..3 {
            session.advance().unwrap();
        }
        assert_eq!(session.world.voyage.status, VoyageStatus::InPort);
        assert_eq!(session.world.voyage.destination_id, "silva_bay");
        session
            .board
            .offers
            .iter()
            .map(|offer| offer.id.clone())
            .collect()
    }

    #[test]
    fn mediterranean_broker_changes_the_arrival_board() {
        let plain = arrival_offer_ids(false);
        let brokered = arrival_offer_ids(true);
        assert_eq!(
            plain,
            [
                "bfa1f5a6baa9",
                "7a9217a2e769",
                "128577f008e6",
                "bd08f50eca37",
                "92f22cc4b019",
            ]
        );
        assert_eq!(
            brokered,
            [
                "bfa1f5a6baa9",
                "f32e94d6ebd1",
                "128577f008e6",
                "bd08f50eca37",
                "7c0f91e17b16",
            ]
        );
    }

    #[test]
    fn docked_broker_refresh_uses_board_effects() {
        fn redraw(buy_broker: bool) -> Vec<String> {
            let mut session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
            if buy_broker {
                session
                    .buy_infrastructure("broker", &["Mediterranean", "local"])
                    .unwrap();
            }
            session.world.day += 1;
            session
                .available_contracts()
                .into_iter()
                .map(|offer| offer.template_id)
                .collect()
        }
        let plain = redraw(false);
        let brokered = redraw(true);
        assert_ne!(plain, brokered);
        assert_eq!(
            plain,
            [
                "circ_indies_loop",
                "smug_fence_the_take",
                "short_tea_crisis",
                "proc_iron_forge",
                "smug_opium_run",
            ]
        );
        assert_eq!(
            brokered,
            [
                "circ_indies_loop",
                "proc_iron_forge",
                "ret_spice_restock",
                "smug_faction_supply",
                "smug_fence_the_take",
            ]
        );
    }

    #[test]
    fn completing_the_grain_famine_writes_the_books() {
        let mut session = Session::new("Ada", "merchant", 1, None).unwrap();
        let offer = "71773aae754b";
        let accepted = session.accept_contract(offer).unwrap();
        assert_eq!(accepted.good_id, "grain");
        assert_eq!(accepted.required_quantity, 23);
        // The fourth sea day is when the ship arrives, and the third day damages
        // 3 grain. Buy the loss up front so 23 still reaches Corsairs Rest.
        session.buy("grain", 26).unwrap();
        session.depart("corsairs_rest").unwrap();
        // Sea-culture draws sit between voyage days, so the third day is a storm
        // and arrival is the fourth sea day. Python seed 1 matches that.
        for _ in 0..4 {
            session.advance().unwrap();
        }
        assert_eq!(session.world.voyage.status, VoyageStatus::InPort);
        assert_eq!(session.world.voyage.destination_id, "corsairs_rest");
        let before_sell = session.world.captain.silver;
        let sale = session.sell("grain", 23).unwrap();
        assert_eq!(sale.contracts.len(), 1);
        assert_eq!(sale.contracts[0].outcome_type, "completed_bonus");
        assert_eq!(sale.contracts[0].silver_delta, 612);
        assert_eq!(
            sale.contracts[0].summary,
            "Delivered 23 grain to corsairs_rest (early bonus: +60 silver)"
        );
        assert_eq!(
            session.world.captain.silver,
            before_sell + sale.receipt.total_price + 612
        );
        assert_eq!(session.books.completed_contracts.len(), 1);
        let after_sell = session.world.captain.silver;
        let outcome = session.complete_contract(offer).unwrap();
        assert_eq!(outcome.silver_delta, 612);
        assert_eq!(session.world.captain.silver, after_sell);
        assert_eq!(session.books.completed_contracts.len(), 1);
        assert_eq!(
            session.books.completed_contracts[0].family.as_deref(),
            Some("shortage")
        );
        let detail = session
            .victory()
            .into_iter()
            .find(|path| path.path_id == "commercial_empire")
            .unwrap()
            .requirements
            .into_iter()
            .find(|req| req.description.contains("contracts"))
            .unwrap();
        assert_eq!(detail.detail, "Completed: 1");
    }

    #[test]
    fn an_accepted_contract_defaults_on_the_deadline() {
        let mut session = Session::new("Ada", "merchant", 1, None).unwrap();
        session.accept_contract("71773aae754b").unwrap();
        let mut expired = None;
        for _ in 0..20 {
            let turn = session.advance().unwrap();
            if !turn.contracts.is_empty() {
                expired = Some(turn.contracts);
                break;
            }
        }
        let outcomes = expired.expect("deadline");
        assert_eq!(outcomes[0].outcome_type, "expired");
        assert_eq!(outcomes[0].silver_delta, 0);
        assert_eq!(session.world.captain.wanted_level, 0);
        assert_eq!(session.books.completed_contracts[0].outcome_type, "expired");
        assert!(session.board.active.is_empty());
    }

    #[test]
    fn save_load_restores_active_contracts_and_breaches() {
        let mut session = Session::new("Ada", "merchant", 1, None).unwrap();
        let offer_id = session.board.offers[0].id.clone();
        session.accept_contract(&offer_id).unwrap();
        session.board.breaches.push(crate::model::BreachRecord {
            contract_id: offer_id.clone(),
            day: 2,
            port_id: "porto_novo".to_string(),
            family: session.board.active[0].family.clone(),
        });
        session.world.captain.wanted_level = 1;
        session.board.completed.push(ContractOutcome {
            contract_id: "done-1".to_string(),
            outcome_type: "completed".to_string(),
            silver_delta: 40,
            trust_delta: 1,
            standing_delta: 1,
            heat_delta: -1,
            completion_day: 3,
            summary: "Delivered 2 silk to porto_novo".to_string(),
            family: "luxury_discreet".to_string(),
            good_id: "silk".to_string(),
            required_quantity: 2,
            delivered_quantity: 2,
            destination_port_id: "porto_novo".to_string(),
            deadline_day: 20,
            reward_silver: 40,
        });
        let before = session.board.clone();
        let dir = std::env::temp_dir().join(format!("portlight-board-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        session.save(&dir, "contracts").unwrap();
        let text = std::fs::read_to_string(dir.join("saves").join("contracts.json")).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(saved["contract_board"].get("breaches").is_none());
        assert_eq!(
            saved["captain"]["breach_records"][0]["contract_id"],
            offer_id
        );
        assert_eq!(saved["captain"]["wanted_level"], 1);
        assert_eq!(saved["contract_board"]["active"][0]["offer_id"], offer_id);
        assert_eq!(saved["contract_board"]["active"][0]["status"], "accepted");
        assert!(saved["contract_board"]["completed"][0]
            .get("good_id")
            .is_none());
        assert_eq!(
            saved["contract_board"]["completed"][0]["family"],
            "luxury_discreet"
        );

        let loaded = Session::load(&dir, "contracts").unwrap().unwrap();
        assert_eq!(loaded.board.offers, before.offers);
        assert_eq!(loaded.board.active, before.active);
        assert_eq!(loaded.board.last_refresh_day, before.last_refresh_day);
        assert_eq!(loaded.board.max_offers, before.max_offers);
        assert_eq!(loaded.board.breaches, before.breaches);
        assert_eq!(loaded.world().captain.wanted_level, 1);
        let completed = &loaded.board.completed[0];
        assert_eq!(completed.contract_id, "done-1");
        assert_eq!(completed.outcome_type, "completed");
        assert_eq!(completed.silver_delta, 40);
        assert_eq!(completed.trust_delta, 1);
        assert_eq!(completed.standing_delta, 1);
        assert_eq!(completed.heat_delta, -1);
        assert_eq!(completed.completion_day, 3);
        assert_eq!(completed.summary, "Delivered 2 silk to porto_novo");
        assert_eq!(completed.family, "luxury_discreet");
        assert!(completed.good_id.is_empty());
        assert_eq!(completed.required_quantity, 0);
        assert_eq!(
            loaded.books().completed_contracts[0].family.as_deref(),
            Some("luxury_discreet")
        );
        assert_eq!(
            loaded.world().captain.silver,
            session.world().captain.silver
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_board_matches_the_python_v12_shape() {
        let mut session = Session::new("Ada", "merchant", 1, None).unwrap();
        session.accept_contract("63fc3f8be22a").unwrap();
        session.board.breaches.push(crate::model::BreachRecord {
            contract_id: "63fc3f8be22a".to_string(),
            day: 2,
            port_id: "porto_novo".to_string(),
            family: "smuggling".to_string(),
        });
        session.world.captain.wanted_level = 1;
        let dir = std::env::temp_dir().join(format!("portlight-shape-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        session.save(&dir, "contracts").unwrap();
        let rust: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(dir.join("saves").join("contracts.json")).unwrap(),
        )
        .unwrap();
        let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../parity/saves/contract_v12.json");
        let python: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(fixture).unwrap()).unwrap();
        // Rust words the shortage offer reason differently from Python:
        // "Shortage at {port} - urgent demand for {good name}" for Python's em
        // dash and good id. Only that exact rewording may differ; every other
        // reason and field must match.
        let mut python_board = python["contract_board"].clone();
        let rust_offers = rust["contract_board"]["offers"].as_array().unwrap();
        let mut reworded = 0;
        for (offer, ours) in python_board["offers"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(rust_offers)
        {
            let theirs = offer["offer_reason"].as_str().unwrap().to_string();
            let mine = ours["offer_reason"].as_str().unwrap();
            if theirs == mine {
                continue;
            }
            let (port, good_id) = theirs
                .strip_prefix("Shortage at ")
                .and_then(|rest| rest.rsplit_once(" \u{2014} urgent demand for "))
                .expect("only a shortage reason may differ");
            let name = &content::content()
                .goods
                .iter()
                .find(|good| good.id == good_id)
                .expect("a catalog good")
                .name;
            assert_eq!(
                mine,
                format!("Shortage at {port} - urgent demand for {name}")
            );
            offer["offer_reason"] = mine.into();
            reworded += 1;
        }
        assert_eq!(reworded, 1);
        assert_eq!(rust["contract_board"], python_board);
        assert_eq!(
            rust["captain"]["breach_records"],
            python["captain"]["breach_records"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn python_v12_encounter_round_trips() {
        let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../parity/saves/encounter_v12.json");
        let python: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&fixture).unwrap()).unwrap();
        let root = fixture.parent().unwrap().parent().unwrap();
        let loaded = Session::load(root, "encounter_v12").unwrap().unwrap();
        assert_eq!(loaded.world.captain.name, "Ada");
        assert_eq!(loaded.world.captain.captain_type, "corsair");
        assert_eq!(loaded.world.seed, 1);
        assert_eq!(loaded.world.captain.duels_won, 2);
        assert_eq!(loaded.world.captain.duels_lost, 1);
        assert_eq!(loaded.world.captain.naval_victories, 3);
        assert_eq!(loaded.world.captain.naval_defeats, 4);
        assert_eq!(loaded.world.captain.encounters.len(), 1);
        assert_eq!(loaded.world.captain.encounters[0].captain_id, "old_coral");
        assert_eq!(loaded.world.captain.encounters[0].outcome, "trade");
        assert_eq!(loaded.world.captain.encounters[0].region, "Mediterranean");
        let enc = loaded.encounter.as_ref().expect("active encounter");
        assert_eq!(enc.phase, "naval");
        assert_eq!(enc.enemy_captain_id, "scarlet_ana");
        assert_eq!(enc.naval_turns, 1);
        assert_eq!(enc.enemy_ship_hull, 120);
        let player = loaded.player_combat.as_ref().expect("player hp");
        let opponent = loaded.opponent_combat.as_ref().expect("opponent hp");
        assert_eq!((player.hp, player.stamina), (9, 6));
        assert_eq!((opponent.hp, opponent.stamina), (4, 5));

        let dir = std::env::temp_dir().join(format!("portlight-enc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut loaded = loaded;
        loaded.save(&dir, "encounter_v12").unwrap();
        let again = Session::load(&dir, "encounter_v12").unwrap().unwrap();
        assert_eq!(again.world.captain.duels_won, 2);
        assert_eq!(again.encounter.as_ref().unwrap().enemy_ship_hull, 120);
        assert_eq!(again.player_combat.as_ref().unwrap().hp, 9);
        let rust: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(dir.join("saves").join("encounter_v12.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(rust["pirate_state"], python["pirate_state"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sea_culture_shifts_the_butcher_duel_onto_the_second_day() {
        let mut session = Session::new("Ada", "merchant", 9, None).unwrap();
        let (encounter, ambush, notices) = session.tick_sea_captain_agency();
        assert!(encounter.is_none());
        assert!(!ambush);
        assert!(notices.is_empty());

        for _ in 0..4 {
            session
                .remember_captain("the_butcher", "ship_sunk")
                .unwrap();
        }
        session.depart("silva_bay").unwrap();
        let first = session.advance().unwrap();
        assert_eq!(session.world.day, 2);
        assert_eq!(session.world.captain.silver, 544);
        assert!(first
            .events
            .iter()
            .any(|event| event.event_type == voyage::EventType::Storm));
        let (encounter, ambush, _) = session.tick_sea_captain_agency();
        assert!(encounter.is_none() && !ambush);
        let second = session.advance().unwrap();
        assert_eq!(session.world.day, 3);
        assert_eq!(session.world.captain.silver, 541);
        assert!(second.events.iter().any(|event| {
            event.event_type == voyage::EventType::Pirates && event.message.contains("The Butcher")
        }));
        let (encounter, ambush, notices) = session.tick_sea_captain_agency();
        assert!(encounter.is_none() && !ambush && notices.is_empty());
        let pending = session.world.pending_duel.as_ref().unwrap();
        assert_eq!(pending.captain_id, "the_butcher");
        assert_eq!(pending.faction_id, "crimson_tide");
        assert_eq!(pending.personality, "aggressive");
        assert_eq!(pending.strength, 8);
        assert_eq!(pending.region, "Mediterranean");
        let progress = session.world.voyage.progress;
        let _frozen = session.advance().unwrap();
        assert_eq!(session.world.day, 3);
        assert_eq!(session.world.voyage.progress, progress);
        assert!(session.encounter.is_none());
    }

    #[test]
    fn purchases_write_the_house_books() {
        let mut session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        session.buy_infrastructure("warehouse", &["depot"]).unwrap();
        session
            .buy_infrastructure("broker", &["Mediterranean", "local"])
            .unwrap();
        session.buy_insurance("hull_basic", "", "", "").unwrap();
        session.take_credit("merchant_line", 80).unwrap();
        let books = session.books();
        assert_eq!(books.warehouses.len(), 1);
        assert!(books.warehouses[0].active);
        assert_eq!(books.warehouses[0].port_id, "porto_novo");
        assert_eq!(books.brokers[0].region, "Mediterranean");
        assert_eq!(books.brokers[0].tier, "local");
        assert_eq!(books.policies, 1);
        assert_eq!(books.claims_paid, 0);
        let credit = books.credit.as_ref().unwrap();
        assert_eq!(credit.total_borrowed, 80);
        assert_eq!(credit.defaults, 0);
        assert!(credit.active);
        assert_eq!(credit.total_repaid, 0);
        let oceanic = session
            .victory()
            .into_iter()
            .find(|path| path.path_id == "oceanic_reach")
            .unwrap();
        let foothold = oceanic
            .requirements
            .iter()
            .find(|req| req.description.contains("foothold"))
            .unwrap();
        assert_eq!(foothold.status, "missing");
        assert!(foothold.detail.contains("EI warehouse: no"));
    }

    #[test]
    fn claims_paid_counts_only_paid_claims() {
        let mut session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        session.buy_insurance("hull_basic", "", "", "").unwrap();
        infrastructure::resolve_claim(
            &mut session.infra,
            &mut session.world.captain,
            "storm",
            80,
            session.world.day,
            "",
            "",
            "",
        );
        session.project_books();
        assert_eq!(session.books().claims_paid, 1);
        session.buy_insurance("cargo_standard", "", "", "").unwrap();
        infrastructure::resolve_claim(
            &mut session.infra,
            &mut session.world.captain,
            "inspection",
            100,
            session.world.day,
            "contraband",
            "",
            "",
        );
        session.project_books();
        assert_eq!(session.books().claims_paid, 1);
        assert_eq!(session.infrastructure().claims.len(), 2);
        session.advance().unwrap();
        let ids: Vec<_> = session
            .books()
            .completed_milestones
            .iter()
            .map(|row| row.milestone_id.as_str())
            .collect();
        assert!(ids.contains(&"finance_first_insurance"));
    }

    #[test]
    fn credit_draw_opens_the_finance_milestone() {
        let mut session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        session.take_credit("merchant_line", 80).unwrap();
        session.advance().unwrap();
        let ids: Vec<_> = session
            .books()
            .completed_milestones
            .iter()
            .map(|row| row.milestone_id.as_str())
            .collect();
        assert!(ids.contains(&"finance_credit_opened"));
        let credit = session.books().credit.as_ref().unwrap();
        assert!(credit.active);
        assert_eq!(credit.total_repaid, 0);
    }

    #[test]
    fn named_dry_dock_restores_only_the_docked_fleet_ship() {
        let mut session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        session.buy_ship("swift_cutter").unwrap();
        {
            let escort = &mut session.world.captain.fleet[0].ship;
            escort.hull_max -= 3;
            escort.hull = escort.hull.min(escort.hull_max);
        }
        let flag_before = session.world.captain.ship.as_ref().unwrap().hull_max;
        let before = session.world.captain.silver;
        session
            .buy_infrastructure("dry_dock", &["Coastal Sloop"])
            .unwrap();
        let escort = &session.world.captain.fleet[0].ship;
        assert_eq!(escort.template_id, "coastal_sloop");
        assert_eq!(escort.hull_max, 60);
        assert_eq!(escort.hull, 60);
        let repair = session.world.port("porto_novo").unwrap().repair_cost;
        let cost_per = 1.max(py_trunc(repair as f64 * 5.0));
        assert_eq!(session.world.captain.silver, before - 3 * cost_per);
        assert_eq!(
            session.world.captain.ship.as_ref().unwrap().hull_max,
            flag_before
        );
        session.world.captain.fleet[0].docked_port_id = "silva_bay".to_string();
        let err = session
            .buy_infrastructure("dry_dock", &["coastal_sloop"])
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "No ship named 'coastal_sloop' docked at this port"
        );
    }

    #[test]
    fn blacksmith_maintenance_uses_the_discounted_cost() {
        let mut session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        session.world.captain.skills.push(crate::model::Skill {
            id: "blacksmith".to_string(),
            level: 1,
        });
        session.buy_gear("cutlass").unwrap();
        session.world.captain.set_usage("cutlass", 4);
        let before = session.world.captain.silver;
        session.maintain_weapon("cutlass").unwrap();
        // Level 1 discount is 0.25. int(15 * 0.75) = 11.
        assert_eq!(session.world.captain.silver, before - 11);
        assert_eq!(session.world.captain.usage_of("cutlass"), 0);

        // Level 1 cannot field-repair; Level 2 (Journeyman) restores worn -> standard.
        session.world.captain.set_quality("cutlass", "worn");
        session.world.captain.set_usage("cutlass", 3);
        assert!(session.field_repair_weapon("cutlass").is_err());
        session.world.captain.skills[0].level = 2;
        session.field_repair_weapon("cutlass").unwrap();
        assert_eq!(session.world.captain.quality_of("cutlass"), "standard");
        assert_eq!(session.world.captain.usage_of("cutlass"), 0);
        assert_eq!(
            session.world.captain.melee.as_ref().unwrap().quality,
            "standard"
        );

        // Non-shipyard port refuses smith upgrade.
        session.world.voyage.destination_id = "al_manar".into();
        let err = session.upgrade_weapon("cutlass").unwrap_err().to_string();
        assert_eq!(err, "No smith at this port. Visit a port with a shipyard.");

        // Level 3 (Master) gives 25% smith upgrade discount: standard->fine is 75 silver, 3 days.
        session.world.voyage.destination_id = "porto_novo".into();
        session.world.captain.skills[0].level = 3;
        session.world.captain.silver = 500;
        let day_before = session.world.day;
        let new_q = session.upgrade_weapon("cutlass").unwrap();
        assert_eq!(new_q, "fine");
        assert_eq!(session.world.captain.quality_of("cutlass"), "fine");
        assert_eq!(
            session.world.captain.melee.as_ref().unwrap().quality,
            "fine"
        );
        assert_eq!(session.world.day, day_before + 3);
        // Fine->Masterwork is base 300 -> 225 with Master discount, 5 days.
        let new_q = session.upgrade_weapon("cutlass").unwrap();
        assert_eq!(new_q, "masterwork");
        let err = session.upgrade_weapon("cutlass").unwrap_err().to_string();
        assert_eq!(
            err,
            "Already masterwork quality. This weapon cannot be improved further."
        );
    }

    #[test]
    fn rename_strips_caps_and_finds_a_fleet_hull() {
        let mut session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        session
            .rename_ship("  The Very Long Name Of This Fine Ship Indeed  ", None)
            .unwrap();
        assert_eq!(
            session.world.captain.ship.as_ref().unwrap().name,
            "The Very Long Name Of This Fin"
        );
        assert_eq!(
            session.rename_ship("   ", None).unwrap_err().to_string(),
            "Name cannot be empty"
        );
        session.buy_ship("swift_cutter").unwrap();
        session
            .rename_ship("Holdfast", Some("COASTAL_SLOOP"))
            .unwrap();
        assert_eq!(session.world.captain.fleet[0].ship.name, "Holdfast");
        assert_eq!(
            session
                .rename_ship("X", Some("Ghost"))
                .unwrap_err()
                .to_string(),
            "No ship named 'Ghost' in fleet"
        );
    }

    #[test]
    fn dock_board_and_sell_match_python_sentences() {
        let mut session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        assert_eq!(
            session.dock_current_ship().unwrap_err().to_string(),
            "No other ship at this port to switch to"
        );
        session.buy_ship("swift_cutter").unwrap();
        session.world.voyage.destination_id = "al_manar".into();
        assert_eq!(
            session
                .sell_fleet_ship("Coastal Sloop")
                .unwrap_err()
                .to_string(),
            "Al-Manar has no shipyard"
        );
        session.world.voyage.destination_id = "porto_novo".into();
        session.board_fleet_ship("coastal_sloop").unwrap();
        assert_eq!(
            session.world.captain.ship.as_ref().unwrap().name,
            "Coastal Sloop"
        );
        assert_eq!(
            session.board_fleet_ship("ghost").unwrap_err().to_string(),
            "No ship named 'ghost' docked at this port"
        );
        session.dock_current_ship().unwrap();
        session.world.captain.cargo.push(crate::model::CargoItem {
            good_id: "grain".into(),
            quantity: 1,
            cost_basis: 8,
            acquired_port: "porto_novo".into(),
            acquired_region: "Mediterranean".into(),
            acquired_day: 1,
        });
        session.dock_current_ship().unwrap();
        assert_eq!(
            session
                .sell_fleet_ship("Swift Cutter")
                .unwrap_err()
                .to_string(),
            "Ship has cargo — transfer it first"
        );
        session.world.captain.fleet[0].cargo.clear();
        session.world.captain.fleet[0].ship.hull = 10;
        let before = session.world.captain.silver;
        let (silver, name) = session.sell_fleet_ship("swift cutter").unwrap();
        assert_eq!(name, "Swift Cutter");
        // int(450 * 0.3 * (10 / 70)) == 19
        assert_eq!(silver, 19);
        assert_eq!(session.world.captain.silver, before + 19);
        assert_eq!(
            session
                .sell_fleet_ship("Swift Cutter")
                .unwrap_err()
                .to_string(),
            "No ship named 'Swift Cutter' docked at this port"
        );
        session.depart("silva_bay").unwrap();
        assert_eq!(
            session.dock_current_ship().unwrap_err().to_string(),
            "Must be docked"
        );
    }

    #[test]
    fn fire_drops_the_last_specialist_and_refuses_unknown_roles() {
        let mut session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        session.hire_crew(2, "gunner").unwrap();
        let names: Vec<_> = session
            .world
            .captain
            .ship
            .as_ref()
            .unwrap()
            .officers
            .iter()
            .map(|officer| officer.name.clone())
            .collect();
        session.fire_crew(1, "gunner").unwrap();
        let ship = session.world.captain.ship.as_ref().unwrap();
        assert_eq!(ship.gunners, 1);
        assert_eq!(ship.officers.len(), 1);
        assert_eq!(ship.officers[0].name, names[0]);
        assert_eq!(
            session.fire_crew(1, "Wizard").unwrap_err().to_string(),
            "Unknown role: Wizard"
        );
        session.fire_crew(1, "gunner").unwrap();
        assert_eq!(
            session.fire_crew(1, "gunner").unwrap_err().to_string(),
            "No gunners to fire"
        );
        session.depart("silva_bay").unwrap();
        assert_eq!(
            session.fire_crew(1, "sailor").unwrap_err().to_string(),
            "Must be docked to fire crew"
        );
    }

    #[test]
    fn abandon_records_the_outcome_and_does_not_breach() {
        let mut session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        let trust = session.world.captain.standing.commercial_trust;
        session.accept_contract("71773aae754b").unwrap();
        let outcome = session.abandon_contract("71773aae754b").unwrap();
        assert_eq!(outcome.outcome_type, "abandoned");
        assert_eq!(outcome.trust_delta, -2);
        assert_eq!(outcome.standing_delta, -1);
        assert_eq!(outcome.heat_delta, 1);
        assert_eq!(outcome.silver_delta, 0);
        assert_eq!(
            outcome.summary,
            "Abandoned contract: Famine relief: grain to Corsair's Rest"
        );
        assert!(session.board.active.is_empty());
        assert_eq!(session.board.completed.len(), 1);
        assert_eq!(session.world.captain.standing.commercial_trust, trust);
        assert_eq!(session.world.captain.wanted_level, 0);
        assert!(session.books().completed_contracts.is_empty());
        assert_eq!(
            session
                .abandon_contract("71773aae754b")
                .unwrap_err()
                .to_string(),
            "No active contract with that ID"
        );
    }

    #[test]
    fn repair_amount_follows_python_order_and_silver() {
        let mut session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        assert_eq!(
            session.repair(Some(1)).unwrap_err().to_string(),
            "Ship is already in perfect condition"
        );
        let ship = session.world.captain.ship.as_mut().unwrap();
        ship.hull -= 5;
        assert_eq!(
            session.repair(Some(0)).unwrap_err().to_string(),
            "Quantity must be a positive number."
        );
        session.world.captain.silver = 0;
        assert_eq!(
            session.repair(None).unwrap_err().to_string(),
            "Can't afford any repairs"
        );
        // Porto Novo repair_cost is 2 and standing is below 5, so 2 silver per point.
        session.world.captain.silver = 2;
        assert_eq!(session.repair(None).unwrap(), (1, 2));
        assert_eq!(session.world.captain.ship.as_ref().unwrap().hull, 56);
        session.world.captain.silver = 20;
        assert_eq!(session.repair(Some(100)).unwrap(), (4, 8));
        assert_eq!(session.world.captain.ship.as_ref().unwrap().hull, 60);
        session.depart("silva_bay").unwrap();
        session.world.captain.ship.as_mut().unwrap().hull -= 1;
        assert_eq!(
            session.repair(Some(1)).unwrap_err().to_string(),
            "Must be docked to repair"
        );
    }

    /// Fight Raj on a fresh privateer hunt (seed 4) up to the naval phase.
    fn privateer_hunting_raj() -> Session {
        let mut session = Session::new("Ada", "privateer", 4, None).unwrap();
        assert_eq!(session.world.captain.ship.as_ref().unwrap().crew, 5);
        session.accept_bounty("raj_the_quiet").unwrap();
        session.hunt_bounty("raj_the_quiet").unwrap();
        session.encounter_choice("fight").unwrap();
        session
    }

    fn in_naval(session: &Session) -> bool {
        session.encounter.as_ref().map(|e| e.phase.as_str()) == Some("naval")
    }

    /// The same session with the bounty marker off: the Python path (no hunt
    /// rule), same RNG state and encounter.
    fn python_twin(session: &Session) -> Session {
        let mut twin = session.clone();
        twin.world
            .captain
            .active_bounties
            .retain(|id| id != "raj_the_quiet");
        assert_eq!(twin.hunt_crew_min(), None);
        twin
    }

    /// Acceptance test 6. Seed 4 with `evade`: Raj rakes on steps 5, 8 and 10
    /// (the last for 3 hull). Each step is replayed on the Python twin.
    #[test]
    fn hunt_rake_costs_no_crew_but_keeps_hull_damage() {
        let mut session = privateer_hunting_raj();
        let start_crew = session.world.captain.ship.as_ref().unwrap().crew;
        let mut rakes = 0;
        let mut rake_hull = 0;
        let mut twin_crew_lost = 0;
        for _ in 0..12 {
            if !in_naval(&session) {
                break;
            }
            let mut twin = python_twin(&session);
            let twin_crew_before = twin.world.captain.ship.as_ref().unwrap().crew;
            let twin_step = twin.naval_round("evade").unwrap();
            let hull_before = session.world.captain.ship.as_ref().unwrap().hull;
            let step = session.naval_round("evade").unwrap();
            let ship = session.world.captain.ship.as_ref().unwrap();
            let twin_ship = twin.world.captain.ship.as_ref().unwrap();
            assert_eq!(ship.crew, start_crew, "hunt rake must not cost crew");
            assert_eq!(step.player_crew_delta, 0);
            // Same draws as Python: same enemy action, same hull drop.
            assert_eq!(step.enemy_action, twin_step.enemy_action);
            assert_eq!(step.player_hull_delta, twin_step.player_hull_delta);
            assert_eq!(ship.hull, twin_ship.hull);
            assert_eq!(ship.hull, hull_before + step.player_hull_delta);
            if step.enemy_action == "rake" {
                rakes += 1;
                rake_hull += step.player_hull_delta;
                twin_crew_lost += twin_crew_before - twin_ship.crew;
            }
        }
        assert_eq!(rakes, 3, "seed 4 / evade should see Raj rake");
        assert!(rake_hull < 0, "a rake should land hull damage");
        // The Python path loses crew to the same rakes.
        assert!(twin_crew_lost > 0);
    }

    /// Acceptance test 8: a claimed target is not a hunt, so the Python rule
    /// applies (the rake costs crew like the twin with no bounty at all).
    #[test]
    fn claimed_target_fight_uses_the_python_rule() {
        let mut session = privateer_hunting_raj();
        assert_eq!(session.hunt_crew_min(), Some(5));
        session
            .world
            .captain
            .claimed_bounties
            .push("raj_the_quiet".into());
        assert_eq!(session.hunt_crew_min(), None);
        let mut crew_lost = 0;
        for _ in 0..12 {
            if !in_naval(&session) {
                break;
            }
            let mut twin = python_twin(&session);
            let twin_step = twin.naval_round("evade").unwrap();
            let step = session.naval_round("evade").unwrap();
            assert_eq!(step.player_crew_delta, twin_step.player_crew_delta);
            assert_eq!(
                session
                    .world
                    .captain
                    .ship
                    .as_ref()
                    .map(|s| (s.crew, s.hull)),
                twin.world.captain.ship.as_ref().map(|s| (s.crew, s.hull))
            );
            crew_lost -= step.player_crew_delta;
        }
        assert!(crew_lost > 0, "claimed-target rakes should cost crew");
    }

    /// Acceptance test 10: a mid-hunt (naval) save reloads with the hunt marker
    /// (derived from saved state) and the next boarding uses the hunt rule.
    #[test]
    fn mid_hunt_save_roundtrip_keeps_the_hunt_rule() {
        let mut session = privateer_hunting_raj();
        session.naval_round("close").unwrap();
        assert!(in_naval(&session));
        let dir = std::env::temp_dir().join(format!("portlight-hunt-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        session.save(&dir, "mid_hunt").unwrap();
        let mut loaded = Session::load(&dir, "mid_hunt").unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(in_naval(&loaded));
        assert_eq!(loaded.hunt_crew_min(), Some(5));
        for _ in 0..12 {
            if !in_naval(&loaded) {
                break;
            }
            let step = loaded.naval_round("close").unwrap();
            assert_eq!(step.player_crew_delta, 0);
        }
        assert_eq!(
            loaded.encounter.as_ref().map(|e| e.phase.as_str()),
            Some("boarding")
        );
        let step = loaded.resolve_boarding().unwrap();
        assert_eq!(step.player_crew_lost, 0);
        assert_eq!(loaded.world.captain.ship.as_ref().unwrap().crew, 5);
    }

    #[test]
    fn hunt_boarding_at_sail_minimum_keeps_crew() {
        let mut session = Session::new("Ada", "privateer", 4, None).unwrap();
        assert_eq!(session.world.captain.ship.as_ref().unwrap().crew, 5);
        session.accept_bounty("raj_the_quiet").unwrap();
        session.hunt_bounty("raj_the_quiet").unwrap();
        session.encounter_choice("fight").unwrap();
        for _ in 0..12 {
            let phase = session
                .encounter
                .as_ref()
                .map(|e| e.phase.as_str())
                .unwrap_or("");
            if phase != "naval" {
                break;
            }
            let _ = session.naval_round("close").unwrap();
        }
        assert_eq!(
            session.encounter.as_ref().map(|e| e.phase.as_str()),
            Some("boarding")
        );
        let step = session.resolve_boarding().unwrap();
        assert_eq!(step.player_crew_lost, 0);
        let ship = session.world.captain.ship.as_ref().unwrap();
        assert_eq!(ship.crew, 5);
        assert!(ship.crew >= ship::template_crew_min(ship));
    }

    #[test]
    fn finished_bounty_fight_clears_pending_duel_without_a_stance_duel() {
        let mut session = Session::new("Ada", "privateer", 4, None).unwrap();
        let start_silver = session.world.captain.silver;
        session.accept_bounty("raj_the_quiet").unwrap();
        session.hunt_bounty("raj_the_quiet").unwrap();
        assert_eq!(
            session.world.pending_duel.as_ref().unwrap().captain_id,
            "raj_the_quiet"
        );
        assert_eq!(session.world.captain.silver, start_silver);

        session.encounter_choice("fight").unwrap();
        for action in ["broadside", "broadside", "rake", "evade", "close", "close"] {
            session.naval_round(action).unwrap();
        }
        session.resolve_boarding().unwrap();
        let mut won = false;
        for action in [
            "thrust", "slash", "parry", "dodge", "thrust", "thrust", "thrust", "thrust",
        ] {
            won = session.fight(action).unwrap().player_won;
        }
        assert!(won);
        assert!(session.pending_victory);
        assert!(session.world.pending_duel.is_some());
        let before_outcome = session.world.captain.silver;
        assert_eq!(before_outcome, start_silver);

        session.take_all().unwrap();
        assert!(session.world.pending_duel.is_none());
        assert!(session.encounter.is_none());
        assert!(!session.pending_victory);
        assert_eq!(session.world.captain.duels_won, 1);
        assert_eq!(session.world.captain.duels_lost, 0);
        assert!(session
            .world
            .captain
            .encounters
            .iter()
            .all(|record| !record.outcome.starts_with("duel")));
        let victory = 20 + 5 * 7;
        let after_take = session.world.captain.silver;
        assert!(after_take >= before_outcome + victory);
        assert_eq!(session.claim_bounty("raj_the_quiet").unwrap(), 120);
        assert_eq!(session.world.captain.silver, after_take + 120);

        let dir =
            std::env::temp_dir().join(format!("portlight-bounty-clear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        session.save(&dir, "bounty").unwrap();
        let saved: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(dir.join("saves").join("bounty.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(saved["pirate_state"]["encounter_phase"], "");
        assert_eq!(
            saved["pirate_state"]["encounter_state"],
            serde_json::json!({})
        );
        assert!(saved["pirate_state"].get("pending_duel").is_none());
        let _ = std::fs::remove_dir_all(&dir);

        let claimed = session.world.captain.silver;
        let crew_cost = session.world.port("stormwall").unwrap().crew_cost;
        session.hire_crew(4, "sailor").unwrap();
        assert_eq!(session.world.captain.silver, claimed - crew_cost * 4);
        let port_fee = session.world.port("stormwall").unwrap().port_fee;
        let fee_mult = content::content()
            .captain("privateer")
            .unwrap()
            .pricing
            .port_fee_mult;
        let fee = 1.max(py_trunc(port_fee as f64 * fee_mult));
        session.depart("thornport").unwrap();
        assert_eq!(session.world.voyage.status, VoyageStatus::AtSea);
        assert_eq!(session.world.captain.silver, claimed - crew_cost * 4 - fee);
        assert!(session.world.pending_duel.is_none());
        assert!(session.encounter.is_none());
        let sailed = session.world.captain.silver;
        let err = session
            .resolve_pending_duel()
            .err()
            .expect("no stance duel remains")
            .to_string();
        assert!(err.contains("No pirate has challenged"));
        assert_eq!(session.world.captain.silver, sailed);
        assert_eq!(session.world.captain.duels_won, 1);
        assert!(session
            .world
            .captain
            .encounters
            .iter()
            .all(|record| !record.outcome.starts_with("duel")));
    }

    #[test]
    fn list_saves_reads_a_v12_slot_without_rewriting_it() {
        let dir = std::env::temp_dir().join(format!("portlight-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut session = Session::new("Ada", "merchant", 1, None).unwrap();
        let day = session.world.day;
        let silver = session.world.captain.silver;
        session.save(&dir, "voyage").unwrap();
        let path = dir.join("saves").join("voyage.json");
        let before = std::fs::read(&path).unwrap();
        assert!(std::str::from_utf8(&before)
            .unwrap()
            .contains("\"version\": 12"));
        let slots = Session::list_saves(&dir);
        assert_eq!(slots.len(), 1);
        assert_eq!(slots[0].slot, "voyage");
        assert_eq!(slots[0].captain, "Ada");
        assert_eq!(slots[0].day, day);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let loaded = Session::load(&dir, "voyage").unwrap().unwrap();
        assert_eq!(loaded.world.captain.name, "Ada");
        assert_eq!(loaded.world.captain.silver, silver);
        assert_eq!(loaded.world.day, day);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn seat_companion(session: &mut Session, id: &str, role: &str, personality: &str, morale: i64) {
        session
            .world
            .captain
            .party
            .companions
            .push(crate::model::Companion {
                companion_id: id.to_string(),
                role_id: role.to_string(),
                morale,
                joined_day: session.world.day,
                personality: personality.to_string(),
            });
    }

    fn win_raj_duel(session: &mut Session) {
        session
            .encounter_choice_with("fight", Some("raj_the_quiet"), None)
            .unwrap();
        for action in ["broadside", "broadside", "rake", "evade", "close", "close"] {
            session.naval_round(action).unwrap();
        }
        session.resolve_boarding().unwrap();
        for action in [
            "thrust", "slash", "parry", "dodge", "thrust", "thrust", "thrust", "thrust",
        ] {
            session.fight(action).unwrap();
        }
        assert!(session.pending_victory());
    }

    #[test]
    fn spare_without_a_win_keeps_the_sentence() {
        let mut session = Session::new("Ada", "privateer", 4, None).unwrap();
        assert_eq!(
            session.spare().unwrap_err().to_string(),
            "No defeated opponent to spare. Win a duel first."
        );
        assert_eq!(
            session.take_all().unwrap_err().to_string(),
            "No defeated opponent. Win a duel first."
        );
    }

    #[test]
    fn spare_receipt_keeps_the_purse_standing_and_reaction() {
        let mut session = Session::new("Ada", "privateer", 4, None).unwrap();
        let silver_before = session.world.captain.silver;
        win_raj_duel(&mut session);
        seat_companion(&mut session, "red_tomas", "marine", "pragmatic", 70);
        let strength = session.encounter.as_ref().unwrap().enemy_strength;
        let faction = session.encounter.as_ref().unwrap().enemy_faction_id.clone();
        let receipt = session.spare().unwrap();
        assert!(receipt.spared);
        assert!(receipt.loot.is_empty());
        assert!(receipt.loot_messages.is_empty());
        assert_eq!(receipt.silver_delta, 20 + strength * 3);
        assert_eq!(receipt.standing_delta, 5);
        assert_eq!(receipt.faction_id, faction);
        assert_eq!(
            session.world.captain.silver,
            silver_before + receipt.silver_delta
        );
        assert_eq!(
            receipt.reactions,
            vec![(
                "red_tomas".to_string(),
                2,
                "Red Tomas approves. (+2 morale)".to_string(),
            )]
        );
        assert!(receipt.departures.is_empty());
        assert_eq!(session.world.captain.party.companions.len(), 1);
        assert!(!session.pending_victory());
    }

    #[test]
    fn take_all_receipt_matches_apply_loot() {
        let mut session = Session::new("Ada", "privateer", 4, None).unwrap();
        win_raj_duel(&mut session);
        let strength = session.encounter.as_ref().unwrap().enemy_strength;
        let before = session.world.captain.clone();
        let receipt = session.take_all().unwrap();
        assert!(!receipt.spared);
        assert_eq!(receipt.silver_delta, 20 + strength * 7);
        assert_eq!(receipt.standing_delta, 2);
        let mut probe = before;
        let messages = loot::apply_loot(&mut probe, &receipt.loot);
        assert_eq!(receipt.loot_messages, messages);
        probe.silver += receipt.silver_delta;
        assert_eq!(session.world.captain.silver, probe.silver);
        assert!(!receipt.loot.is_empty());
        assert!(!session.pending_victory());
    }

    #[test]
    fn low_morale_companion_departs_on_the_receipt() {
        let mut session = Session::new("Ada", "privateer", 4, None).unwrap();
        seat_companion(&mut session, "dr_amara", "surgeon", "gentle", 0);
        win_raj_duel(&mut session);
        let receipt = session.spare().unwrap();
        let line = content::content()
            .companion("dr_amara")
            .unwrap()
            .departure_line
            .clone();
        assert_eq!(receipt.departures.len(), 1);
        assert_eq!(receipt.departures[0].companion_id, "dr_amara");
        assert_eq!(receipt.departures[0].companion_name, "Dr. Amara Osei");
        assert_eq!(receipt.departures[0].departure_line, line);
        assert!(session.world.captain.party.companions.is_empty());
        assert_eq!(session.world.captain.party.departed, vec!["dr_amara"]);
        assert!(receipt
            .reactions
            .iter()
            .any(|(id, _, flavor)| id == "dr_amara" && flavor.contains("approves")));
    }

    #[test]
    fn injuries_accessor_is_the_captain_slice() {
        let mut session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        assert!(session.injuries().is_empty());
        session
            .world
            .captain
            .injuries
            .push(injuries::create_injury("cut_hand", 1));
        assert_eq!(session.injuries().len(), 1);
        assert_eq!(session.injuries()[0].injury_id, "cut_hand");
        assert_eq!(session.injuries()[0].heal_remaining, Some(10));
    }

    #[test]
    fn port_advance_notes_healing_and_sea_advance_stays_quiet() {
        let mut healing = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        let mut quiet = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        healing
            .world
            .captain
            .injuries
            .push(injuries::create_injury("cut_hand", healing.world.day));
        let healed = healing.advance().unwrap();
        let plain = quiet.advance().unwrap();
        assert_eq!(healing.world.day, quiet.world.day);
        assert_eq!(healing.world.captain.silver, quiet.world.captain.silver);
        assert_eq!(
            healing.world.captain.provisions,
            quiet.world.captain.provisions
        );
        assert_eq!(healing.injuries()[0].heal_remaining, Some(9));
        let mut expected = plain.notes.clone();
        expected.push("Healing: Cut Hand (9 days left).".to_string());
        assert_eq!(healed.notes, expected);

        healing.world.captain.injuries[0].heal_remaining = Some(1);
        healing.world.captain.injuries.push(Injury {
            injury_id: "blinded_eye".to_string(),
            acquired_day: healing.world.day,
            heal_remaining: None,
            treated: false,
        });
        let closed = healing.advance().unwrap();
        assert!(closed.notes.iter().any(|note| note == "Healed: Cut Hand."));
        assert!(closed
            .notes
            .iter()
            .all(|note| !note.contains("Blinded Eye")));
        assert_eq!(healing.injuries().len(), 1);
        assert_eq!(healing.injuries()[0].injury_id, "blinded_eye");

        let mut at_sea = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        at_sea.depart("silva_bay").unwrap();
        assert_eq!(at_sea.world.voyage.status, VoyageStatus::AtSea);
        at_sea
            .world
            .captain
            .injuries
            .push(injuries::create_injury("cut_hand", at_sea.world.day));
        let sea_day = at_sea.advance().unwrap();
        assert_eq!(at_sea.world.voyage.status, VoyageStatus::AtSea);
        assert!(sea_day
            .notes
            .iter()
            .all(|note| { !note.starts_with("Healed:") && !note.starts_with("Healing:") }));
        assert_eq!(at_sea.injuries()[0].heal_remaining, Some(10));

        at_sea
            .world
            .captain
            .ship
            .as_mut()
            .unwrap()
            .upgrades
            .push(InstalledUpgrade {
                upgrade_id: "surgeons_bay".to_string(),
                installed_day: at_sea.world.day,
            });
        let bay_day = at_sea.advance().unwrap();
        assert!(bay_day
            .notes
            .iter()
            .any(|note| note == "Healing: Cut Hand (9 days left)."));
        assert_eq!(at_sea.injuries()[0].heal_remaining, Some(9));
    }

    #[test]
    fn heal_notes_do_not_pair_a_closed_wound_with_its_twin() {
        let mut closed = injuries::create_injury("cut_hand", 1);
        closed.heal_remaining = Some(1);
        let mut twin = injuries::create_injury("cut_hand", 1);
        twin.heal_remaining = Some(10);
        let mut survived = twin.clone();
        survived.heal_remaining = Some(9);
        assert_eq!(
            super::heal_notes(&[closed, twin], &[survived]),
            vec![
                "Healed: Cut Hand.".to_string(),
                "Healing: Cut Hand (9 days left).".to_string(),
            ]
        );
    }

    #[test]
    fn train_crew_and_equip_style_respect_active_injuries() {
        let mut session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        assert_eq!(
            session
                .equip_style(Some("la_destreza"))
                .unwrap_err()
                .to_string(),
            "You haven't learned la_destreza."
        );
        session
            .world
            .captain
            .injuries
            .push(injuries::create_injury("cut_hand", 1));
        assert_eq!(
            session.train_crew("la_destreza").unwrap_err().to_string(),
            "Your injuries (hand) prevent learning La Destreza."
        );
        session.world.captain.injuries.clear();
        session.train_crew("la_destreza").unwrap();
        assert_eq!(
            session.world.captain.learned_styles,
            vec!["la_destreza".to_string()]
        );
        session.equip_style(Some("la_destreza")).unwrap();
        assert_eq!(
            session.world.captain.active_style.as_deref(),
            Some("la_destreza")
        );
        session.equip_style(None).unwrap();
        assert!(session.world.captain.active_style.is_none());
        session
            .world
            .captain
            .injuries
            .push(injuries::create_injury("cut_hand", 1));
        assert_eq!(
            session
                .equip_style(Some("la_destreza"))
                .unwrap_err()
                .to_string(),
            "Your injuries prevent using this style."
        );
    }

    #[test]
    fn buy_gear_refuses_orphan_ammo_and_preserves_ammo_on_launcher_upgrade() {
        let mut session = Session::new("Ada", "merchant", 1, None).unwrap();
        let before = session.world.captain.silver;
        assert_eq!(
            session.buy_gear("pistol_shot").unwrap_err().to_string(),
            "Need a firearm weapon before buying Pistol Shot & Powder."
        );
        assert_eq!(
            session.buy_gear("crossbow_bolts").unwrap_err().to_string(),
            "Need a mechanical weapon before buying Crossbow Bolts."
        );
        assert_eq!(session.world.captain.silver, before);

        session.buy_gear("matchlock_pistol").unwrap();
        session.buy_gear("pistol_shot").unwrap();
        assert_eq!(
            session
                .world
                .captain
                .firearm
                .as_ref()
                .map(|w| (&w.id[..], w.ammo)),
            Some(("matchlock_pistol", 3))
        );
        session.buy_gear("wheellock_pistol").unwrap();
        assert_eq!(
            session
                .world
                .captain
                .firearm
                .as_ref()
                .map(|w| (&w.id[..], w.ammo)),
            Some(("wheellock_pistol", 3))
        );

        session.buy_gear("hand_crossbow").unwrap();
        session.buy_gear("crossbow_bolts").unwrap();
        assert_eq!(
            session
                .world
                .captain
                .mechanical
                .as_ref()
                .map(|w| (&w.id[..], w.ammo)),
            Some(("hand_crossbow", 5))
        );
        session.buy_gear("hand_crossbow").unwrap();
        assert_eq!(
            session
                .world
                .captain
                .mechanical
                .as_ref()
                .map(|w| (&w.id[..], w.ammo)),
            Some(("hand_crossbow", 5))
        );
    }
}

#[cfg(test)]
mod sink_tests {
    use super::*;
    use crate::model::{CargoItem, DeferredFee, FleetShip};

    fn lot(good: &str, quantity: i64, cost_basis: i64, day: i64) -> CargoItem {
        CargoItem {
            good_id: good.to_string(),
            quantity,
            cost_basis,
            acquired_port: format!("port_{day}"),
            acquired_region: String::new(),
            acquired_day: day,
        }
    }

    fn stack(good: &str, quantity: i64) -> CargoItem {
        lot(good, quantity, 0, 0)
    }

    fn held(session: &Session) -> Vec<(String, i64)> {
        session
            .world
            .captain
            .cargo
            .iter()
            .map(|c| (c.good_id.clone(), c.quantity))
            .collect()
    }

    /// A merchant at sea `progress` of the way along a voyage, with cargo.
    fn at_sea(seed: i128, progress: i64) -> Session {
        let mut session = Session::new("Ada", "merchant", seed, None).unwrap();
        let lane = session.sail_lanes()[0].destination_id.clone();
        session.depart(&lane).unwrap();
        session.world.voyage.distance = 10;
        session.world.voyage.progress = progress;
        session.world.captain.cargo = vec![stack("grain", 23), stack("spice", 2), stack("silk", 1)];
        session.world.captain.silver = 499;
        session
    }

    /// At sea with a cargo policy bought for the planned destination.
    fn insured_at_sea(progress: i64, cargo: Vec<CargoItem>) -> (Session, String, String) {
        let mut session = Session::new("Ada", "merchant", 1, None).unwrap();
        session.world.captain.silver = 2000;
        let origin = session.world.voyage.destination_id.clone();
        let lane = session.sail_lanes()[0].destination_id.clone();
        session
            .buy_insurance("cargo_standard", "", &origin, &lane)
            .unwrap();
        session.depart(&lane).unwrap();
        session.world.voyage.distance = 10;
        session.world.voyage.progress = progress;
        session.world.captain.cargo = cargo;
        (session, origin, lane)
    }

    /// Fight to the sinking: hull 1, an unsinkable enemy, broadsides until
    /// the fight resolves.
    fn sink_in_round(session: &mut Session) -> EncounterStep {
        session.encounter_choice("fight").unwrap();
        for _ in 0..60 {
            if let Some(ship) = session.world.captain.ship.as_mut() {
                ship.hull = ship.hull.min(1);
                ship.crew = ship.crew.max(50);
            }
            if let Some(enc) = session.encounter.as_mut() {
                enc.enemy_ship_hull = 100_000;
                enc.boarding_progress = 0;
            }
            let step = session.naval_round("evade").unwrap();
            if step.phase == "resolved" {
                return step;
            }
        }
        panic!("no sinking in 60 rounds");
    }

    /// A failed flee from the naval fight that sinks the ship, over seeds.
    fn sink_in_flee(progress: i64) -> (Session, EncounterStep) {
        for seed in 0..200 {
            let mut session = at_sea(seed, progress);
            session.encounter_choice("fight").unwrap();
            session.world.captain.ship.as_mut().unwrap().hull = 1;
            let step = session.naval_round("flee").unwrap();
            if step.player_sunk && !step.escaped {
                return (session, step);
            }
        }
        panic!("no sinking flee in 200 seeds");
    }

    /// The first seed whose day at sea with hull 1 sinks by `cause`.
    fn sea_sink(cause: &str) -> (Session, Session, Turn) {
        for seed in 0..2000 {
            let mut session = at_sea(seed, 3);
            session.world.captain.ship.as_mut().unwrap().hull = 1;
            let before = session.clone();
            let Ok(turn) = session.advance() else {
                continue;
            };
            if turn.sink.as_ref().is_some_and(|sink| sink.cause == cause) {
                return (before, session, turn);
            }
        }
        panic!("no {cause} sinking in 2000 seeds");
    }

    // S1
    #[test]
    fn sink_takes_thirty_percent_silver_rounded_down() {
        assert_eq!(sink_silver_loss(499), 149);
        assert_eq!(sink_silver_loss(0), 0);
        assert_eq!(sink_silver_loss(500), 150);
        let mut session = at_sea(1, 3);
        let step = sink_in_round(&mut session);
        assert_eq!(step.sink_silver_lost, 149);
        let mut broke = at_sea(1, 3);
        broke.world.captain.silver = 0;
        assert_eq!(broke.sink_and_tow("fight", "pirates").silver_lost, 0);
    }

    // S2
    #[test]
    fn sink_takes_three_quarters_of_each_good() {
        assert_eq!(sink_stack_loss(1), 0);
        assert_eq!(sink_stack_loss(2), 1);
        assert_eq!(sink_stack_loss(23), 17);
        let mut cargo = vec![
            lot("grain", 23, 230, 0),
            lot("spice", 2, 50, 0),
            lot("silk", 1, 70, 0),
            lot("rum", 0, 0, 0),
        ];
        let lost = sink_cargo(&mut cargo);
        assert_eq!(
            lost,
            vec![("grain".to_string(), 17, 170), ("spice".to_string(), 1, 25)]
        );
        let left: Vec<(String, i64, i64)> = cargo
            .iter()
            .map(|c| (c.good_id.clone(), c.quantity, c.cost_basis))
            .collect();
        assert_eq!(
            left,
            vec![
                ("grain".to_string(), 6, 60),
                ("spice".to_string(), 1, 25),
                ("silk".to_string(), 1, 70)
            ]
        );
        let mut session = at_sea(1, 3);
        sink_in_round(&mut session);
        assert_eq!(
            held(&session),
            vec![
                ("grain".to_string(), 6),
                ("spice".to_string(), 1),
                ("silk".to_string(), 1)
            ]
        );
    }

    // S2b
    #[test]
    fn sink_split_one_unit_lots_lose_like_one_stack() {
        let mut cargo: Vec<CargoItem> = (0..8).map(|day| lot("grain", 1, 10, day)).collect();
        let lost = sink_cargo(&mut cargo);
        assert_eq!(lost, vec![("grain".to_string(), 6, 60)]);
        let days: Vec<i64> = cargo.iter().map(|c| c.acquired_day).collect();
        assert_eq!(days, vec![6, 7]);
    }

    // S2c
    #[test]
    fn sink_lot_order_is_fifo() {
        // Newest first in the list; the oldest day goes first, then list
        // order among equal days.
        let mut cargo = vec![
            lot("grain", 4, 40, 9),
            lot("spice", 4, 80, 1),
            lot("grain", 2, 20, 3),
            lot("grain", 2, 30, 3),
        ];
        let lost = sink_cargo(&mut cargo);
        // grain 8 -> 6 lost: day 3 (2), day 3 (2), then 2 of day 9.
        assert_eq!(
            lost,
            vec![("grain".to_string(), 6, 70), ("spice".to_string(), 3, 60)]
        );
        let left: Vec<(String, i64, i64, i64)> = cargo
            .iter()
            .map(|c| (c.good_id.clone(), c.quantity, c.cost_basis, c.acquired_day))
            .collect();
        assert_eq!(
            left,
            vec![
                ("grain".to_string(), 2, 20, 9),
                ("spice".to_string(), 1, 20, 1)
            ]
        );
    }

    // S3
    #[test]
    fn sink_costs_at_least_plunder() {
        for silver in 0..=5000 {
            assert!(sink_silver_loss(silver) >= silver / 4, "{silver}");
        }
        for q in 0..=200 {
            assert!(sink_stack_loss(q) >= q / 2, "{q}");
            assert!(q - sink_stack_loss(q) >= 0);
        }
    }

    // S4
    #[test]
    fn sink_tows_to_nearer_end() {
        for (progress, to_origin) in [(0, true), (3, true), (5, true), (6, false), (10, false)] {
            let mut session = at_sea(1, progress);
            let origin = session.world.voyage.origin_id.clone();
            let destination = session.world.voyage.destination_id.clone();
            let step = sink_in_round(&mut session);
            let expected = if to_origin { &origin } else { &destination };
            assert_eq!(&step.towed_to, expected, "progress {progress}");
            assert_eq!(&session.world.voyage.destination_id, expected);
            assert_eq!(session.world.voyage.status, VoyageStatus::InPort);
            assert_eq!(session.world.voyage.origin_id, origin);
        }
    }

    // S5
    #[test]
    fn sink_raises_hull_to_event_floor() {
        let table = [
            ("coastal_sloop", 19),
            ("swift_cutter", 16),
            ("trade_brigantine", 13),
            ("merchant_galleon", 9),
            ("royal_man_of_war", 8),
        ];
        for (id, floor) in table {
            assert_eq!(sink_hull_floor(id), floor, "{id}");
        }
        for def in &content::content().ships {
            assert!(sink_hull_floor(&def.id) >= 1);
            assert!(sink_hull_floor(&def.id) <= def.hull_max);
        }
        let mut session = at_sea(1, 3);
        let template = session
            .world
            .captain
            .ship
            .as_ref()
            .unwrap()
            .template_id
            .clone();
        let step = sink_in_round(&mut session);
        assert_eq!(step.hull_after, sink_hull_floor(&template));
        assert_eq!(
            session.world.captain.ship.as_ref().unwrap().hull,
            sink_hull_floor(&template)
        );
    }

    // S5b
    #[test]
    fn floor_survives_worst_storm_and_pirate_event() {
        for def in &content::content().ships {
            let floor = sink_hull_floor(&def.id);
            let storm = voyage::storm_damage(voyage::STORM_RAW_MAX, def.storm_resist);
            let pirates =
                voyage::route_pirate_damage(voyage::ROUTE_PIRATE_RAW_MAX, def.storm_resist);
            assert!(floor - storm >= 1, "{} storm {storm}", def.id);
            assert!(floor - pirates >= 1, "{} pirates {pirates}", def.id);
            // Every roll in the tables, not only the top one.
            for raw in voyage::STORM_RAW_MIN..=voyage::STORM_RAW_MAX {
                assert!(floor - voyage::storm_damage(raw, def.storm_resist) >= 1);
            }
            for raw in voyage::ROUTE_PIRATE_RAW_MIN..=voyage::ROUTE_PIRATE_RAW_MAX {
                assert!(floor - voyage::route_pirate_damage(raw, def.storm_resist) >= 1);
            }
        }
    }

    // S5c
    #[test]
    fn floor_falls_to_one_max_broadside_s7() {
        let mut rng = PyRandom::from_seed(1);
        let enemy = naval::generate_enemy_ship("Test", 7, &mut rng);
        for def in &content::content().ships {
            let floor = sink_hull_floor(&def.id);
            let round = |roll: f64| {
                1.max(crate::util::py_trunc(
                    enemy.cannons as f64 * roll * (1.0 - def.maneuver * 0.3),
                ))
            };
            assert!(
                floor - round(3.0) <= 0,
                "{} max round {}",
                def.id,
                round(3.0)
            );
            assert!(floor - 2 * round(2.0) <= 0, "{} two mean rounds", def.id);
        }
    }

    // S6
    #[test]
    fn sink_draws_no_rng() {
        let mut session = at_sea(1, 3);
        let mut before = session.rng.clone();
        session.sink_and_tow("fight", "pirates");
        let mut after = session.rng.clone();
        for _ in 0..8 {
            assert_eq!(before.random(), after.random());
        }
    }

    // S7
    #[test]
    fn fight_sink_same_day_no_tick() {
        let mut session = at_sea(1, 3);
        let day = session.world.day;
        let provisions = session.world.captain.provisions;
        let elapsed = session.world.voyage.days_elapsed;
        let active = session.board.active.len();
        sink_in_round(&mut session);
        assert_eq!(session.world.day, day);
        assert_eq!(session.world.captain.provisions, provisions);
        assert_eq!(session.world.voyage.days_elapsed, elapsed);
        assert_eq!(session.board.active.len(), active);
    }

    // S8
    #[test]
    fn sink_files_cargo_claims_at_the_tow_port() {
        let cargo = vec![
            lot("grain", 23, 2300, 0),
            lot("spice", 2, 400, 0),
            stack("silk", 1),
        ];
        let (mut session, _origin, lane) = insured_at_sea(7, cargo);
        let claims_before = session.infra.claims.len();
        let silver_before = session.world.captain.silver;
        let outcome = session.sink_and_tow("fight", "pirates");
        assert_eq!(outcome.towed_to, lane);
        let claims = &session.infra.claims[claims_before..];
        assert_eq!(
            claims.len(),
            2,
            "one cargo claim per lost good, no hull claim"
        );
        assert!(claims.iter().all(|c| c.incident_type == "pirates"));
        let grain = content::content().good("grain").unwrap().base_price;
        assert_eq!(claims[0].loss_value, (grain * 17).min(1700));
        assert!(outcome.claims_paid > 0);
        assert_eq!(
            outcome.claims_paid,
            claims.iter().map(|c| c.payout).sum::<i64>()
        );
        assert_eq!(
            session.world.captain.silver,
            silver_before - sink_silver_loss(silver_before) + outcome.claims_paid
        );
        assert!(outcome.message.ends_with(&format!(
            "Insurance paid {} silver for the wreck.",
            outcome.claims_paid
        )));
    }

    // S9
    #[test]
    fn sink_from_flee_matches_sink_from_round() {
        let (flee_session, flee) = sink_in_flee(3);
        assert_eq!(flee.phase, "resolved");
        assert_eq!(flee.sink_silver_lost, 149);
        assert_eq!(flee.towed_to, flee_session.world.voyage.origin_id);
        assert_eq!(flee_session.world.voyage.status, VoyageStatus::InPort);
        let mut round_session = at_sea(1, 3);
        let round = sink_in_round(&mut round_session);
        assert_eq!(flee.sink_silver_lost, round.sink_silver_lost);
        assert_eq!(flee.sink_cargo_lost, round.sink_cargo_lost);
        assert_eq!(flee.hull_after, round.hull_after);
        assert_eq!(flee.sink_cause, "fight");
        assert_eq!(flee_session.world.captain.cargo.len(), 3);
    }

    // S9b
    #[test]
    fn parting_shot_to_zero_in_the_fight_sinks_and_tows() {
        let mut found = 0;
        for seed in 0..400 {
            let mut session = at_sea(seed, 3);
            session.encounter_choice("fight").unwrap();
            session.world.captain.ship.as_mut().unwrap().hull = 1;
            // Every flee escapes, so only the parting shot can sink.
            session.world.captain.ship.as_mut().unwrap().speed = 1000.0;
            let origin = session.world.voyage.origin_id.clone();
            let step = session.naval_round("flee").unwrap();
            if !step.escaped || step.hull_damage == 0 {
                continue;
            }
            found += 1;
            assert!(step.player_sunk, "seed {seed}");
            assert_eq!(step.phase, "resolved");
            assert_eq!(step.sink_cause, "parting_shot");
            assert_eq!(step.towed_to, origin);
            assert!(session.encounter.is_none());
            assert_eq!(session.world.voyage.status, VoyageStatus::InPort);
            assert!(session.world.captain.ship.as_ref().unwrap().hull >= 1);
        }
        assert!(found > 0, "no parting shot in 400 seeds");
    }

    // S10
    #[test]
    fn crew_gone_plunder_unchanged() {
        let mut session = at_sea(1, 3);
        session.world.captain.silver = 500;
        session.plunder();
        assert_eq!(session.world.captain.silver, 375);
        let cargo: Vec<i64> = held(&session).into_iter().map(|(_, q)| q).collect();
        assert_eq!(cargo, vec![12, 1, 1]);
        assert_eq!(session.world.voyage.status, VoyageStatus::AtSea);
    }

    // S11
    #[test]
    fn sink_step_fields() {
        let mut session = at_sea(1, 3);
        let step = sink_in_round(&mut session);
        assert!(step.player_sunk);
        assert_eq!(step.towed_to, session.world.voyage.origin_id);
        assert_eq!(step.sink_silver_lost, 149);
        assert_eq!(
            step.sink_cargo_lost,
            vec![("grain".to_string(), 17), ("spice".to_string(), 1)]
        );
        assert!(step.hull_after >= 1);
        assert_eq!(step.sink_claims_paid, 0);
        assert_eq!(step.sink_cause, "fight");
        let port = session.world.port(&step.towed_to).unwrap().name.clone();
        assert!(
            step.message.ends_with(&format!(
                "Your ship goes down - towed to {port} - lost 149 silver and 18 cargo."
            )),
            "{}",
            step.message
        );
    }

    // S12
    #[test]
    fn sink_message_ascii_and_r4() {
        let cargo = vec![("grain".to_string(), 17), ("spice".to_string(), 1)];
        assert_eq!(
            sink_message("fight", "Port Royal", 150, &cargo),
            "Your ship goes down - towed to Port Royal - lost 150 silver and 18 cargo."
        );
        assert_eq!(
            sink_message("fight", "Port Royal", 0, &cargo),
            "Your ship goes down - towed to Port Royal - lost 18 cargo."
        );
        assert_eq!(
            sink_message("parting_shot", "Port Royal", 150, &[]),
            "Your ship goes down - towed to Port Royal - lost 150 silver."
        );
        assert_eq!(
            sink_message("fight", "Port Royal", 0, &[]),
            "Your ship goes down - towed to Port Royal."
        );
        assert_eq!(
            sink_message("storm", "Port Royal", 150, &cargo),
            "The storm breaks your ship - towed to Port Royal - lost 150 silver and 18 cargo."
        );
        assert_eq!(
            sink_message("pirates", "Port Royal", 0, &[]),
            "Pirates hole your ship - towed to Port Royal."
        );
        assert_eq!(
            sink_message("event", "", 5, &[]),
            "Your ship goes down - lost 5 silver."
        );
        for line in [
            sink_message("fight", "Port Royal", 150, &cargo),
            sink_message("storm", "", 0, &[]),
            sink_message("pirates", "X", 1, &cargo),
        ] {
            assert!(line.is_ascii() && !line.contains("--"), "{line}");
        }
    }

    // S13
    #[test]
    fn approach_flee_to_zero_sinks_at_that_step() {
        let mut found = 0;
        for seed in 0..200 {
            let mut session = at_sea(seed, 3);
            session.world.captain.ship.as_mut().unwrap().hull = 1;
            let origin = session.world.voyage.origin_id.clone();
            session.ensure_encounter(None, None).unwrap();
            // The flee roll alone, on a copy: the sink draws nothing more.
            let mut copy = session.clone();
            let ship = copy.combat_ship().unwrap();
            let mut enc = copy.encounter.clone().unwrap();
            let (_, damage, _) = encounter::resolve_flee(&mut enc, &ship, &mut copy.rng);
            if damage == 0 {
                continue;
            }
            let defeats = session.world.captain.naval_defeats;
            let step = session.encounter_choice("flee").unwrap();
            found += 1;
            assert!(step.player_sunk, "seed {seed}");
            assert_eq!(step.phase, "resolved");
            assert_eq!(step.hull_damage, damage);
            assert_eq!(step.towed_to, origin);
            assert_eq!(step.sink_silver_lost, 149);
            assert!(
                !step.message.contains('\n'),
                "no fight opened: {}",
                step.message
            );
            assert!(session.encounter.is_none());
            assert_eq!(session.world.captain.naval_defeats, defeats + 1);
            assert_eq!(session.world.voyage.status, VoyageStatus::InPort);
            let (mut a, mut b) = (session.rng.clone(), copy.rng.clone());
            for _ in 0..8 {
                assert_eq!(a.random(), b.random(), "seed {seed}");
            }
        }
        assert!(found > 0, "no damaging approach flee in 200 seeds");
    }

    // S14
    #[test]
    fn storm_to_zero_sinks_and_tows() {
        let (before, session, turn) = sea_sink("storm");
        let sink = turn.sink.clone().unwrap();
        assert_eq!(
            session.world.day,
            before.world.day + 1,
            "the day ticks once"
        );
        assert_eq!(session.world.voyage.status, VoyageStatus::InPort);
        assert_eq!(
            session.world.captain.naval_defeats,
            before.world.captain.naval_defeats
        );
        assert_eq!(session.world.voyage.destination_id, sink.towed_to);
        assert!(!sink.towed_to.is_empty());
        assert_eq!(
            session.world.captain.ship.as_ref().unwrap().hull,
            sink.hull_after
        );
        assert!(sink.hull_after >= 1);
        assert!(sink
            .message
            .starts_with("The storm breaks your ship - towed to "));
        assert_eq!(
            turn.notes.last(),
            Some(&sink.message),
            "in the day's report"
        );
        let grain: i64 = held(&session)
            .iter()
            .filter(|(g, _)| g == "grain")
            .map(|(_, q)| q)
            .sum();
        assert!(grain <= 23 - 17, "{grain}");
    }

    // S15
    #[test]
    fn pirate_event_to_zero_sinks_and_tows() {
        let (before, session, turn) = sea_sink("pirates");
        let sink = turn.sink.unwrap();
        assert_eq!(session.world.voyage.status, VoyageStatus::InPort);
        assert_eq!(
            session.world.captain.naval_defeats,
            before.world.captain.naval_defeats
        );
        assert!(sink
            .message
            .starts_with("Pirates hole your ship - towed to "));
        assert!(session.world.captain.ship.as_ref().unwrap().hull >= 1);
    }

    // S16
    #[test]
    fn no_ship_at_sea_with_zero_hull() {
        let afloat = |session: &Session| {
            let hull = session.world.captain.ship.as_ref().unwrap().hull;
            hull > 0
        };
        let mut round = at_sea(1, 3);
        sink_in_round(&mut round);
        assert!(afloat(&round));
        let (flee, _) = sink_in_flee(3);
        assert!(afloat(&flee));
        for seed in 0..60 {
            let mut approach = at_sea(seed, 3);
            approach.world.captain.ship.as_mut().unwrap().hull = 1;
            let _ = approach.encounter_choice("flee");
            assert!(afloat(&approach), "approach seed {seed}");
            let mut sea = at_sea(seed, 3);
            sea.world.captain.ship.as_mut().unwrap().hull = 1;
            let _ = sea.advance();
            assert!(afloat(&sea), "sea seed {seed}");
        }
        // An old save at sea with hull 0 sinks on its next hull check.
        let mut old = at_sea(1, 3);
        old.world.captain.ship.as_mut().unwrap().hull = 0;
        let _ = old.advance();
        assert!(afloat(&old));
    }

    // S17
    #[test]
    fn voyage_policy_and_tow_to_origin_pays() {
        let (mut session, origin, lane) = insured_at_sea(2, vec![lot("grain", 23, 46, 0)]);
        let before = session.infra.claims.len();
        let outcome = session.sink_and_tow("fight", "pirates");
        assert_eq!(outcome.towed_to, origin);
        let claims = &session.infra.claims[before..];
        assert_eq!(claims.len(), 1);
        // 17 of 23 units that cost 46: capped at 34.
        assert_eq!(claims[0].loss_value, 34);
        assert!(claims[0].payout > 0 && claims[0].payout <= 34);
        let policy = session
            .infra
            .policies
            .iter()
            .find(|p| p.voyage_destination == lane)
            .unwrap();
        assert!(!policy.active, "the voyage policy ends with the tow");
    }

    // S18
    #[test]
    fn voyage_policy_and_tow_to_destination() {
        let (mut session, _origin, lane) = insured_at_sea(8, vec![lot("grain", 23, 2300, 0)]);
        let outcome = session.sink_and_tow("fight", "pirates");
        assert_eq!(outcome.towed_to, lane);
        assert!(outcome.claims_paid > 0);
    }

    fn wreck_claim_pays_for(cause: &str, incident: &str) {
        let (mut session, _, lane) = insured_at_sea(7, vec![lot("grain", 23, 2300, 0)]);
        let before = session.infra.claims.len();
        let silver_before = session.world.captain.silver;
        let outcome = session.sink_and_tow(cause, incident);
        assert_eq!(outcome.towed_to, lane);
        let claims = &session.infra.claims[before..];
        assert_eq!(
            claims.len(),
            1,
            "{incident}: one cargo claim, no hull claim"
        );
        assert_eq!(claims[0].incident_type, incident);
        assert!(
            claims[0].loss_value <= 1700,
            "{incident}: capped at cost basis"
        );
        assert!(outcome.claims_paid > 0, "{incident}: the claim pays");
        assert_eq!(
            session.world.captain.silver,
            silver_before - outcome.silver_lost + outcome.claims_paid
        );
    }

    /// The day's own sea-event sinking, with a cargo policy aboard.
    fn insured_sea_sink_pays(cause: &str) {
        let (before, _, _) = sea_sink(cause);
        let mut session = before.clone();
        session.infra.policies = insured_at_sea(1, Vec::new()).0.infra.policies;
        session.world.captain.cargo = vec![lot("grain", 23, 2300, 0)];
        let claims_before = session.infra.claims.len();
        let turn = session.advance().unwrap();
        let sink = turn.sink.expect("same day, same sinking");
        assert_eq!(sink.cause, cause);
        let claims = &session.infra.claims[claims_before..];
        let wreck: Vec<_> = claims.iter().filter(|c| c.incident_type == cause).collect();
        assert!(!wreck.is_empty(), "{cause}: a cargo claim is filed");
        assert!(sink.claims_paid > 0, "{cause}: the claim pays");
        let grain = content::content().good("grain").unwrap().base_price;
        assert!(wreck.iter().all(|c| c.loss_value <= (grain * 17).min(1700)));
    }

    #[test]
    fn a_storm_on_the_day_pays_the_cargo_claim() {
        insured_sea_sink_pays("storm");
    }

    #[test]
    fn a_pirate_event_on_the_day_pays_the_cargo_claim() {
        insured_sea_sink_pays("pirates");
    }

    #[test]
    fn storm_sinking_pays_the_cargo_claim() {
        wreck_claim_pays_for("storm", "storm");
    }

    #[test]
    fn pirate_event_sinking_pays_the_cargo_claim() {
        wreck_claim_pays_for("pirates", "pirates");
    }

    #[test]
    fn other_event_sinking_pays_the_cargo_claim() {
        wreck_claim_pays_for("event", "cargo_damaged");
        wreck_claim_pays_for("event", "event");
    }

    // S19
    #[test]
    fn claim_never_exceeds_cost_basis() {
        let base = content::content().good("grain").unwrap().base_price;
        for price in 0..=base * 3 {
            let (mut session, _, _) = insured_at_sea(2, vec![lot("grain", 9, price * 9, 0)]);
            let before = session.infra.claims.len();
            session.sink_and_tow("fight", "pirates");
            for claim in &session.infra.claims[before..] {
                assert!(claim.loss_value <= price * 6, "price {price}");
                assert!(claim.loss_value <= base * 6);
                assert!(claim.payout <= claim.loss_value);
            }
        }
    }

    // S20
    #[test]
    fn deferred_fees_at_tow_port() {
        let mut session = at_sea(1, 3);
        session.world.captain.silver = 100;
        session.world.captain.deferred_fees = vec![
            DeferredFee {
                fee_type: "port".into(),
                amount: 50,
                day: 1,
            },
            DeferredFee {
                fee_type: "port".into(),
                amount: 500,
                day: 1,
            },
        ];
        let outcome = session.sink_and_tow("fight", "pirates");
        assert_eq!(outcome.silver_lost, 30);
        assert_eq!(
            session.world.captain.silver, 20,
            "70 after the wreck, then 50 fee"
        );
        assert_eq!(session.world.captain.deferred_fees.len(), 1);
        assert_eq!(session.world.captain.deferred_fees[0].amount, 500);
        assert!(session.world.captain.silver >= 0);
    }

    // S21
    #[test]
    fn convoy_docks_after_tow() {
        let mut session = at_sea(1, 3);
        let ship = session.world.captain.ship.clone().unwrap();
        session.world.captain.fleet.push(FleetShip {
            ship,
            docked_port_id: String::new(),
            cargo: vec![stack("grain", 40)],
        });
        let outcome = session.sink_and_tow("fight", "pirates");
        let escort = &session.world.captain.fleet[0];
        assert_eq!(escort.docked_port_id, outcome.towed_to);
        assert_eq!(escort.cargo[0].quantity, 40);
    }

    // S22
    #[test]
    fn sink_when_not_at_sea_has_no_tow() {
        let mut session = Session::new("Ada", "merchant", 1, None).unwrap();
        session.world.captain.silver = 100;
        let port = session.world.voyage.destination_id.clone();
        let outcome = session.sink_and_tow("fight", "pirates");
        assert!(outcome.towed_to.is_empty());
        assert_eq!(outcome.message, "Your ship goes down - lost 30 silver.");
        assert_eq!(session.world.voyage.destination_id, port);
        assert_eq!(session.world.voyage.status, VoyageStatus::InPort);
    }

    // S23
    #[test]
    fn tow_records_no_visit() {
        let mut session = at_sea(1, 8);
        let standing = format!("{:?}", session.world.captain.standing);
        let culture = format!("{:?}", session.world.culture);
        session.sink_and_tow("fight", "pirates");
        assert_eq!(format!("{:?}", session.world.captain.standing), standing);
        assert_eq!(format!("{:?}", session.world.culture), culture);
    }

    // S24
    #[test]
    fn tow_port_without_shipyard_can_repair() {
        let mut session = at_sea(1, 0);
        let bare = session
            .world
            .ports
            .iter()
            .find(|port| !port.has_feature("shipyard"))
            .map(|port| port.id.clone())
            .expect("a port without a shipyard");
        session.world.voyage.origin_id = bare.clone();
        session.world.captain.silver = 5000;
        session.world.captain.ship.as_mut().unwrap().hull = 0;
        let outcome = session.sink_and_tow("fight", "pirates");
        assert_eq!(outcome.towed_to, bare);
        let hull = session.world.captain.ship.as_ref().unwrap().hull;
        session.repair(None).unwrap();
        assert!(session.world.captain.ship.as_ref().unwrap().hull > hull);
        assert!(!session.sail_lanes().is_empty());
    }

    // S25
    #[test]
    fn save_load_across_a_sink() {
        let dir = std::env::temp_dir().join(format!("pl-sink-{}", std::process::id()));
        let mut session = at_sea(1, 3);
        sink_in_round(&mut session);
        session.save(&dir, "sink").unwrap();
        let mut loaded = Session::load(&dir, "sink").unwrap().unwrap();
        let second = std::fs::read(loaded.save(&dir, "sink2").unwrap()).unwrap();
        let mut again = Session::load(&dir, "sink2").unwrap().unwrap();
        let third = std::fs::read(again.save(&dir, "sink3").unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(second, third, "a reload is stable");
        assert_eq!(loaded.world.voyage.status, VoyageStatus::InPort);
        assert_eq!(
            format!("{:?}", loaded.world.voyage),
            format!("{:?}", session.world.voyage)
        );
        assert_eq!(loaded.world.captain.silver, session.world.captain.silver);
        assert_eq!(held(&loaded), held(&session));
        assert_eq!(
            loaded.world.captain.ship.as_ref().unwrap().hull,
            session.world.captain.ship.as_ref().unwrap().hull
        );
    }

    // S26
    #[test]
    fn broke_after_sink_can_still_sail() {
        let mut session = at_sea(1, 3);
        session.world.captain.silver = 0;
        session.world.captain.cargo.clear();
        session.sink_and_tow("fight", "pirates");
        assert_eq!(session.world.captain.silver, 0);
        assert!(!session.sail_lanes().is_empty());
    }

    // S27
    #[test]
    fn no_second_sink_same_day() {
        let mut session = at_sea(1, 3);
        sink_in_round(&mut session);
        let silver = session.world.captain.silver;
        assert!(session.encounter.is_none());
        assert!(session.naval_round("broadside").is_err());
        assert!(session.naval_round("flee").is_err());
        assert_eq!(session.world.voyage.status, VoyageStatus::InPort);
        assert_eq!(session.world.captain.silver, silver);
    }

    // K1: the tow's arrival lines reach the step and the day's notes.
    #[test]
    fn tow_logs_policy_expiry_and_fees() {
        let (mut session, _origin, _lane) = insured_at_sea(2, vec![lot("grain", 4, 40, 0)]);
        session.world.captain.deferred_fees = vec![DeferredFee {
            fee_type: "port".into(),
            amount: 25,
            day: 1,
        }];
        let outcome = session.sink_and_tow("fight", "pirates");
        assert!(
            outcome
                .notes
                .iter()
                .any(|n| n.starts_with("Voyage policy expired")),
            "{:?}",
            outcome.notes
        );
        assert_eq!(
            outcome.notes.last().map(String::as_str),
            Some("Paid 25 silver in deferred fees.")
        );
        let mut round = at_sea(1, 3);
        let planned = round.world.voyage.destination_id.clone();
        let step = sink_in_round(&mut round);
        assert_eq!(step.sink_planned_destination, planned);
        assert_ne!(step.towed_to, planned);
    }

    // K2: a storm on the arrival day tows to the destination.
    #[test]
    fn arrival_day_sink_tows_to_the_destination() {
        let mut session = at_sea(1, 10);
        let destination = session.world.voyage.destination_id.clone();
        session.world.voyage.status = VoyageStatus::Arrived;
        let outcome = session.sink_and_tow("storm", "storm");
        assert_eq!(outcome.towed_to, destination);
        assert_eq!(outcome.planned_destination, destination);
    }

    // S28
    #[test]
    fn hunt_refused_at_floor() {
        let mut session = Session::new("Ada", "merchant", 1, None).unwrap();
        let template = session
            .world
            .captain
            .ship
            .as_ref()
            .unwrap()
            .template_id
            .clone();
        let floor = sink_hull_floor(&template);
        session.world.captain.ship.as_mut().unwrap().hull = floor;
        assert_eq!(
            session.hunt_bounty("nobody").unwrap_err(),
            SimError::HullTooLowToHunt {
                need: floor + 1,
                have: floor
            }
        );
        session.world.captain.ship.as_mut().unwrap().hull = floor + 1;
        assert!(!matches!(
            session.hunt_bounty("nobody"),
            Err(SimError::HullTooLowToHunt { .. })
        ));
    }
}

#[cfg(test)]
mod bank_tests {
    use super::*;
    use crate::bank::{self, BANK_MINIMUM};
    use crate::model::{CreditState, DeferredFee};

    /// A merchant docked at Porto Novo (a counting house) with silver.
    fn docked(silver: i64) -> Session {
        let mut session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        session.world.captain.silver = silver;
        session
    }

    /// Put the ship in port at `port_id` (test shortcut, no voyage).
    fn dock_at(session: &mut Session, port_id: &str) {
        session.world.voyage.destination_id = port_id.to_string();
        session.world.voyage.status = VoyageStatus::InPort;
    }

    #[test]
    fn seven_counting_houses_at_the_commercial_ports() {
        assert_eq!(
            bank::counting_house_ports(),
            [
                "al_manar",
                "ironhaven",
                "jade_port",
                "monsoon_reach",
                "porto_novo",
                "silva_bay",
                "typhoon_anchorage",
            ]
        );
        assert!(!bank::has_counting_house("palm_cove"));
    }

    #[test]
    fn deposit_requires_counting_house_and_minimum() {
        let mut session = docked(1000);
        dock_at(&mut session, "palm_cove");
        assert_eq!(session.deposit_silver(100), Err(SimError::NoCountingHouse));
        dock_at(&mut session, "porto_novo");
        assert_eq!(
            session.deposit_silver(49),
            Err(SimError::BelowBankMinimum { minimum: 50 })
        );
        assert_eq!(session.world.captain.silver, 1000);
        assert_eq!(session.deposit_silver(BANK_MINIMUM), Ok(50));
        assert_eq!(session.world.captain.silver, 950, "deposits are free");
        assert_eq!(session.deposit_silver(100), Ok(150));
        assert_eq!(
            session.deposit_silver(5000),
            Err(SimError::InsufficientSilver { have: 850 })
        );
        assert_eq!(session.bank_balances(), [("porto_novo".to_string(), 150)]);
        assert_eq!(session.banked_total(), 150);
        assert_eq!(session.books().banked, 150);
        let day = session.world.day;
        assert_eq!(session.infra.bank[0].opened_day, day);
        // At sea: refused.
        let lane = session.sail_lanes()[0].destination_id.clone();
        session.depart(&lane).unwrap();
        assert_eq!(
            session.deposit_silver(100),
            Err(SimError::MustBeDockedToBank)
        );
    }

    #[test]
    fn withdraw_local_fee_one_percent_min_one() {
        assert_eq!(bank::local_fee(100), 1);
        assert_eq!(bank::local_fee(50), 1);
        assert_eq!(bank::local_fee(1000), 10);
        assert_eq!(bank::local_fee(199), 1);
        let mut session = docked(2000);
        session.deposit_silver(1500).unwrap();
        assert_eq!(session.withdraw_silver(1000), Ok((990, 10)));
        assert_eq!(session.world.captain.silver, 500 + 990);
        assert_eq!(session.withdraw_silver(100), Ok((99, 1)));
        assert_eq!(
            session.withdraw_silver(1),
            Err(SimError::BelowBankFee { fee: 1 })
        );
        assert_eq!(
            session.withdraw_silver(500),
            Err(SimError::InsufficientBalance {
                port: "Porto Novo".to_string(),
                have: 400
            })
        );
        assert_eq!(session.withdraw_silver(400), Ok((396, 4)));
        assert!(session.infra.bank.is_empty(), "an emptied account closes");
        // Elsewhere: no local account to draw on.
        dock_at(&mut session, "palm_cove");
        assert_eq!(session.withdraw_silver(100), Err(SimError::NoCountingHouse));
    }

    #[test]
    fn letter_fee_five_percent_min_five() {
        assert_eq!(bank::letter_fee(1000), 50);
        assert_eq!(bank::letter_fee(100), 5);
        assert_eq!(bank::letter_fee(50), 5);
        assert_eq!(bank::letter_fee(199), 9);
        let mut session = docked(3000);
        session.deposit_silver(2000).unwrap();
        // Same port: that is a withdrawal.
        assert_eq!(
            session.draw_letter("porto_novo", 100),
            Err(SimError::LetterOnLocalAccount)
        );
        dock_at(&mut session, "silva_bay");
        // An empty account elsewhere.
        assert_eq!(
            session.draw_letter("al_manar", 100),
            Err(SimError::InsufficientBalance {
                port: content::content().port("al_manar").unwrap().name.clone(),
                have: 0
            })
        );
        assert_eq!(session.draw_letter("porto_novo", 1000), Ok((950, 50)));
        assert_eq!(session.world.captain.silver, 1000 + 950);
        assert_eq!(session.draw_letter("porto_novo", 100), Ok((95, 5)));
        assert_eq!(
            session.draw_letter("porto_novo", 5),
            Err(SimError::BelowBankFee { fee: 5 })
        );
        assert_eq!(session.banked_total(), 900);
        // Not at a counting house.
        dock_at(&mut session, "palm_cove");
        assert_eq!(
            session.draw_letter("porto_novo", 100),
            Err(SimError::NoCountingHouse)
        );
        // At sea.
        dock_at(&mut session, "porto_novo");
        let lane = session.sail_lanes()[0].destination_id.clone();
        session.depart(&lane).unwrap();
        assert_eq!(
            session.draw_letter("porto_novo", 100),
            Err(SimError::MustBeDockedToBank)
        );
        assert_eq!(session.banked_total(), 900);
    }

    #[test]
    fn bank_safe_from_wreck() {
        let mut session = docked(1499);
        session.deposit_silver(1000).unwrap();
        let lane = session.sail_lanes()[0].destination_id.clone();
        session.depart(&lane).unwrap();
        session.world.voyage.distance = 10;
        session.world.voyage.progress = 3;
        session.world.captain.silver = 499;
        let outcome = session.sink_and_tow("fight", "pirates");
        assert_eq!(outcome.silver_lost, 149, "30% of the 499 carried");
        assert_eq!(session.bank_balances(), [("porto_novo".to_string(), 1000)]);
    }

    #[test]
    fn bank_safe_from_plunder() {
        let mut session = docked(1400);
        session.deposit_silver(1000).unwrap();
        session.plunder();
        assert_eq!(
            session.world.captain.silver, 300,
            "a quarter of the 400 carried"
        );
        assert_eq!(session.banked_total(), 1000);
    }

    #[test]
    fn nothing_auto_draws_from_bank() {
        let mut session = docked(600);
        session.deposit_silver(600).unwrap();
        assert_eq!(session.world.captain.silver, 0);
        let day = session.world.day;
        session.world.captain.deferred_fees = vec![DeferredFee {
            fee_type: "port".into(),
            amount: 40,
            day,
        }];
        session.infra.credit = Some(CreditState {
            tier: "merchant_line".into(),
            credit_limit: 300,
            outstanding: 200,
            next_due_day: day,
            total_borrowed: 200,
            active: true,
            ..CreditState::default()
        });
        let lane = session.sail_lanes()[0].destination_id.clone();
        // The port fee is not taken from the bank either: departing with 0
        // carried is refused.
        assert!(matches!(
            session.depart(&lane),
            Err(SimError::NeedPortFee { .. })
        ));
        assert_eq!(session.banked_total(), 600);
        session.world.captain.silver = 3;
        session.depart(&lane).unwrap();
        assert_eq!(session.world.captain.silver, 0);
        for _ in 0..12 {
            if session.advance().is_err() {
                break;
            }
        }
        assert_eq!(session.bank_balances(), [("porto_novo".to_string(), 600)]);
        let credit = session.infra.credit.as_ref().unwrap();
        assert!(credit.defaults >= 1, "the unpaid line defaults");
        assert_eq!(session.banked_total(), 600, "no seizure on default");
    }

    #[test]
    fn campaign_counts_banked_silver() {
        let mut session = docked(2500);
        session.deposit_silver(2000).unwrap();
        let progress = crate::campaign::compute_victory_progress(&session.world, &session.books);
        let silver_req = |path: &str, text: &str| {
            progress
                .iter()
                .find(|p| p.path_id == path)
                .unwrap()
                .requirements
                .iter()
                .find(|r| r.description == text)
                .unwrap()
                .clone()
        };
        let lawful = silver_req(crate::campaign::PATH_LAWFUL_HOUSE, "2000+ silver");
        assert_eq!(lawful.detail, "Silver: 2500");
        assert!(
            lawful.action.is_empty(),
            "met with 500 carried and 2000 banked"
        );
    }

    #[test]
    fn near_bankruptcy_counts_banked_silver() {
        let fire = |carried: i64, banked: i64| {
            let mut world =
                crate::world::new_game("Ada", "merchant", 1, Some("porto_novo")).unwrap();
            world.day = 11;
            world.captain.silver = carried;
            let books = HouseBooks {
                banked,
                ..HouseBooks::default()
            };
            let mut state = NarrativeState::default();
            crate::narrative::evaluate_narrative(
                &mut state,
                &world,
                &ContractBoard::default(),
                &InfrastructureRecord::default(),
                &books,
                &[],
                Some("porto_novo"),
                &[],
            )
            .iter()
            .map(|beat| beat.id.clone())
            .collect::<Vec<_>>()
        };
        assert!(fire(10, 0).contains(&"near_bankruptcy".to_string()));
        assert!(!fire(10, 500).contains(&"near_bankruptcy".to_string()));
        assert!(fire(0, 2000).contains(&"wealth_milestone".to_string()));
    }

    /// Every victory path asks for silver. What is owed on a credit line is
    /// not the captain's, so drawing it must not move a path forward.
    #[test]
    fn silver_drawn_on_a_credit_line_is_not_victory_wealth() {
        fn silver_lines(session: &Session) -> Vec<String> {
            session
                .victory()
                .iter()
                .flat_map(|path| path.requirements.iter())
                .filter(|requirement| requirement.detail.starts_with("Silver: "))
                .map(|requirement| format!("{} / {}", requirement.detail, requirement.action))
                .collect()
        }

        let mut session = Session::new("Ada", "merchant", 11, Some("porto_novo")).unwrap();
        let carried = session.world().captain.silver;
        let before = silver_lines(&session);
        assert_eq!(before.len(), 4, "one silver requirement on each path");
        assert!(before
            .iter()
            .all(|line| line.starts_with(&format!("Silver: {carried} /"))));

        assert_eq!(session.take_credit("merchant_line", 100).unwrap(), 100);
        assert_eq!(session.world().captain.silver, carried + 100);
        assert_eq!(
            silver_lines(&session),
            before,
            "100 silver drawn on credit counted as the captain's own"
        );

        // Interest that has accrued is owed too.
        session
            .infra
            .credit
            .as_mut()
            .expect("a credit line")
            .interest_accrued = 7;
        session.project_books();
        let net = carried - 7;
        assert!(silver_lines(&session)
            .iter()
            .all(|line| line.starts_with(&format!("Silver: {net} /"))));

        // Paid off, the captain's silver is all the captain's again.
        session.repay_credit(107).unwrap();
        assert_eq!(session.world().captain.silver, net);
        assert!(silver_lines(&session)
            .iter()
            .all(|line| line.starts_with(&format!("Silver: {net} /"))));

        // Python counts borrowed silver, and the Python-compatible rules still do.
        let mut python = Session::new("Ada", "merchant", 11, Some("porto_novo")).unwrap();
        python.set_oracle_compat(true);
        let carried = python.world().captain.silver;
        python.take_credit("merchant_line", 100).unwrap();
        assert!(silver_lines(&python)
            .iter()
            .all(|line| line.starts_with(&format!("Silver: {} /", carried + 100))));
    }

    /// The journal's wealth beat marks silver the captain has made. Silver
    /// drawn on a credit line does not bring it on.
    #[test]
    fn silver_drawn_on_a_credit_line_does_not_bring_on_the_wealth_beat() {
        fn wealth_beat(session: &Session) -> bool {
            session
                .narrative()
                .fired
                .iter()
                .any(|beat| beat == "wealth_milestone")
        }
        // The journal looks when a sale is made.
        fn make_a_sale(session: &mut Session) {
            session.buy("grain", 1).unwrap();
            session.sell("grain", 1).unwrap();
        }

        let mut session = Session::new("Ada", "merchant", 11, Some("porto_novo")).unwrap();
        session.world.captain.silver = 1_990;
        session.take_credit("merchant_line", 100).unwrap();
        make_a_sale(&mut session);
        assert!(session.world().captain.silver >= 2_000);
        assert!(
            !wealth_beat(&session),
            "100 silver drawn on credit brought on the wealth beat"
        );

        // Two hundred more of the captain's own does.
        session.world.captain.silver += 200;
        make_a_sale(&mut session);
        assert!(wealth_beat(&session));

        // Python counts borrowed silver, and the Python-compatible rules still do.
        let mut python = Session::new("Ada", "merchant", 11, Some("porto_novo")).unwrap();
        python.set_oracle_compat(true);
        python.world.captain.silver = 1_990;
        python.take_credit("merchant_line", 100).unwrap();
        make_a_sale(&mut python);
        assert!(wealth_beat(&python));
    }

    /// Reputation judges a sale by its margin. The margin is over what the
    /// cargo sold actually cost, so a sale that loses silver is never a
    /// profitable trade, and earns no trust.
    ///
    /// Python reads the margin from an estimate taken after the sale, which
    /// falls back to the good's base price once the hold is empty. The
    /// Python-compatible rules keep that, and the parity scripts pin it.
    #[test]
    fn a_sale_that_loses_silver_is_not_a_profitable_trade() {
        let mut session = Session::new("Ada", "merchant", 42, None).unwrap();
        let trust = session.world().captain.standing.commercial_trust;
        let cost = session.buy("pelts", 8).unwrap().total_price;
        for _ in 0..4 {
            session.advance().unwrap();
        }
        let proceeds = session.sell("pelts", 8).unwrap().receipt.total_price;
        assert!(proceeds < cost, "{cost} then {proceeds}");

        let standing = &session.world().captain.standing;
        let lines: Vec<&str> = standing
            .incidents
            .iter()
            .map(|incident| incident.description.as_str())
            .collect();
        assert!(
            lines.iter().all(|line| !line.starts_with("Profitable")),
            "a sale of {proceeds} on a cost of {cost} was recorded as {lines:?}"
        );
        assert!(
            standing.commercial_trust <= trust,
            "a losing sale raised trust from {trust} to {}",
            standing.commercial_trust
        );
    }

    #[test]
    fn bank_messages_ascii_no_zero_terms() {
        let lines = [
            bank::deposit_message(500, "porto_novo"),
            bank::withdraw_message(500, 5),
            bank::withdraw_message(500, 0),
            bank::letter_message(1000, "silva_bay", 50),
            bank::letter_message(1000, "silva_bay", 0),
        ];
        let silva = content::content().port("silva_bay").unwrap().name.clone();
        assert_eq!(lines[0], "Banked 500 silver at Porto Novo.");
        assert_eq!(lines[1], "Withdrew 500 silver - fee 5.");
        assert_eq!(lines[2], "Withdrew 500 silver.");
        assert_eq!(
            lines[3],
            format!("Drew 1000 silver from {silva} by letter - fee 50.")
        );
        assert_eq!(
            lines[4],
            format!("Drew 1000 silver from {silva} by letter.")
        );
        let errors = [
            SimError::MustBeDockedToBank,
            SimError::NoCountingHouse,
            SimError::BelowBankMinimum { minimum: 50 },
            SimError::InsufficientBalance {
                port: "Porto Novo".into(),
                have: 3,
            },
            SimError::InsufficientSilver { have: 3 },
            SimError::BelowBankFee { fee: 5 },
            SimError::LetterOnLocalAccount,
            SimError::UsageBankDeposit,
            SimError::UsageBankWithdraw,
            SimError::UsageBankLetter,
        ];
        for text in lines
            .iter()
            .cloned()
            .chain(errors.iter().map(ToString::to_string))
        {
            assert!(text.is_ascii(), "{text}");
            assert!(!text.contains("--") && !text.contains("  "), "{text}");
            assert!(!text.contains(" 0 "), "no zero terms: {text}");
            // Notices and refusals read the same way: full sentences that end
            // with a full stop (usage lines aside).
            if !text.starts_with("Usage:") {
                assert!(text.ends_with('.'), "full stop: {text}");
            }
        }
    }

    #[test]
    fn save_v12_migrates_to_v13_empty_bank() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../parity");
        let loaded = Session::load(&root, "infrastructure_v12").unwrap().unwrap();
        assert!(loaded.infra.bank.is_empty());
        assert_eq!(loaded.banked_total(), 0);
        let mut data: serde_json::Value = serde_json::json!({"version": 12, "day": 4});
        crate::save::migrate_save(&mut data).unwrap();
        assert_eq!(data["version"], 13);
        assert_eq!(data["day"], 4);
    }

    #[test]
    fn save_v13_round_trip_with_accounts() {
        let dir = std::env::temp_dir().join(format!("portlight-bank-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut session = docked(3000);
        session.deposit_silver(700).unwrap();
        dock_at(&mut session, "al_manar");
        session.deposit_silver(300).unwrap();
        session.save(&dir, "bank").unwrap();
        let text = std::fs::read_to_string(dir.join("saves").join("bank.json")).unwrap();
        let file: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(file["version"], 13);
        assert_eq!(
            file["infrastructure"]["bank"],
            serde_json::json!([
                {"port_id": "al_manar", "balance": 300, "opened_day": 1},
                {"port_id": "porto_novo", "balance": 700, "opened_day": 1},
            ])
        );
        let again = Session::load(&dir, "bank").unwrap().unwrap();
        assert_eq!(again.infra.bank, session.infra.bank);
        assert_eq!(again.books().banked, 1000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_goes_from_v12_to_v13_when_an_account_opens() {
        let dir = std::env::temp_dir().join(format!("portlight-v12v13-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let version = |session: &mut Session, slot: &str| {
            session.save(&dir, slot).unwrap();
            let text =
                std::fs::read_to_string(dir.join("saves").join(format!("{slot}.json"))).unwrap();
            let file: serde_json::Value = serde_json::from_str(&text).unwrap();
            (
                file["version"].clone(),
                file["infrastructure"].get("bank").is_some(),
            )
        };
        let mut session = docked(1000);
        assert_eq!(
            version(&mut session, "before"),
            (serde_json::json!(12), false)
        );
        session.deposit_silver(50).unwrap();
        assert_eq!(version(&mut session, "open"), (serde_json::json!(13), true));
        session.withdraw_silver(50).unwrap();
        assert_eq!(
            version(&mut session, "closed"),
            (serde_json::json!(12), false)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_bank_not_serialized() {
        let dir = std::env::temp_dir().join(format!("portlight-nobank-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut session = docked(1000);
        session.deposit_silver(100).unwrap();
        session.withdraw_silver(100).unwrap();
        assert!(session.infra.bank.is_empty());
        session.save(&dir, "plain").unwrap();
        let text = std::fs::read_to_string(dir.join("saves").join("plain.json")).unwrap();
        let file: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            file["version"], 12,
            "no account: the v12 shape, Python-loadable"
        );
        assert!(file["infrastructure"].get("bank").is_none());
        // The snapshot's infrastructure block stays hidden, as before.
        assert!(!session.infra.is_visible());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn companion_role_effects_morale_triggers_and_dismiss_work() {
        let seat = |session: &mut Session, id: &str, role: &str, personality: &str, morale: i64| {
            session
                .world
                .captain
                .party
                .companions
                .push(crate::model::Companion {
                    companion_id: id.to_string(),
                    role_id: role.to_string(),
                    morale,
                    joined_day: session.world.day,
                    personality: personality.to_string(),
                });
        };

        // 1. Quartermaster trade_bonus reprices port markets on recruit and dismiss.
        let mut session = Session::new("Ada", "merchant", 1, Some("palm_cove")).unwrap();
        reprice_all(&mut session.world, true);
        let before_buy = session.world.port("palm_cove").unwrap().market[0].buy_price;
        session.recruit_companion("dockhand_pete").unwrap();
        assert_eq!(session.world.captain.party.companions.len(), 1);
        let mods_with_qm = pricing(&session.world);
        let base_mods = &custom_captain::captain_template(&session.world).pricing;
        assert!((mods_with_qm.sell_price_mult - (base_mods.sell_price_mult + 0.05)).abs() < 1e-9);
        assert!((mods_with_qm.buy_price_mult - (base_mods.buy_price_mult - 0.05)).abs() < 1e-9);
        // Profitable and losing trade triggers move Quartermaster morale (+5 / -3).
        session.buy("timber", 2).unwrap();
        session.world.captain.cargo[0].cost_basis = 1;
        session.sell("timber", 1).unwrap();
        assert_eq!(session.world.captain.party.companions[0].morale, 75);
        session.world.captain.cargo[0].cost_basis = 999;
        session.sell("timber", 1).unwrap();
        assert_eq!(session.world.captain.party.companions[0].morale, 72);
        session.dismiss_companion("dockhand_pete").unwrap();
        assert!(session.world.captain.party.companions.is_empty());
        let after_dismiss_buy = session.world.port("palm_cove").unwrap().market[0].buy_price;
        assert_eq!(before_buy, after_dismiss_buy);

        // 2. Surgeon heal_rate_bonus heals 2 days per tick and works at sea without surgeons_bay.
        let mut sea_session = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        seat(&mut sea_session, "dr_amara", "surgeon", "gentle", 70);
        sea_session
            .world
            .captain
            .injuries
            .push(injuries::create_injury("cut_hand", 1));
        sea_session.depart("al_manar").unwrap();
        let turn = sea_session.advance().unwrap();
        assert_eq!(sea_session.injuries()[0].heal_remaining, Some(8));
        assert!(turn.notes.iter().any(|n| n.contains("Healing: Cut Hand")));

        // 3. Personality modifier applies even when role base_delta is 0 (Coin Mariam lawful +2 on spared_enemy).
        let mut lawful_session = Session::new("Ada", "merchant", 1, Some("al_manar")).unwrap();
        seat(
            &mut lawful_session,
            "coin_mariam",
            "quartermaster",
            "lawful",
            70,
        );
        let reactions =
            companion::apply_morale_trigger(&mut lawful_session.world.captain, "spared_enemy");
        assert_eq!(reactions.len(), 1);
        assert_eq!(reactions[0].1, 2);
        assert_eq!(lawful_session.world.captain.party.companions[0].morale, 72);

        // 4. Marine damage_bonus adds +1 damage on hit in Session::fight.
        let mut hit_checked = false;
        for seed in 1..30 {
            let mut fight_plain = Session::new("Ada", "privateer", seed, None).unwrap();
            let mut fight_marine = Session::new("Ada", "privateer", seed, None).unwrap();
            seat(&mut fight_marine, "red_tomas", "marine", "pragmatic", 70);
            for s in [&mut fight_plain, &mut fight_marine] {
                let mut enc =
                    encounter::create_encounter(&s.world, &mut s.rng, Some("raj_the_quiet"))
                        .expect("raj_the_quiet");
                enc.phase = "duel".to_string();
                s.encounter = Some(enc);
            }
            let step_plain = fight_plain.fight("thrust").unwrap();
            if step_plain.damage_to_opponent > 0 {
                let step_marine = fight_marine.fight("thrust").unwrap();
                assert_eq!(
                    step_marine.damage_to_opponent,
                    step_plain.damage_to_opponent + 1
                );
                hit_checked = true;
                break;
            }
        }
        assert!(hit_checked);
    }

    #[test]
    fn sim_and_bounty_balance_fixes_df3_through_df32() {
        let cat = content::content();
        // DF-3: Bounty hunter home_region matches Crosswind Isle (East Indies)
        let bh = cat.captain("bounty_hunter").unwrap();
        assert_eq!(bh.home_port_id, "crosswind_isle");
        assert_eq!(bh.home_region, "East Indies");

        // DF-4: Institutions at ports without the shipyard feature do not claim institution_type "shipyard"
        for (inst_id, expected_type) in [
            ("tp_boat_yard", "boatyard"),
            ("sh_cotton_house", "warehouse"),
            ("pc_dock", "dock"),
            ("ps_dye_workshop", "workshop"),
            ("slh_warehouse", "warehouse"),
            ("ei_dye_works", "workshop"),
        ] {
            let inst = cat
                .port_institutions
                .iter()
                .chain(cat.port_institutions_east.iter())
                .flat_map(|p| p.institutions.iter())
                .find(|i| i.id == inst_id)
                .unwrap();
            assert_eq!(inst.institution_type, expected_type, "{inst_id}");
        }

        // DF-5: Ironhaven does not embargo its own weapons export
        let ih_pol = cat.port_politics("ironhaven").unwrap();
        assert!(ih_pol.trade_embargo.is_empty());

        // DF-7 & DF-27: Symmetric bloc rival and hostile lists
        let iron_pact = cat.trade_bloc("iron_pact").unwrap();
        assert!(iron_pact.hostile_to.iter().any(|b| b == "silk_circle"));
        let silk_circle = cat.trade_bloc("silk_circle").unwrap();
        assert!(silk_circle.rivals.iter().any(|b| b == "shadow_ports"));
        let shadow_ports = cat.trade_bloc("shadow_ports").unwrap();
        assert!(shadow_ports.rivals.iter().any(|b| b == "silk_circle"));

        // DF-20: Jade Port's jp_quality is The Quality Hall
        let jp_quality = cat
            .port_institution("jade_port")
            .unwrap()
            .institutions
            .iter()
            .find(|i| i.id == "jp_quality")
            .unwrap();
        assert_eq!(jp_quality.name, "The Quality Hall");

        // DF-30 & DF-31: Gnaw pays 250 silver; Scarlet Ana is in the Mediterranean
        let rewards = crate::bounty::table_rewards();
        assert!(rewards.contains(&("gnaw", 250)));
        let mut rng = PyRandom::from_seed(1);
        let full_board = crate::bounty::generate_bounty_board(&[], &mut rng, 10);
        let ana = full_board
            .iter()
            .find(|t| t.captain_id == "scarlet_ana")
            .unwrap();
        assert_eq!(ana.region, "Mediterranean");

        // DF-32: Privateer's -5 Iron Wolves grudge stays negative (-3) on a take-all duel win
        let mut priv_session = Session::new("Ada", "privateer", 1, None).unwrap();
        assert_eq!(
            priv_session.world.captain.standing.underworld,
            vec![("iron_wolves".to_string(), -5)]
        );
        let delta = record_duel_standing(
            &mut priv_session.world.captain.standing,
            "iron_wolves",
            true,
            false,
        );
        assert_eq!(delta, 2);
        let wolves = priv_session
            .world
            .captain
            .standing
            .underworld
            .iter()
            .find(|(id, _)| id == "iron_wolves")
            .unwrap()
            .1;
        assert_eq!(wolves, -3);
    }

    #[test]
    fn quantity_overflow_and_negative_inputs_return_errors_without_panicking() {
        let mut s = Session::new("Ada", "merchant", 1, None).unwrap();
        let max = i64::MAX;

        assert!(s.buy("grain", max).is_err());
        assert!(s.buy("grain", -1).is_err());
        assert!(s.sell("grain", max).is_err());
        assert!(s.sell("grain", -1).is_err());
        assert!(s.provision(max).is_err());
        assert!(s.provision(-1).is_err());
        assert!(s.hire_crew(max, "sailor").is_ok()); // clamps to available ship space
        assert!(s.hire_crew(max, "sailor").is_err()); // now CrewFull
        assert!(s.hire_crew(-1, "sailor").is_err());
        assert!(s.fire_crew(max, "sailor").is_ok()); // fires available sailors
        assert!(s.fire_crew(-1, "sailor").is_err());
        assert!(s.deposit_cargo("grain", max).is_err());
        assert!(s.deposit_cargo("grain", -1).is_err());
        assert!(s.withdraw_cargo("grain", max, None).is_err());
        assert!(s.withdraw_cargo("grain", -1, None).is_err());
        assert!(s.deposit_silver(max).is_err());
        assert!(s.deposit_silver(-1).is_err());
        assert!(s.withdraw_silver(max).is_err());
        assert!(s.withdraw_silver(-1).is_err());
        assert!(s.draw_letter("al_manar", max).is_err());
        assert!(s.draw_letter("al_manar", -1).is_err());
        assert!(s.take_credit("merchant_line", max).is_err());
        assert!(s.repay_credit(max).is_err());
        assert!(s.repay_credit(-1).is_err());
        assert!(s.transfer_cargo("grain", max, "sloop", "sloop").is_err());
        assert!(s.transfer_cargo("grain", -1, "sloop", "sloop").is_err());
        assert!(s.capture(max).is_err());
    }

    #[test]
    fn v0_3_2_gameplay_and_safety_fixes_hold() {
        // 1. i128::MAX seed does not overflow in Session::new
        let max_seed = Session::new("Ada", "merchant", i128::MAX, None);
        assert!(max_seed.is_ok());

        // 2. Unowned weapons cannot be maintained, upgraded, or field-repaired
        let mut s = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        let silver_before = s.world().captain.silver;
        assert!(s.maintain_weapon("cutlass").is_err());
        assert!(s.upgrade_weapon("cutlass").is_err());
        assert!(s.field_repair_weapon("cutlass").is_err());
        assert_eq!(s.world().captain.silver, silver_before);

        // 3. Pending-duel freeze & pay_off_duel
        s.world.pending_duel = Some(crate::model::PendingDuel {
            captain_id: "scarlet_ana".into(),
            captain_name: "Scarlet Ana".into(),
            faction_id: "crimson_tide".into(),
            personality: "balanced".into(),
            strength: 5,
            region: "Mediterranean".into(),
        });
        let day_before = s.world().day;
        let turn = s.advance().unwrap();
        assert!(turn.events.is_empty());
        assert_eq!(s.world().day, day_before);
        assert!(s.depart("al_manar").is_err());
        let tribute = s.pay_off_duel().unwrap();
        assert_eq!(tribute, 40);
        assert!(s.world().pending_duel.is_none());

        // 4. 3-stance duel win by HP lead against 11-HP pirate
        let mut found_hp_lead_win = false;
        for seed in 1..50 {
            let mut rng_win = crate::pyrand::PyRandom::from_seed(seed);
            let out = crate::duel::resolve_duel(
                &[
                    "parry".to_string(),
                    "parry".to_string(),
                    "parry".to_string(),
                ],
                "scarlet_ana",
                "Scarlet Ana",
                "aggressive",
                5,
                &mut rng_win,
                0,
            );
            let opp_dmg: i64 = out.rounds.iter().map(|r| r.damage_to_opponent).sum();
            let plr_dmg: i64 = out.rounds.iter().map(|r| r.damage_to_player).sum();
            if (10 - plr_dmg) - (11 - opp_dmg) >= 3 {
                assert!(out.player_won, "seed {seed} should win by HP lead");
                found_hp_lead_win = true;
                break;
            }
        }
        assert!(found_hp_lead_win);

        // 5. Curved multi-unit order pricing
        let mut trade_s = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        let (q1, _) = trade_s.quote_buy("grain", 1).unwrap();
        let (q10, avg10) = trade_s.quote_buy("grain", 10).unwrap();
        assert!(q10 >= q1 * 10, "10-unit buy walks the scarcity curve");
        assert!(avg10 >= q1);
        let receipt = trade_s.buy("grain", 10).unwrap();
        assert_eq!(receipt.total_price, q10);

        // 6. Contract destination-stock loophole closed
        let mut contract_s = Session::new("Ada", "merchant", 1, Some("corsairs_rest")).unwrap();
        contract_s.board.active.push(crate::model::ActiveContract {
            offer_id: "test-offer".into(),
            template_id: "shortage".into(),
            family: "shortage".into(),
            title: "Grain for Corsair's Rest".into(),
            accepted_day: 1,
            deadline_day: 20,
            good_id: "grain".into(),
            required_quantity: 5,
            delivered_quantity: 0,
            destination_port_id: "corsairs_rest".into(),
            reward_silver: 100,
            bonus_reward: 20,
            source_region: None,
            source_port: None,
            inspection_modifier: 1.0,
            status: "accepted".into(),
        });
        contract_s.buy("grain", 5).unwrap();
        let sale = contract_s.sell("grain", 5).unwrap();
        assert!(
            sale.contracts.is_empty(),
            "same-port cargo must not credit delivery contract"
        );
        assert_eq!(contract_s.board.active[0].delivered_quantity, 0);

        // 7. Emergency loan cap & repayment
        let mut loan_s = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        let borrowed = loan_s.take_credit("emergency", 200).unwrap();
        assert_eq!(borrowed, 200);
        // Second emergency loan while first is unpaid must fail
        assert!(loan_s.take_credit("emergency", 50).is_err());
        assert_eq!(loan_s.world().captain.deferred_fees[0].amount, 230);
        loan_s.repay_credit(230).unwrap();
        assert!(loan_s.world().captain.deferred_fees.is_empty());

        // 8. Insurance 1-per-family cap & hull vs cargo claim separation
        let mut ins_s = Session::new("Ada", "merchant", 1, Some("porto_novo")).unwrap();
        ins_s.buy_insurance("hull_basic", "", "", "").unwrap();
        assert!(
            ins_s
                .buy_insurance("hull_comprehensive", "", "", "")
                .is_err(),
            "cannot stack two hull policies"
        );
        ins_s.buy_insurance("cargo_standard", "", "", "").unwrap();
        // Hull incident (empty cargo_category) must trigger hull policy only, not cargo policy
        let hull_claims = crate::infrastructure::resolve_claim(
            &mut ins_s.infra,
            &mut ins_s.world.captain,
            "storm",
            100,
            1,
            "",
            "",
            "",
        );
        assert_eq!(hull_claims.len(), 1);
        assert_eq!(ins_s.infra.policies[0].claims_made, 1);
        assert_eq!(ins_s.infra.policies[1].claims_made, 0);

        // 9. Atomic save creates .bak on overwrite
        let dir = std::env::temp_dir().join(format!("portlight-v032-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = ins_s.save(&dir, "atomic").unwrap();
        ins_s.save(&dir, "atomic").unwrap();
        let bak = path.with_file_name("atomic.json.bak");
        assert!(bak.exists(), "overwrite should preserve .bak");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[path = "session_order_pricing_tests.rs"]
mod order_pricing_tests;
