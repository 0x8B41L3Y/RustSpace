//! Open-sector industry systems: Asteroid Resource Node spawning, Mining Hub / Turret / Factory
//! placement, selling & upgrades, Autonomous Mining Bot state machine, Modular Factory production,
//! persistent `SectorRegistry` snapshot/restore, periodic off-screen catch-up, Base Raids, and
//! Empire Overview caching.

mod background;
mod commands;
mod logistics;
mod overview;
mod production;
mod raids;
mod spawns;

use bevy::prelude::*;
use domain::fleet::calculate_global_supply_cap;
use domain::industry::{
    MINING_HUB_TETHER_RADIUS, SavedSectorStructure, StructureKind, calculate_structure_repair_cost,
    sector_supports_outposts, structure_stats,
};
use domain::models::Position;
use domain::sector::SectorId;

use crate::resources::{EmpireReserveState, FleetTransitRegistry, SectorRegistry, SimClockTimers};

pub use background::{
    background_sector_production_system, mining_bot_destruction_system, outpost_destruction_system,
};
pub use commands::{OutpostCommandMessages, process_outpost_commands_system};
pub use overview::refresh_empire_overview_system;
pub use production::{mining_hub_and_bots_system, outpost_factory_production_system};
pub(super) use raids::promote_offscreen_raid_to_live;
pub use raids::{collect_offscreen_raids_for_save, sector_base_raid_system};
pub use spawns::collect_sector_outposts_for_save;
pub(super) use spawns::{
    restore_sector_outposts, snapshot_active_sector_outposts, spawn_outpost_turret,
    spawn_sector_asteroids,
};

/// Advances [`SimClockTimers::sim_elapsed_secs`] in `FixedUpdate` (`SimSet::Input`) without
/// mutating [`SectorRegistry`] at 60 Hz.
pub fn tick_sector_registry_clock_system(
    time: Res<Time<Fixed>>,
    mut clock_timers: ResMut<SimClockTimers>,
) {
    clock_timers.sim_elapsed_secs += time.delta_secs();
}

/// Computes `(total_empire_ships, global_supply_cap)` across active-sector units,
/// off-screen persisted garrisons, in-transit squads, and docked Empire Reserves.
pub(crate) fn count_total_empire_supply_and_cap(
    active_sector: SectorId,
    active_fleet_count: usize,
    active_hub_count: usize,
    registry: &SectorRegistry,
    transit_registry: &FleetTransitRegistry,
    reserve_state: &EmpireReserveState,
    conquered_strongholds: usize,
) -> (usize, usize) {
    let mut offscreen_garrison = 0usize;
    let mut offscreen_hubs = 0usize;
    for (&sec, data) in &registry.sectors {
        if sec == active_sector || !sector_supports_outposts(sec) {
            continue;
        }
        offscreen_garrison += data.garrison_units.iter().filter(|u| u.hp > 0.0).count();
        offscreen_garrison += data.sweep_units.iter().filter(|u| u.hp > 0.0).count();
        offscreen_hubs += data
            .structures
            .iter()
            .filter(|s| s.kind == StructureKind::MiningHub && s.hp > 0.0)
            .count();
    }
    let transit_count: usize = transit_registry.squads.iter().map(|s| s.units.len()).sum();
    let total_ships = active_fleet_count
        .saturating_add(offscreen_garrison)
        .saturating_add(transit_count)
        .saturating_add(reserve_state.pool.total());
    let total_hubs = active_hub_count.saturating_add(offscreen_hubs);
    let supply_cap = calculate_global_supply_cap(total_hubs, conquered_strongholds);
    (total_ships, supply_cap)
}

pub(super) fn rebind_offscreen_orphaned_factories(
    structures: &mut [SavedSectorStructure],
    removed_hub_id: u64,
) {
    let surviving_hubs: Vec<(u64, Position)> = structures
        .iter()
        .filter(|s| {
            s.kind == StructureKind::MiningHub && s.structure_id != removed_hub_id && s.hp > 0.0
        })
        .map(|s| (s.structure_id, s.position))
        .collect();

    for st in structures.iter_mut() {
        if matches!(st.kind, StructureKind::Factory(_))
            && st.hp > 0.0
            && st.parent_hub_id == removed_hub_id
        {
            st.parent_hub_id = surviving_hubs
                .iter()
                .filter(|(_, hpos)| {
                    domain::math::distance(st.position, *hpos) <= MINING_HUB_TETHER_RADIUS
                })
                .min_by(|(_, a), (_, b)| {
                    let da = domain::math::distance(st.position, *a);
                    let db = domain::math::distance(st.position, *b);
                    da.total_cmp(&db)
                })
                .map_or(0, |(id, _)| *id);
        }
    }
}

pub(super) fn structure_repair_cost(
    kind: StructureKind,
    current_hp: f32,
    max_hp: f32,
) -> (u32, u32) {
    let stats = structure_stats(kind);
    calculate_structure_repair_cost(current_hp, max_hp, stats.credit_cost, stats.scrap_cost)
}
