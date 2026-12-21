//! Periodic 5-second off-screen background sector production & out-of-combat regen,
//! plus active-sector outpost structure and mining bot destruction systems.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::empire::AlertSeverity;
use domain::fleet::{FleetAssignment, MAX_SECTOR_FLEET_UNITS, SavedGarrisonUnit, fleet_unit_stats};
use domain::industry::{
    FactoryCycleInput, FactoryKind, ForgeRecipe, MINING_HUB_TETHER_RADIUS, ShipyardOutputMode,
    ShipyardRecipe, StructureKind, best_asteroid_grade_near, factory_has_power, factory_stats,
    sector_asteroid_nodes, sector_supports_outposts, step_factory_cycle,
    step_offscreen_ore_yield_with_bonus, structure_max_pools_with_mastery,
};
use domain::repair::{
    ENTITY_SHIELD_REGEN_DELAY_SECS, FLEET_HULL_REPAIR_DELAY_SECS, FLEET_HULL_REPAIR_RATE_PER_SEC,
    SHIP_SHIELD_REGEN_RATE_PER_SEC, STRUCTURE_SHIELD_REGEN_RATE_PER_SEC,
    calculate_out_of_combat_regen,
};
use domain::sector::{SectorId, sector_definition};

use crate::components::{FleetUnit, Health, MiningBot, MiningHub, OutpostFactory, Position2D};
use crate::messages::{
    EmpireAlertMessage, FactoryCycleCompletedMessage, OffscreenOreDepositedMessage,
    OutpostStructureDestroyedMessage,
};
use crate::resources::{
    ActiveSector, AmmoStock, ConquestState, DefenseWaveState, EmpireReserveState,
    FleetTransitRegistry, PlayerProgression, SectorRaidState, SectorRegistry, SimClockTimers,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::production::apply_forge_recipe_output;
use super::{
    count_total_empire_supply_and_cap, rebind_offscreen_orphaned_factories,
    sync_active_registry_orphaned_garrisons,
};

const BACKGROUND_PROD_TICK_SECS: f32 = 5.0;

struct PendingOffscreenFactory {
    sector_id: SectorId,
    structure_id: u64,
    parent_hub_id: u64,
    kind: FactoryKind,
    forge_recipe: ForgeRecipe,
    shipyard_recipe: ShipyardRecipe,
    paused: bool,
    output_mode: ShipyardOutputMode,
    cycle_progress: f32,
    pos: Vec2,
    elapsed: f32,
}

#[derive(SystemParam)]
pub struct BackgroundProdResources<'w> {
    active_sector: Res<'w, ActiveSector>,
    conquest_state: Res<'w, ConquestState>,
    defense_state: Res<'w, DefenseWaveState>,
    clock_timers: ResMut<'w, SimClockTimers>,
    registry: ResMut<'w, SectorRegistry>,
    raid_state: Res<'w, SectorRaidState>,
    transit_registry: Res<'w, FleetTransitRegistry>,
    reserve_state: ResMut<'w, EmpireReserveState>,
    progression: ResMut<'w, PlayerProgression>,
    ammo: ResMut<'w, AmmoStock>,
}

#[derive(SystemParam)]
pub struct BackgroundProdMessages<'w> {
    offscreen_ore_msgs: MessageWriter<'w, OffscreenOreDepositedMessage>,
    factory_msgs: MessageWriter<'w, FactoryCycleCompletedMessage>,
}

