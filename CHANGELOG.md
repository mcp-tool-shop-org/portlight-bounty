# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **Hugging Face landing art dataset (`mcp-tool-shop/portlight-bounty-landing-art`):** added the dataset card ([`hf/portlight-bounty-landing-art/README.md`](hf/portlight-bounty-landing-art/README.md)), derived `ImageFolder` metadata for all 78 landing plates ([`hf/portlight-bounty-landing-art/metadata.jsonl`](hf/portlight-bounty-landing-art/metadata.jsonl)), the stdlib generator and `--stage` verifier (`tools/build_hf_art_dataset.py`), and tests (`tools/test_build_hf_art_dataset.py`).

### Fixed

- **Save recovery:** a damaged save slot now loads from its backup (`<slot>.json.bak`), and `Session::loaded_from_backup()` says so. With no readable backup the load fails with "Save file is corrupt" where it used to read as an empty slot. Saving over a damaged slot no longer copies the damage over the last good backup, and the slot list shows a damaged slot through its backup.
- **Custom captain saves:** a save now keeps a custom captain's template under a top-level `custom_captain` key, so the captain's prices and modifiers survive a load. A save without the key, which is every Python save, loads as before, and the Python game ignores the key. The parity loader (`portlight load`, and `load` in a script not marked `# v0.3.2`) still answers as Python does.
- **Order pricing:** an order now costs what the same units cost bought one at a time, and a sale pays what the same units fetch sold one at a time, however either is split. Each unit is priced at the stock it meets with the function that sets the shelf price; a sold unit also meets the flood penalty the units before it built up. The 0.3.2 curve stepped only every five units, so eight pelts cost 107 silver as one order, 226 as orders of four, three and one, and 269 one at a time. They now cost 190 every way. A large order no longer gets a discount: 26 grain cost 304 where they cost 208, and 23 grain sold into a port that wants ten fetch 203 where they fetched 384.
- **Scarcity ceiling:** scarcity now lifts a price to at most 3.5 times its level at target stock for every stock, not only for an empty shelf. The last pelt on a shelf cost 99 and an empty shelf quoted 35; both are now 35, and a price never falls as a shelf empties.
- **Selling back to the same port:** a port never pays more for a good than it charged for it, however long the captain waits. Python lifts that cap after three days, which let a captain buy a shelf out and sell it back into the shortage. The cap is each unit's own share of the cost, in whole silver, so a lot never pays back more than it cost. Twelve grain bought for 91 sold straight back for 96, and six round trips in a day made 18 silver; the same six now lose 92. A shelf of pelts bought for 107 sold back for 143 after four days at the dock; it now costs 190 and sells back for 94. Trading between ports is untouched, and so is cargo that was not paid for: pelts hunted in port sell there at the shelf price.
- **Slow shelves:** six shelves have a restock rate of 0.3 (opium at Corsair's Rest, porcelain at Thornport, black powder at Spice Narrows, and weapons, silk and porcelain at Coral Throne). The restock formula rounds that to nothing, so they never refilled unless a market event filled them. A shelf that is short, and whose daily restock rounds to nothing, now gains one unit every `round(1 / restock_rate)` days: every third day at 0.3, so an empty shelf of four refills in twelve days.
- **Opening prices:** a new game's shelves show the captain's own prices, under the scarcity ceiling, from the first day. They showed prices without the captain's terms until the first trade or the first day's end, so the first order was charged a price the shelf did not show.
- **Victory wealth:** silver owed on a credit line, principal and accrued interest, no longer counts toward the silver a victory path asks for, nor toward the journal's wealth beat (`HouseBooks::credit_owed`). Drawing 100 silver on the merchant line moved every path's silver from 550 to 650, and brought the wealth beat on at 1,990 silver of the captain's own.
- **Reputation and a sale's margin:** reputation now judges a sale by its margin over what the cargo sold actually cost. It read the cost from an estimate taken after the sale, which falls back to the good's base price once the hold is empty, so a sale at a loss could be recorded as a profit. Eight pelts bought for 190 and sold back for 94 were recorded as a "Profitable pelts trade (+46% margin)" and raised trust by 2; the same sale now leaves no incident. In the day-60 sweep the runs that end under 200 silver fall from 27 to 2 of 810.
- **Parity tools on Windows:** `pin_tuned.py`, `check.py --write-golden`, `roster_options.py` and `victory_cases.py` now write Unix line endings on every platform. A run on Windows had committed `parity/rust_tuned_pins.json` with CRLF line endings; it is LF again.

### Tests

- **Shipped-rules goldens (`parity/shipped`):** 13 scripts that run the rules the game ships with, each checked against a snapshot written by this port and labelled `rust-shipped-rules`. The Python parity scripts run in Python-compatible mode and could not see these rules. `cargo test -p portlight-sim --test shipped_rules` runs them, and CI names the step. A script now opts in with the marker `# v0.3.2` on a line of its own; the same text inside a name or a longer comment no longer switches the rules.
- **Order-pricing invariants (`session_order_pricing_tests.rs`):** ten tests over every port, good and captain type: an order and a sale cost the same however they are split (cargo bought at the same port included, and a sale that draws on two lots), a price never falls as a shelf empties, the shelf price is the price of one unit, a same-day round trip never makes money, neither does buying part or all of a shelf and selling it back on any day of the following month, and pelts hunted in port sell at the shelf price. The slow-shelf restock, the wealth beat and the dockhand's purse have their own tests. Twelve of the thirteen shipped-rules goldens were written again for the new prices, and `unpaid_wages_at_sea.txt` buys different goods because three porcelain now cost more than the captain holds.
- **Balance sweep bot:** the sweep's traders were built on the bulk discount. They now plan a cargo unit by unit across goods, sell while the next unit fetches more than a unit cost, stock stores before cargo, hire up to the ship's minimum crew, and sell spare cargo or work the docks when they cannot pay to leave. The contract runner takes a lot only when the whole lot pays and the purse can still leave port, buys up to three spare units against rough seas, and sails to make up a lot that arrives short. The 98% gate is unchanged, and the sweep passes it: 268 of 270 contract runs complete a contract (266 before the pricing change), with a day-60 field median of 5,770 (38,495 before).
- **Tuning overlay fence (`tests/tuned_overlay.rs`):** `the_corsair_is_tunable_in_price_terms_alone` applies each of the corsair's three price terms and checks that the overlay refuses its provision burn, its starting silver, its other voyage terms and its luxury bonus. `parity/rust_tuned_pins.json` is generated again for the new rows: 131 entries over 33 scripts, with the three corsair scripts new to it and the two scholar scripts gone from it.

### Changed

- **Licence:** the pictures (every .png, .jpg, .jpeg, .svg, .webp and .gif file) are now licensed CC BY 4.0, credit "mcp-tool-shop"; everything else stays MIT. Pictures in v0.3.2 and earlier, and identical copies of them later, also remain available under MIT. README (8 languages), the handbook art page, the landing card and the footer say so.
- **Dockhand:** the dockhand starts with 450 silver (300 before), and the Rust tuning's two earlier price rows for it (buy 1.07, sell 0.95) are removed. Once an order was priced unit by unit, 300 silver at those prices no longer covered a first contract's cargo: in the day-60 sweep the dockhand ended under 200 silver in 65 of 90 runs and completed no contract in 9 of its 30 contract runs. After the change those figures are 12 of 90 and none. The tuning overlay may now raise the dockhand's starting silver, and no other captain's (`tuned.rs`). A `python-base` build keeps Python's 300. Its buying price is set under Captain balance, next.
- **Captain balance:** the Rust tuning's price and provision rows are derived again for unit-by-unit pricing, with the day-60 sweep, one term for each captain. The buying price is 0.94 of list for the dockhand (1.0 in Python), 0.98 for the privateer (0.95), 1.06 for the smuggler (1.0), 1.10 for the corsair (1.05) and 1.11 for the bounty hunter (1.05); the scholar burns provisions at 0.98 (0.75). These six rows replace the eleven from the earlier pricing. The corsair is new to the overlay, for its three price terms only (`tuned::PRICE_ONLY_CAPTAINS`): at Python's terms it scored 44% above the navigator, and neither could be moved. All nine types now score within 15% of the field median of 5,563, where five were outside it, and a contract completes on 268 of 270 contract runs, as before. The cost: runs that end under 200 silver rise from 2 of 810 to 31, of which 17 are the bounty hunter's and 29 are in the two free-trading strategies, which no type's score rests on. Removing the earlier rows alone gave 15. `docs/playtest/balance` holds this run, and a `python-base` build keeps Python's terms.
- **CI:** every action in `ci.yml` is pinned to a commit, the Godot job builds on the Rust version `rust-toolchain.toml` pins (it used a floating `stable`), and the coverage job fails under 90% line coverage for the three measured crates (91.12% when set). Codecov's project threshold is 1%. CI now runs on every pull request, docs-only ones included, so that its six jobs can be required on `main`; a docs-only push to `main` still does not run it.
- **Docs:** the README and SECURITY.md now say that the chart opens a local port when started with `--playtest-port=N`. They said the game opens no network connection.
- **Art record:** the README and the handbook now say how the 36 ship pictures were made: Blender renders of four hull meshes, built with Nano Banana 2 plates and Tripo v3.1 image-to-3D conversion. Only the Hugging Face card said so before. The README also carries the handbook's note that pictures published in v0.3.2 and earlier stay available under MIT.

## [0.3.2] - 2026-10-18

Source-only developer release closing the 11-seat `v0.3.1` audit across simulation data safety, economy & contract balance, duel resolution, insurance & debt rules, Godot UI feedback, CLI diagnostics, canon sync, and GitHub Pages workflow hardening.

### Added

- Duel pay-off option (`Session::pay_off_duel`, script verb `pay_off_duel`, and Godot encounter `Pay off` button) and round-by-round duel exchange recaps (`logic::duel_exchange_lines`) in the Godot chart log.
- Per-unit curved order pricing quotes (`economy::quote_buy`, `economy::quote_sell`, `Session::quote_buy`, `Session::quote_sell`) used by the Godot market affordability stepper (`clamped_trade_qty`).

### Changed

- **Pending-duel freeze:** A pending duel now freezes `Session::advance` in both sea and harbour without ticking reputation, contracts, or upkeep, holds arrival short of port when a duel triggers on the final voyage leg day, blocks `voyage::depart` and the departure-check modal, and disables/relabels the Godot Next Day button (`"Resolve the duel first"`).
- **Duel winnability & standing:** Time-out duels are now won by the player when leading by 3 or more HP (`(player_hp - opponent_hp) >= 3`), and `Session::finish_duel` applies `standing_delta` to `standing.underworld`.
- **Order pricing & scarcity:** Multi-unit `buy` and `sell` orders walk the per-unit supply/demand curve (`execute_buy_order` / `execute_sell_order`), and 0-stock scarcity spikes are dampened (`scarcity.min(3.5)`).
- **Contracts & bounties:** Delivery and shortage contracts reject cargo bought at the destination port (`source_port == port_id`), `Session::sell` checks contract delivery per consumed FIFO cargo slice, contract completion applies `trust_delta`/`standing_delta`/`heat_delta` to captain reputation, and accepted bounties block repeat farming once a target has been defeated (`times_defeated > 0`).
- **Emergency loans & debt visibility:** Capped emergency loans to 1 active unpaid loan in `deferred_fees` (200 silver ceiling), allowed `repay_credit` to pay down `deferred_fees`, subtracted unpaid emergency loans from victory wealth checks (`campaign::wealth` and `evaluate_shadow`), and surfaced total debt on the Harbour desk and `Ledger:` status line.
- **Insurance & crew starvation/desertion:** Enforced 1 active policy per family (`hull`, `premium_cargo`, `contract_guarantee`), separated hull vs. cargo claim triggers, capped total claim payouts at `loss_value`, floored unpaid-wage desertion at `crew_min`, prevented morale gain at 0 crew, warned on departing with 0 provisions (`" - crew will starve"`), and logged insurance payouts and crew losses in the Day's Report.
- **Data safety & CLI:** Made `write_save` atomic via synced `.tmp` + `.bak` rename, validated save `voyage.origin_id`/`destination_id` against loaded ports and clamped numeric fields in `save::decode`, guarded seed increment (`wrapping_add`) and silver/day math (`saturating_add`/`saturating_sub`), verified weapon ownership before charging for `maintain_weapon`/`upgrade_weapon`/`field_repair_weapon`, honoured `PORTLIGHT_SAVE_ROOT` and distinguished damaged vs. empty save slots in `portlight-godot`, and printed failing script errors to `stderr` in `portlight-cli`.
- **Canon & CI:** Synced Bounty Hunter and Shadow Kai canon tables (`DF-3`, `DF-34`, `DF-35`) with simulation values, clarified source-only developer release instructions across `README*` and the handbook, and pinned `pages.yml` to `ubuntu-24.04` with `persist-credentials: false` and `contents: read` top-level permissions.

## [0.3.1] - 2026-10-18

Source-only developer release (`1cdadb2`) adding documentation, handbook, translation, and repository atlas updates on top of the re-cut `v0.3.0` (`f1003751`).

### Changed

- Synchronized canon status tables across `docs/canon/` for `DF-34` through `DF-48` and updated the handbook, landing site, and multi-language READMEs for first-time headless Godot asset import (`godot --headless --path godot --import --quit`), manifest `0.3.0`, and the silent-chart disclosure.
- Regenerated the `atlas/` codebase index and statistics against `f1003751`.

### Fixed (landed in re-cut `v0.3.0` tag `f1003751`, documented in `0.3.1`)

- Hardened `ci.yml` by pinning runner images to `ubuntu-24.04` and setting explicit top-level `permissions: contents: read` (note: `pages.yml` runner pinning and job-scoped write permissions landed after `v0.3.1`, and CodeQL uses GitHub's default setup rather than a separate `codeql.yml`).
- Clarified `LICENSE` with the canonical `MIT License` header at line 1 ahead of the deck-prop provenance note.
- Scrubbed local playtest artifact paths from public documentation (`docs/DESIGN-FIXES.md`, `docs/PORTING-PLAN.md`, `docs/UI-UX-AUDIT.md`), deleted 13 internal playtest/handoff files under `docs/playtest/` and `docs/`, and removed non-shipped dev artifacts (`.claude/scheduled_tasks.lock`).
- Rewrote `godot/assets/landing/MANIFEST.json` version metadata from `0.4.3` to `0.3.0`, scrubbed local source paths, updated the manifest SHA-256 pin in `crates/portlight-godot/src/landing.rs`, and removed unshipped `well_1x1` from `portlight-chart` seam allowances so the 5-id runtime seam allowlist matches the 17 reachable harbour/flag/prop plates (out of 78 total entries in `MANIFEST.json`).
- Guarded single-call simulation economy, bank, fleet, crew, and provision mutations against negative inputs and integer overflow (`buy`, `sell`, `bank_deposit`, `bank_withdraw`, `bank_letter`, `deposit_to_warehouse`, `withdraw_from_warehouse`, `repay_credit`, `hire_crew`, `fire_crew`, `provision`, `transfer_cargo`, `transfer_crew`).
- Fixed `portlight script -` so reading from stdin executes the script instead of exiting early, and rejected unknown flags or missing values in `portlight new` with exit code 2.
- Added `equip_style` and `dismiss` (alias for `dismiss_companion`) to the CLI script runner.
- Fixed Godot route-pirate boarding duel resolution so `take_all` and `spare` log honest route-pirate messages without claiming unapplied underworld standing deltas, and exposed `state.pending_duel` in the headless playtest snapshot.
- Fixed recruit notice formatting on the Godot Crew desk so companion `greeting` lines render without doubled quotes.

## [0.3.0] - 2026-10-18

> **Tag disclosure:** `v0.3.0` was initially published at `30fd2dd` (00:18 ET) and re-pointed to annotated tag `f1003751` (03:32 ET) to include the `f1003751` audit fixes listed above before `v0.3.1` (`1cdadb2`) was cut. Published tags will not be moved going forward.

### Added

- Armoury merchant shop on the Crew desk (`SECTION_GEAR`): displays carried melee, ranged, and armour gear alongside the docked port merchant's name, title, personality, markup, description, greeting, and regional stock (`DF-46`).
- Style master and skill trainer port presence on the Crew desk (`SECTION_TRAINING`): renders resident master and trainer descriptions and dialog, gates fighting-style learning on `training_port_ids` or `masters_at_port`, and gates skill learning on `trainers_at` or `training_port_feature` (`DF-39`).
- Gear maintenance and blacksmith quality upgrades (`Session::upgrade_weapon`, `Session::field_repair_weapon`, Crew desk `Maintain` and `Upgrade` buttons, and script runner `smith` and `field_repair` verbs) (`DF-39`).
- Companion role effects wired across voyage speed, route danger, customs inspection evasion, market buy/sell pricing, injury healing rate (including at-sea surgeon treatment), and personal combat damage/interception, plus party cohesion, summary, role descriptions, and companion dismissal (`Session::dismiss_companion`, `dismiss_companion` script verb) on the Crew desk (`DF-34`).
- Full companion morale trigger coverage (`combat_won`, `combat_lost`, `crew_killed`, `profitable_trade`, `losing_trade`, `contraband_trade`, `spared_enemy`, `took_all`, `fled_combat`, `injury_sustained`, `long_voyage`, `port_arrival`, `nemesis_defeated`), personality modifier application when a role's base delta is zero, and companion `loyalty_line` / `warning_line` display on the Crew desk (`DF-35`).
- Multi-language README translations (`README.ja.md`, `README.zh.md`, `README.es.md`, `README.fr.md`, `README.hi.md`, `README.it.md`, `README.pt-BR.md`).

### Changed

- Canon lore and catalog alignment (`DF-1`–`DF-8`, `DF-12`–`DF-16`, `DF-18`, `DF-20`, `DF-27`, `DF-28`, `DF-37`): Dimitri Andros's sea sighting is filed under `porto_novo`, Porto Novo's power structure and Harbor Master's Tower beacon are aligned with canon, Silva Bay's repair and war-fleet prose matches the simulation, cross-port network NPC names and the Rosa/Ingrid sea-widows description use canonical names and regions, same-name NPCs/merchants/companions are disambiguated, The Bounty Hunter's `home_region` is `East Indies` (`crosswind_isle`), non-shipyard institutions use accurate `institution_type` values, Ironhaven's `trade_embargo` omits `weapons`, trade-bloc `rivals` and `hostile_to` lists are symmetric, and Jade Port's `jp_quality` is `The Quality Hall`.
- Bounty balance and standing fixes (`DF-30`, `DF-31`, `DF-32`): Gnaw's bounty reward is raised from 200 to 250 silver, Scarlet Ana's bounty region is set to `Mediterranean` (matching her Corsair's Rest sighting), and `record_duel_standing` preserves existing negative underworld standing down to `-100` so The Privateer's `-5` Iron Wolves grudge moves to `-3` on a take-all win instead of clamping to `0`.

## [0.2.0] - 2026-10-17

### Added

- Counting-house silver accounts at seven ports (`bank_deposit`, `bank_withdraw`, `bank_letter`) on the Harbour desk and in the script runner, with version-13 saves when an account is open.
- Sinking consequences and recovery: hull-zero wreck penalty (30% of carried silver, ~75% of each cargo good), tow to the nearer voyage endpoint with a per-class patched hull floor, cargo insurance payouts on a wreck, low-hull departure warnings, and a hunt hull floor.
- Combat and contract recap cards: per-row causes, fight cost lines (hull and crew lost), boarding meter on the Naval card, duel and sinking rows, and contract completion/expiry/breach recaps.
- Closed bounty loop on the Hunt screen (accept, hunt, defeat, and claim) and the Bounty Hunter archetype's +25% claim reward via `tuned_overlay.json`.
- Fighting-style equipping (`Session::equip_style` and the Crew screen `Equip` control) and active-injury body-part checks on style training and equipping.
- Rust-tuned captain pricing and burn overlay (`crates/portlight-sim/data/tuned_overlay.json`), pinned in `parity/rust_tuned_pins.json` with a `python-base` feature to compile the overlay out, plus the deterministic day-60 type-balance bot (`balance_bot`) and contraband reachability probe (`contraband_probe`).
- First-voyage chart hints and docked desk consistency (Escape closes the active desk, undock clears open desks, and only one desk opens at a time).
- Canon documentation (Phases 1–6) under `docs/canon/`: 20 ports, 21 landmarks, 15 sea lanes, 7 trade blocs, 4 pirate factions, 9 player archetypes, 8 pirate captains, 9 player-type guides, 10 companions, 5 companion roles, 5 regional officer pools, 10 style masters, 5 skill trainers, and 14 merchants.

### Changed

- Contract-sale feedback shows partial-sale progress, `'incl. bonus'` notices, and live progress on the contract strip; abandoning a contract names the progress it loses.
- Day's report opens before a same-tick sea encounter when advancing the voyage.
- Shortage offer reasons, crew training/skill/recruit notices, and four catalog copy overrides (`COPY_OVERRIDES` in `tools/extract_content.py`) use display names and clean ASCII prose.

### Fixed

- Buying ammunition without a matching firearm or mechanical launcher is refused before silver is taken, and upgrading a launcher preserves existing ammunition for that slot.
- Loading a save restores route `lore_name` values from the content catalog.
- The pictures are under the MIT license with the rest of the repository. The barrel, bollard, cart, crate, and torch are built by `build_prop()` in ai-rpg-stage, commit `55ac9b2`. The v0.1.0 preface said the record did not name who made them.

## [0.1.0] - 2026-10-09

First GitHub release of the Rust port and the Godot chart.

### Added

- The simulation crate, checked against the Python game at `9b02494`.
- A command-line runner: `new`, `script`, and `load`.
- The Godot 4.7 chart: new game, save and load, sail, market, contracts, crew, shipyard, harbour, hunt, journal, the day's report, and sea fights.
- The landing bundle at manifest 0.4.3. The v0.1.0 tag said the pictures were outside the MIT grant. That sentence was wrong. See 0.2.0.
- A landing page and a handbook.
- Patch coverage fails under 90%. The repository-wide percentage aims at 90% and stays informational. The Godot crate is outside that report.

### Changed

- `portlight --help` lists the script commands the runner actually accepts, and the exit codes it uses.
