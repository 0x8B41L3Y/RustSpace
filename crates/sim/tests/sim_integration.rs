//! Consolidated headless ECS integration test binary for `crates/sim`.
//!
//! All integration suites live under `crates/sim/tests/suites/` so Cargo compiles and
//! links a single integration binary (`sim_integration`) and executes suites in parallel.

mod common;

#[path = "suites/audit_p0_regressions.rs"]
mod audit_p0_regressions;
#[path = "suites/audit_p1_regressions.rs"]
mod audit_p1_regressions;
#[path = "suites/autopilot.rs"]
mod autopilot;
#[path = "suites/combat_ai_and_boss.rs"]
mod combat_ai_and_boss;
#[path = "suites/combat_sim.rs"]
mod combat_sim;
#[path = "suites/coverage_gaps.rs"]
mod coverage_gaps;
#[path = "suites/defense_gate_victory.rs"]
mod defense_gate_victory;
#[path = "suites/economy_and_loadout.rs"]
mod economy_and_loadout;
#[path = "suites/empire_and_alerts.rs"]
mod empire_and_alerts;
#[path = "suites/factories_and_raids.rs"]
mod factories_and_raids;
#[path = "suites/fleet_sim.rs"]
mod fleet_sim;
#[path = "suites/freeze_soak.rs"]
mod freeze_soak;
#[path = "suites/garrison_and_transit.rs"]
mod garrison_and_transit;
#[path = "suites/hardening_pass1.rs"]
mod hardening_pass1;
#[path = "suites/mining_bots.rs"]
mod mining_bots;
#[path = "suites/npc_roles.rs"]
mod npc_roles;
#[path = "suites/outpost_persistence.rs"]
mod outpost_persistence;
#[path = "suites/polish_and_repairs.rs"]
mod polish_and_repairs;
#[path = "suites/quests_sim.rs"]
mod quests_sim;
#[path = "suites/reserves_and_supply.rs"]
mod reserves_and_supply;
#[path = "suites/rts_foundation.rs"]
mod rts_foundation;
#[path = "suites/save_load.rs"]
mod save_load;
#[path = "suites/sector_sweep.rs"]
mod sector_sweep;
#[path = "suites/sectors_and_loot.rs"]
mod sectors_and_loot;
#[path = "suites/ships_and_upgrades.rs"]
mod ships_and_upgrades;
#[path = "suites/stronghold_conquest.rs"]
mod stronghold_conquest;
#[path = "suites/task26_regressions.rs"]
mod task26_regressions;
#[path = "suites/tower_defense.rs"]
mod tower_defense;