/// Periodic 5-second background tick over all *non-active* open sectors in [`SectorRegistry`]:
/// regenerates out-of-combat structure shields and allied fleet shields & hulls using the same
/// shared `domain::repair` rates as live combat, awards deterministic off-screen Ore from Mining
/// Hubs, and advances `ScrapSmelter`, `MunitionsForge`, and `FleetShipyard` cycles via
/// `domain::industry::step_factory_cycle` while persisting `cycle_progress`.
pub fn background_sector_production_system(
    time: Res<Time<Fixed>>,
    mut res: BackgroundProdResources,
    mut msgs: BackgroundProdMessages,
    active_hubs_q: Query<&Health, (With<MiningHub>, Without<FleetUnit>)>,
    active_fleet_q: Query<&Health, (With<FleetUnit>, Without<MiningHub>)>,
) {
    res.clock_timers.background_prod_accumulator += time.delta_secs();
    if res.clock_timers.background_prod_accumulator < BACKGROUND_PROD_TICK_SECS {
        return;
    }
    res.clock_timers.background_prod_accumulator -= BACKGROUND_PROD_TICK_SECS;

    let active = res.active_sector.current;
    let has_offscreen_sectors = res
        .registry
        .sectors
        .keys()
        .any(|&sec| sec != active && sector_supports_outposts(sec));
    if !has_offscreen_sectors {
        return;
    }

    let now_elapsed = res.clock_timers.sim_elapsed_secs;
    let has_mastery = res.defense_state.has_mastery();

    let active_hub_count = active_hubs_q
        .iter()
        .filter(|hp| !is_destroyed(hp.current))
        .count();
    let active_fleet_count = active_fleet_q
        .iter()
        .filter(|hp| !is_destroyed(hp.current))
        .count();
    let (mut total_empire_ships, global_supply_cap) = count_total_empire_supply_and_cap(
        active,
        active_fleet_count,
        active_hub_count,
        &res.registry,
        &res.transit_registry,
        &res.reserve_state,
        res.conquest_state.liberated_count(),
    );

    let mut pending_factories: Vec<PendingOffscreenFactory> = Vec::new();

    for (&sector_id, data) in &mut res.registry.sectors {
        if sector_id == active || !sector_supports_outposts(sector_id) {
            continue;
        }
        let elapsed = (now_elapsed - data.last_sim_elapsed_secs).max(0.0) as f32;
        data.last_sim_elapsed_secs = now_elapsed;
        if elapsed <= 0.0 {
            continue;
        }

        let under_offscreen_raid = res
            .raid_state
            .offscreen_raids
            .iter()
            .any(|r| r.sector == sector_id);
        if under_offscreen_raid {
            data.out_of_combat_secs = 0.0;
        } else {
            data.out_of_combat_secs += elapsed;
            let shield_regen_dt =
                (data.out_of_combat_secs - ENTITY_SHIELD_REGEN_DELAY_SECS).clamp(0.0, elapsed);
            let hull_regen_dt =
                (data.out_of_combat_secs - FLEET_HULL_REPAIR_DELAY_SECS).clamp(0.0, elapsed);
            for st in &mut data.structures {
                if st.hp <= 0.0 {
                    continue;
                }
                let (_, max_shield) =
                    structure_max_pools_with_mastery(st.kind, st.tier, has_mastery);
                st.shield = calculate_out_of_combat_regen(
                    st.shield,
                    max_shield,
                    data.out_of_combat_secs,
                    ENTITY_SHIELD_REGEN_DELAY_SECS,
                    STRUCTURE_SHIELD_REGEN_RATE_PER_SEC,
                    shield_regen_dt,
                );
            }
            for u in &mut data.garrison_units {
                if u.hp <= 0.0 {
                    continue;
                }
                let stats = fleet_unit_stats(u.kind);
                u.shield = calculate_out_of_combat_regen(
                    u.shield,
                    stats.shield,
                    data.out_of_combat_secs,
                    ENTITY_SHIELD_REGEN_DELAY_SECS,
                    SHIP_SHIELD_REGEN_RATE_PER_SEC,
                    shield_regen_dt,
                );
                u.hp = calculate_out_of_combat_regen(
                    u.hp,
                    stats.hp,
                    data.out_of_combat_secs,
                    FLEET_HULL_REPAIR_DELAY_SECS,
                    FLEET_HULL_REPAIR_RATE_PER_SEC,
                    hull_regen_dt,
                );
            }
            for u in &mut data.sweep_units {
                if u.hp <= 0.0 {
                    continue;
                }
                let stats = fleet_unit_stats(u.kind);
                u.shield = calculate_out_of_combat_regen(
                    u.shield,
                    stats.shield,
                    data.out_of_combat_secs,
                    ENTITY_SHIELD_REGEN_DELAY_SECS,
                    SHIP_SHIELD_REGEN_RATE_PER_SEC,
                    shield_regen_dt,
                );
                u.hp = calculate_out_of_combat_regen(
                    u.hp,
                    stats.hp,
                    data.out_of_combat_secs,
                    FLEET_HULL_REPAIR_DELAY_SECS,
                    FLEET_HULL_REPAIR_RATE_PER_SEC,
                    hull_regen_dt,
                );
            }
        }

        if data.structures.is_empty() {
            continue;
        }

        let asteroids = sector_asteroid_nodes(sector_id);
        let live_hub_ids: Vec<u64> = data
            .structures
            .iter()
            .filter(|s| s.kind == StructureKind::MiningHub && s.hp > 0.0)
            .map(|s| s.structure_id)
            .collect();

        for st in &mut data.structures {
            if st.hp <= 0.0 {
                continue;
            }
            match st.kind {
                StructureKind::MiningHub => {
                    let best_grade =
                        best_asteroid_grade_near(st.position, MINING_HUB_TETHER_RADIUS, &asteroids);
                    let (ore, next_remainder) = step_offscreen_ore_yield_with_bonus(
                        elapsed,
                        st.tier,
                        best_grade,
                        res.conquest_state.mining_bonus_mult(sector_id),
                        st.ore_remainder,
                    );
                    st.ore_remainder = next_remainder;
                    if ore > 0 {
                        res.progression.ore = res.progression.ore.saturating_add(ore);
                        msgs.offscreen_ore_msgs.write(OffscreenOreDepositedMessage {
                            sector: sector_id,
                            amount: ore,
                        });
                    }
                }
                StructureKind::Factory(fkind)
                    if factory_has_power(st.parent_hub_id, &live_hub_ids) =>
                {
                    pending_factories.push(PendingOffscreenFactory {
                        sector_id,
                        structure_id: st.structure_id,
                        parent_hub_id: st.parent_hub_id,
                        kind: fkind,
                        forge_recipe: st.forge_recipe,
                        shipyard_recipe: st.shipyard_recipe,
                        paused: st.paused,
                        output_mode: st.output_mode,
                        cycle_progress: st.cycle_progress,
                        pos: to_bevy_vec2(st.position),
                        elapsed,
                    });
                }
                _ => {}
            }
        }
    }

    for pf in pending_factories {
        let is_paused = pf.paused
            || (pf.kind == FactoryKind::FleetShipyard
                && res.reserve_state.shipyards_globally_paused);
        if is_paused {
            continue;
        }
        let stats = factory_stats(pf.kind);
        let cycle_secs = match pf.kind {
            FactoryKind::ScrapSmelter | FactoryKind::MunitionsForge => stats.cycle_secs,
            FactoryKind::FleetShipyard => pf.shipyard_recipe.cycle_secs(),
        }
        .max(0.1);

        let current_sector_fleet = if pf.kind == FactoryKind::FleetShipyard {
            res.registry
                .sectors
                .get(&pf.sector_id)
                .map_or(0, |d| d.garrison_units.len() + d.sweep_units.len())
        } else {
            0
        };

        let mut progress = pf.cycle_progress;
        let mut remaining_elapsed = pf.elapsed;
        let mut local_garrison_added = 0u32;

        while remaining_elapsed > 0.0 {
            let chunk = remaining_elapsed.min(cycle_secs);
            remaining_elapsed -= chunk;

            let has_capacity = match pf.kind {
                FactoryKind::ScrapSmelter => true,
                FactoryKind::MunitionsForge => {
                    !res.ammo.is_pack_full(pf.forge_recipe.ammo_pack_kind())
                }
                FactoryKind::FleetShipyard => {
                    let under_global_cap = total_empire_ships < global_supply_cap;
                    let mode_has_space = match pf.output_mode {
                        ShipyardOutputMode::Reserve => true,
                        ShipyardOutputMode::LocalGarrison => {
                            current_sector_fleet + (local_garrison_added as usize)
                                < MAX_SECTOR_FLEET_UNITS
                        }
                    };
                    under_global_cap && mode_has_space
                }
            };

            let step = step_factory_cycle(FactoryCycleInput {
                kind: pf.kind,
                shipyard_recipe: pf.shipyard_recipe,
                current_progress: progress,
                dt_secs: chunk,
                has_power: true,
                paused: false,
                available_ore: res.progression.ore,
                has_output_capacity: has_capacity,
            });
            let progress_advanced = (step.next_progress - progress).abs() > f32::EPSILON;
            progress = step.next_progress;

            if step.completed_cycles == 0 {
                if !progress_advanced {
                    break;
                }
                continue;
            }

            res.progression.ore = res.progression.ore.saturating_sub(step.ore_consumed);

            for _ in 0..step.completed_cycles {
                let summary = match pf.kind {
                    FactoryKind::ScrapSmelter => {
                        res.progression.credits = res
                            .progression
                            .credits
                            .saturating_add(stats.smelter_credits_output);
                        res.progression.scrap = res
                            .progression
                            .scrap
                            .saturating_add(stats.smelter_scrap_output);
                        format!("+{} SCRAP", stats.smelter_scrap_output)
                    }
                    FactoryKind::MunitionsForge => {
                        apply_forge_recipe_output(&mut res.ammo, pf.forge_recipe)
                    }
                    FactoryKind::FleetShipyard => {
                        let unit_kind = pf.shipyard_recipe.fleet_unit_kind();
                        total_empire_ships += 1;
                        match pf.output_mode {
                            ShipyardOutputMode::Reserve => {
                                res.reserve_state.pool.add(unit_kind, 1);
                                format!("RESERVE: {}", pf.shipyard_recipe.short_label())
                            }
                            ShipyardOutputMode::LocalGarrison => {
                                local_garrison_added += 1;
                                format!("GARRISON: {}", pf.shipyard_recipe.short_label())
                            }
                        }
                    }
                };
                msgs.factory_msgs.write(FactoryCycleCompletedMessage {
                    kind: pf.kind,
                    pos: pf.pos,
                    summary,
                    from_offscreen: true,
                });
            }
        }

        if let Some(entry) = res.registry.sectors.get_mut(&pf.sector_id) {
            if let Some(saved) = entry
                .structures
                .iter_mut()
                .find(|s| s.structure_id == pf.structure_id)
            {
                saved.cycle_progress = progress;
            }
            if pf.kind == FactoryKind::FleetShipyard && local_garrison_added > 0 {
                let unit_kind = pf.shipyard_recipe.fleet_unit_kind();
                let ustats = fleet_unit_stats(unit_kind);
                for _ in 0..local_garrison_added {
                    if entry.garrison_units.len() + entry.sweep_units.len()
                        >= MAX_SECTOR_FLEET_UNITS
                    {
                        break;
                    }
                    entry.garrison_units.push(SavedGarrisonUnit {
                        kind: unit_kind,
                        hp: ustats.hp,
                        shield: ustats.shield,
                        hub_id: pf.parent_hub_id,
                    });
                }
            }
        }
    }
}

#[derive(SystemParam)]
pub struct OutpostDestructResources<'w> {
    active_sector: Res<'w, ActiveSector>,
    registry: ResMut<'w, SectorRegistry>,
    reserve_state: ResMut<'w, EmpireReserveState>,
    destroyed_writer: MessageWriter<'w, OutpostStructureDestroyedMessage>,
    alert_writer: MessageWriter<'w, EmpireAlertMessage>,
}

type DestructHubsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static MiningHub,
        &'static Position2D,
        &'static Health,
    ),
    (Without<OutpostFactory>, Without<FleetUnit>),
>;
type DestructFactoriesQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut OutpostFactory,
        &'static Position2D,
        &'static Health,
    ),
    (Without<MiningHub>, Without<FleetUnit>),
>;
type DestructFleetQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut FleetUnit,
        &'static Position2D,
        &'static Health,
    ),
    (Without<MiningHub>, Without<OutpostFactory>),
>;

/// Despawns destroyed [`MiningHub`] and [`OutpostFactory`] entities in `SimSet::Combat`, removes
/// them from [`SectorRegistry`], re-binds orphaned sibling factories and rebinds/docks orphaned
/// garrisons when a hub falls, and emits [`OutpostStructureDestroyedMessage`] + [`EmpireAlertMessage`].
pub fn outpost_destruction_system(
    mut commands: Commands,
    mut res: OutpostDestructResources,
    hubs_q: DestructHubsQuery,
    mut factories_q: DestructFactoriesQuery,
    mut fleet_q: DestructFleetQuery,
) {
    let sector = res.active_sector.current;
    let sec_name = sector_definition(sector).name;
    let mut destroyed_hubs: Vec<(u64, Vec2)> = Vec::new();
    let mut surviving_hubs: Vec<(u64, Vec2)> = Vec::new();

    for (entity, hub, pos, hp) in &hubs_q {
        if is_destroyed(hp.current) {
            destroyed_hubs.push((hub.structure_id, pos.0));
            res.registry.remove_structure(sector, hub.structure_id);
            res.destroyed_writer
                .write(OutpostStructureDestroyedMessage {
                    kind: StructureKind::MiningHub,
                    position: pos.0,
                });
            res.alert_writer.write(EmpireAlertMessage {
                severity: AlertSeverity::Warning,
                sector,
                hub_id: Some(hub.structure_id),
                title: "STRUCTURE DESTROYED".to_string(),
                detail: format!("{sec_name} Mining Hub #{} destroyed!", hub.structure_id),
            });
            commands.entity(entity).despawn();
        } else {
            surviving_hubs.push((hub.structure_id, pos.0));
        }
    }

    if !destroyed_hubs.is_empty() {
        for (_, mut fac, fpos, fhp) in &mut factories_q {
            if is_destroyed(fhp.current)
                || !destroyed_hubs
                    .iter()
                    .any(|(id, _)| *id == fac.parent_hub_id)
            {
                continue;
            }
            fac.parent_hub_id = surviving_hubs
                .iter()
                .filter(|(_, hpos)| fpos.0.distance(*hpos) <= MINING_HUB_TETHER_RADIUS)
                .min_by(|(_, a), (_, b)| {
                    a.distance_squared(fpos.0)
                        .total_cmp(&b.distance_squared(fpos.0))
                })
                .map_or(0, |(id, _)| *id);
        }
        for (entity, mut unit, fpos, hp) in &mut fleet_q {
            if is_destroyed(hp.current) {
                continue;
            }
            let FleetAssignment::Garrison {
                sector: u_sec,
                hub_id,
            } = unit.assignment
            else {
                continue;
            };
            if u_sec != sector || !destroyed_hubs.iter().any(|(id, _)| *id == hub_id) {
                continue;
            }
            if let Some(&(nearest_id, _)) = surviving_hubs.iter().min_by(|(_, a), (_, b)| {
                a.distance_squared(fpos.0)
                    .total_cmp(&b.distance_squared(fpos.0))
            }) {
                unit.assignment = FleetAssignment::Garrison {
                    sector,
                    hub_id: nearest_id,
                };
            } else {
                res.reserve_state.pool.add(unit.kind, 1);
                commands.entity(entity).despawn();
            }
        }
        if let Some(entry) = res.registry.sectors.get_mut(&sector) {
            for &(removed_id, removed_pos) in &destroyed_hubs {
                rebind_offscreen_orphaned_factories(&mut entry.structures, removed_id);
                sync_active_registry_orphaned_garrisons(
                    &entry.structures,
                    &mut entry.garrison_units,
                    removed_id,
                    from_bevy_vec2(removed_pos),
                );
            }
        }
    }

    for (entity, factory, pos, hp) in &factories_q {
        if is_destroyed(hp.current) {
            res.registry.remove_structure(sector, factory.structure_id);
            res.destroyed_writer
                .write(OutpostStructureDestroyedMessage {
                    kind: StructureKind::Factory(factory.kind),
                    position: pos.0,
                });
            res.alert_writer.write(EmpireAlertMessage {
                severity: AlertSeverity::Warning,
                sector,
                hub_id: Some(factory.parent_hub_id),
                title: "STRUCTURE DESTROYED".to_string(),
                detail: format!(
                    "{sec_name} {} destroyed!",
                    factory_stats(factory.kind).display_name
                ),
            });
            commands.entity(entity).despawn();
        }
    }
}

/// Despawns destroyed [`MiningBot`] entities in `SimSet::Combat`.
pub fn mining_bot_destruction_system(
    mut commands: Commands,
    bots_q: Query<(Entity, &Health), With<MiningBot>>,
) {
    for (entity, hp) in &bots_q {
        if is_destroyed(hp.current) {
            commands.entity(entity).despawn();
        }
    }
}
