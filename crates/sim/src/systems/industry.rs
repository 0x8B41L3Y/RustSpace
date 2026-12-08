//! Open-sector industry systems: Asteroid Resource Node spawning, Mining Hub / Turret / Factory
//! placement, selling & upgrades, Autonomous Mining Bot state machine, Modular Factory production,
//! persistent `SectorRegistry` snapshot/restore, periodic off-screen catch-up, and Base Raids.

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::{distribute_damage, is_destroyed};
use domain::config::SHIELD_DAMAGE_RATIO;
use domain::defense::{TurretKind, turret_stats};
use domain::empire::{
    AlertSeverity, EconomyFactoryInput, EconomyHubInput, OutpostSnapshot, SectorSweepSnapshot,
    calculate_defender_power, calculate_economy_telemetry, calculate_offscreen_raid_step,
    calculate_outpost_defense_rating, calculate_raider_squad_power,
};
use domain::fleet::{
    FleetAssignment, FleetUnitKind, MAX_SECTOR_FLEET_UNITS, SavedGarrisonUnit,
    calculate_garrison_patrol_position, calculate_global_supply_cap, fleet_unit_stats,
};
use domain::industry::{
    AsteroidGrade, FactoryKind, ForgeRecipe, MAX_MINING_HUB_TIER, MINING_BOT_ASTEROID_RIM_PADDING,
    MINING_BOT_DEPOSIT_RADIUS, MINING_BOT_HIT_RADIUS, MINING_BOT_MAX_HP, MINING_BOT_MAX_SHIELD,
    MINING_BOT_REBUILD_DELAY_SECS, MINING_BOT_SPEED_PER_60HZ, MINING_HUB_HIT_RADIUS,
    MINING_HUB_TETHER_RADIUS, MINING_HUB_TURRET_PERIMETER_RADIUS, SavedSectorState,
    SavedSectorStructure, ShipyardOutputMode, ShipyardRecipe, StructureKind,
    best_asteroid_grade_near, calculate_offscreen_ore_yield, calculate_raid_plan,
    calculate_structure_repair_cost, can_place_outpost_structure, factory_stats, hub_bot_cap,
    mining_duration_secs, mining_hub_tier_stats, mining_hub_upgrade_cost, mining_trip_ore_yield,
    sector_asteroid_nodes, sector_is_contested_for_raids, sector_raid_threat_rate,
    sector_supports_outposts, structure_sell_refund_full, structure_stats,
};
use domain::models::{Faction, LaserAmmoType, Position};
use domain::movement::clamp_to_world_bounds;
use domain::repair::calculate_out_of_combat_regen;
use domain::save::SavedFleetUnit;
use domain::sector::{SectorId, sector_definition};

use crate::components::{
    Alien, AsteroidNode, CombatDamageTimer, Combatant, DefenseTurret, FireCooldown, FleetOrder,
    FleetUnit, Health, MiningBot, MiningBotState, MiningHub, OutpostFactory, Position2D,
    RaiderTarget, Shield,
};
use crate::messages::{
    DeployFromReserveMessage, EmpireAlertMessage, FactoryCycleCompletedMessage,
    OreDepositedMessage, OutpostRaidStartedMessage, OutpostStructureDestroyedMessage,
    OutpostStructurePlacedMessage, PlaceOutpostStructureMessage, RecallToReserveMessage,
    RepairOutpostAllMessage, RepairStructureMessage, SellOutpostStructureMessage,
    SetFactoryPausedMessage, SetFactoryRecipeMessage, SetGlobalShipyardPauseMessage,
    SetShipyardOutputModeMessage, UpgradeMiningHubMessage,
};
use crate::resources::{
    ActiveOffscreenRaid, ActiveSector, AmmoStock, EmpireOverviewCache, EmpireReserveState,
    FleetCommandState, FleetTransitRegistry, NextAlienId, PersistentSectorData, PlayerProgression,
    SectorRaidState, SectorRegistry, SimRng, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::fleet::spawn_fleet_unit;
use super::spawn_alien_entity;

const BACKGROUND_PROD_TICK_SECS: f32 = 5.0;
const OFFSCREEN_RAID_STEP_SECS: f32 = 2.0;
const EMPIRE_CACHE_REFRESH_SECS: f32 = 0.5;
const BOTTLENECK_ALERT_COOLDOWN_SECS: f32 = 90.0;
const BOT_ARRIVAL_THRESHOLD_PX: f32 = 10.0;

/// Spawns deterministic [`AsteroidNode`] entities for `sector_id` (empty for `DefenseGate`).
pub(super) fn spawn_sector_asteroids(commands: &mut Commands, sector_id: SectorId) {
    for node in sector_asteroid_nodes(sector_id) {
        let pos = to_bevy_vec2(node.position);
        commands.spawn((
            AsteroidNode {
                node_id: node.id,
                grade: node.grade,
                radius: node.radius,
            },
            Position2D(pos),
            Transform::from_xyz(pos.x, pos.y, 1.5),
        ));
    }
}

/// Spawns a single autonomous [`MiningBot`] docked around its parent [`MiningHub`].
pub(super) fn spawn_mining_bot(
    commands: &mut Commands,
    hub_structure_id: u64,
    hub_pos: Vec2,
    slot_idx: usize,
) {
    let angle = (slot_idx as f32) * (TAU / 4.0) + 0.35;
    let spawn_pos = hub_pos + Vec2::new(angle.cos(), angle.sin()) * 48.0;
    commands.spawn((
        MiningBot {
            hub_structure_id,
            target_asteroid_id: None,
            target_pos: spawn_pos,
            state: MiningBotState::MovingToAsteroid,
            cargo_ore: 0,
            mine_timer: 0.0,
            heading: angle,
        },
        Combatant {
            faction: Faction::Player,
            hit_radius: MINING_BOT_HIT_RADIUS,
            is_targetable: true,
        },
        Position2D(spawn_pos),
        Transform::from_xyz(spawn_pos.x, spawn_pos.y, 7.0)
            .with_rotation(Quat::from_rotation_z(angle)),
        Health {
            current: MINING_BOT_MAX_HP,
            max: MINING_BOT_MAX_HP,
        },
        Shield {
            current: MINING_BOT_MAX_SHIELD,
            max: MINING_BOT_MAX_SHIELD,
        },
    ));
}

/// Spawns a persistent player-owned [`MiningHub`] combatant entity along with its initial
/// full complement of autonomous [`MiningBot`]s for `tier`.
pub(super) fn spawn_mining_hub(
    commands: &mut Commands,
    structure_id: u64,
    tier: u8,
    pos: Vec2,
    hp_override: Option<f32>,
    shield_override: Option<f32>,
) {
    let clamped_tier = tier.clamp(1, MAX_MINING_HUB_TIER);
    let tier_stats = mining_hub_tier_stats(clamped_tier);
    let hp = hp_override
        .unwrap_or(tier_stats.max_hp)
        .clamp(1.0, tier_stats.max_hp);
    let shield = shield_override
        .unwrap_or(tier_stats.max_shield)
        .clamp(0.0, tier_stats.max_shield);

    commands.spawn((
        MiningHub {
            structure_id,
            tier: clamped_tier,
            tether_radius: MINING_HUB_TETHER_RADIUS,
            harvest_progress: 0.0,
            bot_rebuild_timer: MINING_BOT_REBUILD_DELAY_SECS,
        },
        Combatant {
            faction: Faction::Player,
            hit_radius: MINING_HUB_HIT_RADIUS,
            is_targetable: true,
        },
        Position2D(pos),
        Transform::from_xyz(pos.x, pos.y, 5.5),
        Health {
            current: hp,
            max: tier_stats.max_hp,
        },
        Shield {
            current: shield,
            max: tier_stats.max_shield,
        },
        CombatDamageTimer::default(),
    ));

    for slot in 0..tier_stats.bot_cap {
        spawn_mining_bot(commands, structure_id, pos, slot);
    }
}

/// Spawns a persistent open-sector [`DefenseTurret`] combatant entity (`structure_id > 0`).
pub(super) fn spawn_outpost_turret(
    commands: &mut Commands,
    structure_id: u64,
    kind: TurretKind,
    pos: Vec2,
    hp_override: Option<f32>,
    shield_override: Option<f32>,
) {
    let stats = turret_stats(kind);
    let hp = hp_override.unwrap_or(stats.hp).clamp(1.0, stats.hp);
    let shield = shield_override
        .unwrap_or(stats.shield)
        .clamp(0.0, stats.shield);

    commands.spawn((
        DefenseTurret {
            structure_id,
            kind,
            aim_angle: 0.0,
            pulse_timer: 0.0,
        },
        Combatant {
            faction: Faction::Player,
            hit_radius: stats.hit_radius,
            is_targetable: true,
        },
        Position2D(pos),
        Transform::from_xyz(pos.x, pos.y, 6.5),
        Health {
            current: hp,
            max: stats.hp,
        },
        Shield {
            current: shield,
            max: stats.shield,
        },
        CombatDamageTimer::default(),
        FireCooldown(0.0),
    ));
}

/// Spawns a persistent modular [`OutpostFactory`] combatant entity tethered to `parent_hub_id`.
#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_outpost_factory(
    commands: &mut Commands,
    structure_id: u64,
    parent_hub_id: u64,
    kind: FactoryKind,
    pos: Vec2,
    forge_recipe: ForgeRecipe,
    shipyard_recipe: ShipyardRecipe,
    paused: bool,
    output_mode: ShipyardOutputMode,
    hp_override: Option<f32>,
    shield_override: Option<f32>,
) {
    let stats = factory_stats(kind);
    let hp = hp_override.unwrap_or(stats.hp).clamp(1.0, stats.hp);
    let shield = shield_override
        .unwrap_or(stats.shield)
        .clamp(0.0, stats.shield);

    commands.spawn((
        OutpostFactory {
            structure_id,
            parent_hub_id,
            kind,
            cycle_progress: 0.0,
            forge_recipe,
            shipyard_recipe,
            paused,
            output_mode,
        },
        Combatant {
            faction: Faction::Player,
            hit_radius: stats.hit_radius,
            is_targetable: true,
        },
        Position2D(pos),
        Transform::from_xyz(pos.x, pos.y, 6.0),
        Health {
            current: hp,
            max: stats.hp,
        },
        Shield {
            current: shield,
            max: stats.shield,
        },
        CombatDamageTimer::default(),
    ));
}

/// Restores all persisted structures and garrison units for `sector_id` from [`SectorRegistry`] into the live ECS world.
pub(super) fn restore_sector_outposts(
    commands: &mut Commands,
    sector_id: SectorId,
    registry: &SectorRegistry,
    fleet_state: &mut FleetCommandState,
) {
    if !sector_supports_outposts(sector_id) {
        return;
    }
    let Some(data) = registry.sectors.get(&sector_id) else {
        return;
    };
    let mut hub_positions: HashMap<u64, Vec2> = HashMap::new();
    for st in &data.structures {
        if st.hp <= 0.0 {
            continue;
        }
        let pos = to_bevy_vec2(st.position);
        match st.kind {
            StructureKind::MiningHub => {
                hub_positions.insert(st.structure_id, pos);
                spawn_mining_hub(
                    commands,
                    st.structure_id,
                    st.tier,
                    pos,
                    Some(st.hp),
                    Some(st.shield),
                );
            }
            StructureKind::Turret(turret_kind) => {
                spawn_outpost_turret(
                    commands,
                    st.structure_id,
                    turret_kind,
                    pos,
                    Some(st.hp),
                    Some(st.shield),
                );
            }
            StructureKind::Factory(factory_kind) => {
                spawn_outpost_factory(
                    commands,
                    st.structure_id,
                    st.parent_hub_id,
                    factory_kind,
                    pos,
                    st.forge_recipe,
                    st.shipyard_recipe,
                    st.paused,
                    st.output_mode,
                    Some(st.hp),
                    Some(st.shield),
                );
            }
        }
    }

    let mut restored_units = 0usize;
    let bounds = sector_definition(sector_id).world_bounds;
    let fallback_center = Vec2::new(
        (bounds.min_x + bounds.max_x) * 0.5,
        (bounds.min_y + bounds.max_y) * 0.5,
    );

    if !data.garrison_units.is_empty() {
        let total = data.garrison_units.len().clamp(1, MAX_SECTOR_FLEET_UNITS);
        for (idx, u) in data
            .garrison_units
            .iter()
            .take(MAX_SECTOR_FLEET_UNITS)
            .enumerate()
        {
            if u.hp <= 0.0 {
                continue;
            }
            let anchor = hub_positions
                .get(&u.hub_id)
                .copied()
                .unwrap_or(fallback_center);
            let angle = (idx as f32 / total as f32) * TAU;
            let radius = 190.0 + ((idx % 4) as f32) * 24.0;
            let raw_pos = calculate_garrison_patrol_position(from_bevy_vec2(anchor), angle, radius);
            let clamped = to_bevy_vec2(clamp_to_world_bounds(raw_pos, bounds));
            spawn_fleet_unit(
                commands,
                fleet_state,
                u.kind,
                clamped,
                angle,
                idx,
                FleetOrder::EscortFlagship,
                FleetAssignment::Garrison {
                    sector: sector_id,
                    hub_id: u.hub_id,
                },
                Some(u.hp),
                Some(u.shield),
            );
            restored_units += 1;
        }
    }

    if !data.sweep_units.is_empty() && restored_units < MAX_SECTOR_FLEET_UNITS {
        let remaining_cap = MAX_SECTOR_FLEET_UNITS.saturating_sub(restored_units);
        let staging_anchor = hub_positions
            .values()
            .next()
            .copied()
            .or_else(|| {
                sector_definition(sector_id)
                    .jump_gates
                    .first()
                    .map(|g| to_bevy_vec2(g.position))
            })
            .unwrap_or(fallback_center);
        let total = data.sweep_units.len().clamp(1, remaining_cap);
        for (idx, u) in data.sweep_units.iter().take(remaining_cap).enumerate() {
            if u.hp <= 0.0 {
                continue;
            }
            let angle = (idx as f32 / total as f32) * TAU;
            let radius = 160.0 + ((idx % 5) as f32) * 26.0;
            let raw_pos =
                calculate_garrison_patrol_position(from_bevy_vec2(staging_anchor), angle, radius);
            let clamped = to_bevy_vec2(clamp_to_world_bounds(raw_pos, bounds));
            spawn_fleet_unit(
                commands,
                fleet_state,
                u.kind,
                clamped,
                angle,
                idx,
                FleetOrder::EscortFlagship,
                FleetAssignment::SectorSweep { sector: sector_id },
                Some(u.hp),
                Some(u.shield),
            );
        }
    }
}

/// Snapshots all surviving live `MiningHub`s, open-sector `DefenseTurret`s, `OutpostFactory`s,
/// and `Garrison` [`FleetUnit`]s into `registry` for `sector_id` and stamps `last_sim_elapsed_secs`.
pub(super) fn snapshot_active_sector_outposts<'a>(
    sector_id: SectorId,
    registry: &mut SectorRegistry,
    hubs: impl IntoIterator<Item = (&'a MiningHub, &'a Position2D, &'a Health, &'a Shield)>,
    turrets: impl IntoIterator<Item = (&'a DefenseTurret, &'a Position2D, &'a Health, &'a Shield)>,
    factories: impl IntoIterator<Item = (&'a OutpostFactory, &'a Position2D, &'a Health, &'a Shield)>,
    fleet_units: impl IntoIterator<Item = (&'a FleetUnit, &'a Health, &'a Shield)>,
) {
    if !sector_supports_outposts(sector_id) {
        return;
    }

    let mut structures: Vec<SavedSectorStructure> = Vec::new();
    for (hub, pos, hp, sh) in hubs {
        if !is_destroyed(hp.current) && hub.structure_id > 0 {
            structures.push(SavedSectorStructure {
                structure_id: hub.structure_id,
                kind: StructureKind::MiningHub,
                position: from_bevy_vec2(pos.0),
                hp: hp.current.max(0.0),
                shield: sh.current.max(0.0),
                tier: hub.tier.clamp(1, MAX_MINING_HUB_TIER),
                parent_hub_id: 0,
                forge_recipe: ForgeRecipe::default(),
                shipyard_recipe: ShipyardRecipe::default(),
                paused: false,
                output_mode: ShipyardOutputMode::default(),
            });
        }
    }
    for (turret, pos, hp, sh) in turrets {
        if !is_destroyed(hp.current) && turret.structure_id > 0 {
            structures.push(SavedSectorStructure {
                structure_id: turret.structure_id,
                kind: StructureKind::Turret(turret.kind),
                position: from_bevy_vec2(pos.0),
                hp: hp.current.max(0.0),
                shield: sh.current.max(0.0),
                tier: 1,
                parent_hub_id: 0,
                forge_recipe: ForgeRecipe::default(),
                shipyard_recipe: ShipyardRecipe::default(),
                paused: false,
                output_mode: ShipyardOutputMode::default(),
            });
        }
    }
    for (factory, pos, hp, sh) in factories {
        if !is_destroyed(hp.current) && factory.structure_id > 0 {
            structures.push(SavedSectorStructure {
                structure_id: factory.structure_id,
                kind: StructureKind::Factory(factory.kind),
                position: from_bevy_vec2(pos.0),
                hp: hp.current.max(0.0),
                shield: sh.current.max(0.0),
                tier: 1,
                parent_hub_id: factory.parent_hub_id,
                forge_recipe: factory.forge_recipe,
                shipyard_recipe: factory.shipyard_recipe,
                paused: factory.paused,
                output_mode: factory.output_mode,
            });
        }
    }
    structures.sort_by_key(|s| s.structure_id);

    let mut garrison_items: Vec<(u64, SavedGarrisonUnit)> = Vec::new();
    let mut sweep_items: Vec<(u64, SavedFleetUnit)> = Vec::new();
    for (unit, hp, sh) in fleet_units {
        if is_destroyed(hp.current) {
            continue;
        }
        match unit.assignment {
            FleetAssignment::Garrison { hub_id, .. } => {
                garrison_items.push((
                    unit.id,
                    SavedGarrisonUnit {
                        kind: unit.kind,
                        hp: hp.current.max(0.0),
                        shield: sh.current.max(0.0),
                        hub_id,
                    },
                ));
            }
            FleetAssignment::SectorSweep { .. } => {
                sweep_items.push((
                    unit.id,
                    SavedFleetUnit {
                        kind: unit.kind,
                        hp: hp.current.max(0.0),
                        shield: sh.current.max(0.0),
                    },
                ));
            }
            FleetAssignment::FlagshipWing => {}
        }
    }
    garrison_items.sort_by_key(|(id, _)| *id);
    sweep_items.sort_by_key(|(id, _)| *id);
    let garrison_units: Vec<SavedGarrisonUnit> = garrison_items
        .into_iter()
        .take(MAX_SECTOR_FLEET_UNITS)
        .map(|(_, u)| u)
        .collect();
    let sweep_units: Vec<SavedFleetUnit> = sweep_items
        .into_iter()
        .take(MAX_SECTOR_FLEET_UNITS)
        .map(|(_, u)| u)
        .collect();

    let (sweep_order, reinforce_cooldown_secs, low_reserve_alert_cooldown) = registry
        .sectors
        .get(&sector_id)
        .map_or((Default::default(), 0.0, 0.0), |prev| {
            (
                prev.sweep_order,
                prev.reinforce_cooldown_secs,
                prev.low_reserve_alert_cooldown,
            )
        });

    registry.sectors.insert(
        sector_id,
        PersistentSectorData {
            structures,
            last_sim_elapsed_secs: registry.sim_elapsed_secs,
            garrison_units,
            sweep_order,
            sweep_units,
            reinforce_cooldown_secs,
            low_reserve_alert_cooldown,
        },
    );
}

/// Builds a complete, deterministically sorted `Vec<SavedSectorState>` combining live entities
/// in `active_sector` with persisted entries for all other sectors in `registry`.
#[must_use]
pub fn collect_sector_outposts_for_save<'a>(
    active_sector: SectorId,
    registry: &SectorRegistry,
    hubs: impl IntoIterator<Item = (&'a MiningHub, &'a Position2D, &'a Health, &'a Shield)>,
    turrets: impl IntoIterator<Item = (&'a DefenseTurret, &'a Position2D, &'a Health, &'a Shield)>,
    factories: impl IntoIterator<Item = (&'a OutpostFactory, &'a Position2D, &'a Health, &'a Shield)>,
    fleet_units: impl IntoIterator<Item = (&'a FleetUnit, &'a Health, &'a Shield)>,
) -> Vec<SavedSectorState> {
    let mut merged = registry.clone();
    snapshot_active_sector_outposts(
        active_sector,
        &mut merged,
        hubs,
        turrets,
        factories,
        fleet_units,
    );
    merged.to_saved_sector_states()
}

/// Advances [`SectorRegistry::sim_elapsed_secs`] in `FixedUpdate` (`SimSet::Input`).
pub fn tick_sector_registry_clock_system(
    time: Res<Time<Fixed>>,
    mut registry: ResMut<SectorRegistry>,
) {
    registry.sim_elapsed_secs += time.delta_secs();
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
    let supply_cap = calculate_global_supply_cap(total_hubs, 0);
    (total_ships, supply_cap)
}

fn saved_structure_max_pools(kind: StructureKind, tier: u8) -> (f32, f32) {
    match kind {
        StructureKind::MiningHub => {
            let s = mining_hub_tier_stats(tier);
            (s.max_hp, s.max_shield)
        }
        StructureKind::Turret(tk) => {
            let s = turret_stats(tk);
            (s.hp, s.shield)
        }
        StructureKind::Factory(fk) => {
            let s = factory_stats(fk);
            (s.hp, s.shield)
        }
    }
}

fn structure_repair_cost(kind: StructureKind, current_hp: f32, max_hp: f32) -> (u32, u32) {
    let stats = structure_stats(kind);
    calculate_structure_repair_cost(current_hp, max_hp, stats.credit_cost, stats.scrap_cost)
}

#[derive(SystemParam)]
pub struct OutpostCommandMessages<'w, 's> {
    place: MessageReader<'w, 's, PlaceOutpostStructureMessage>,
    sell: MessageReader<'w, 's, SellOutpostStructureMessage>,
    upgrade: MessageReader<'w, 's, UpgradeMiningHubMessage>,
    set_recipe: MessageReader<'w, 's, SetFactoryRecipeMessage>,
    set_paused: MessageReader<'w, 's, SetFactoryPausedMessage>,
    set_output_mode: MessageReader<'w, 's, SetShipyardOutputModeMessage>,
    set_global_pause: MessageReader<'w, 's, SetGlobalShipyardPauseMessage>,
    deploy_reserve: MessageReader<'w, 's, DeployFromReserveMessage>,
    recall_reserve: MessageReader<'w, 's, RecallToReserveMessage>,
    repair_structure: MessageReader<'w, 's, RepairStructureMessage>,
    repair_outpost: MessageReader<'w, 's, RepairOutpostAllMessage>,
    placed_writer: MessageWriter<'w, OutpostStructurePlacedMessage>,
    alert_writer: MessageWriter<'w, EmpireAlertMessage>,
}

/// Processes outpost construction, selling, upgrades, factory pause/routing, reserve deploy/recall, and paid repairs in `Update`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn process_outpost_commands_system(
    mut commands: Commands,
    active_sector: Res<ActiveSector>,
    mut progression: ResMut<PlayerProgression>,
    mut registry: ResMut<SectorRegistry>,
    mut reserve_state: ResMut<EmpireReserveState>,
    mut fleet_state: ResMut<FleetCommandState>,
    mut empire_cache: ResMut<EmpireOverviewCache>,
    mut msgs: OutpostCommandMessages,
    mut hubs_q: Query<
        (
            Entity,
            &mut MiningHub,
            &Position2D,
            &mut Health,
            &mut Shield,
        ),
        (
            Without<DefenseTurret>,
            Without<OutpostFactory>,
            Without<FleetUnit>,
        ),
    >,
    mut turrets_q: Query<
        (Entity, &DefenseTurret, &Position2D, &mut Health, &Shield),
        (
            Without<MiningHub>,
            Without<OutpostFactory>,
            Without<FleetUnit>,
        ),
    >,
    mut factories_q: Query<
        (
            Entity,
            &mut OutpostFactory,
            &Position2D,
            &mut Health,
            &Shield,
        ),
        (
            Without<MiningHub>,
            Without<DefenseTurret>,
            Without<FleetUnit>,
        ),
    >,
    fleet_q: Query<
        (Entity, &FleetUnit, &Health),
        (
            Without<MiningHub>,
            Without<DefenseTurret>,
            Without<OutpostFactory>,
        ),
    >,
    bots_q: Query<(Entity, &MiningBot)>,
) {
    let sector = active_sector.current;

    // 0a. Global Shipyard Pause Toggle (works from any sector)
    for msg in msgs.set_global_pause.read() {
        reserve_state.shipyards_globally_paused = msg.paused;
    }

    // 0b. Deploy from Empire Reserve Pool to an active or off-screen hub garrison
    let mut active_sector_fleet_count: usize = fleet_q
        .iter()
        .filter(|(_, _, hp)| !is_destroyed(hp.current))
        .count();
    for msg in msgs.deploy_reserve.read() {
        if !sector_supports_outposts(msg.sector)
            || (msg.vanguards == 0 && msg.aegis_drones == 0 && msg.frigates == 0)
        {
            continue;
        }
        if msg.sector == sector {
            let Some(hub_pos) = hubs_q
                .iter()
                .find(|(_, h, _, hp, _)| h.structure_id == msg.hub_id && !is_destroyed(hp.current))
                .map(|(_, _, p, _, _)| p.0)
            else {
                continue;
            };
            let headroom = MAX_SECTOR_FLEET_UNITS.saturating_sub(active_sector_fleet_count);
            if headroom == 0 {
                continue;
            }
            let (v, a, f) = reserve_state.pool.take_mixed(
                msg.vanguards,
                msg.aegis_drones,
                msg.frigates,
                headroom,
            );
            let total_deploy = (v as usize) + (a as usize) + (f as usize);
            if total_deploy == 0 {
                continue;
            }
            let bounds = sector_definition(sector).world_bounds;
            let mut spawn_idx = 0usize;
            for (kind, count) in [
                (FleetUnitKind::VanguardInterceptor, v),
                (FleetUnitKind::AegisSupportDrone, a),
                (FleetUnitKind::SiegeFrigate, f),
            ] {
                for _ in 0..count {
                    let angle = (spawn_idx as f32 / total_deploy.max(1) as f32) * TAU;
                    let radius = 185.0 + ((spawn_idx % 4) as f32) * 24.0;
                    let raw_pos =
                        calculate_garrison_patrol_position(from_bevy_vec2(hub_pos), angle, radius);
                    let clamped = to_bevy_vec2(clamp_to_world_bounds(raw_pos, bounds));
                    spawn_fleet_unit(
                        &mut commands,
                        &mut fleet_state,
                        kind,
                        clamped,
                        angle,
                        active_sector_fleet_count,
                        FleetOrder::EscortFlagship,
                        FleetAssignment::Garrison {
                            sector,
                            hub_id: msg.hub_id,
                        },
                        None,
                        None,
                    );
                    active_sector_fleet_count += 1;
                    spawn_idx += 1;
                }
            }
        } else if let Some(entry) = registry.sectors.get_mut(&msg.sector) {
            let hub_exists = entry.structures.iter().any(|s| {
                s.kind == StructureKind::MiningHub && s.structure_id == msg.hub_id && s.hp > 0.0
            });
            if !hub_exists {
                continue;
            }
            let headroom = MAX_SECTOR_FLEET_UNITS.saturating_sub(entry.garrison_units.len());
            if headroom == 0 {
                continue;
            }
            let (v, a, f) = reserve_state.pool.take_mixed(
                msg.vanguards,
                msg.aegis_drones,
                msg.frigates,
                headroom,
            );
            for (kind, count) in [
                (FleetUnitKind::VanguardInterceptor, v),
                (FleetUnitKind::AegisSupportDrone, a),
                (FleetUnitKind::SiegeFrigate, f),
            ] {
                let ustats = fleet_unit_stats(kind);
                for _ in 0..count {
                    entry.garrison_units.push(SavedGarrisonUnit {
                        kind,
                        hp: ustats.hp,
                        shield: ustats.shield,
                        hub_id: msg.hub_id,
                    });
                }
            }
        }
    }

    // 0c. Recall Garrison units back into Empire Reserve Pool
    let mut recalled_entities: Vec<Entity> = Vec::new();
    for msg in msgs.recall_reserve.read() {
        if !sector_supports_outposts(msg.sector) {
            continue;
        }
        if msg.sector == sector {
            for (entity, unit, hp) in &fleet_q {
                if is_destroyed(hp.current) || recalled_entities.contains(&entity) {
                    continue;
                }
                let FleetAssignment::Garrison {
                    sector: u_sec,
                    hub_id: u_hub,
                } = unit.assignment
                else {
                    continue;
                };
                if u_sec != msg.sector {
                    continue;
                }
                if let Some(target_hub) = msg.hub_id
                    && u_hub != target_hub
                {
                    continue;
                }
                let matched = if let Some(ref ids) = msg.unit_ids {
                    ids.contains(&unit.id)
                } else {
                    msg.recall_all_garrison
                };
                if matched {
                    reserve_state.pool.add(unit.kind, 1);
                    commands.entity(entity).despawn();
                    recalled_entities.push(entity);
                }
            }
        } else if msg.recall_all_garrison
            && let Some(entry) = registry.sectors.get_mut(&msg.sector)
        {
            let mut kept = Vec::with_capacity(entry.garrison_units.len());
            for u in entry.garrison_units.drain(..) {
                if u.hp > 0.0 && msg.hub_id.is_none_or(|target_hub| u.hub_id == target_hub) {
                    reserve_state.pool.add(u.kind, 1);
                } else {
                    kept.push(u);
                }
            }
            entry.garrison_units = kept;
        }
    }

    // 0d. Individual Factory Pause / Output Mode toggles
    for msg in msgs.set_paused.read() {
        if msg.structure_id == 0 {
            continue;
        }
        for (_, mut factory, _, hp, _) in &mut factories_q {
            if factory.structure_id == msg.structure_id && !is_destroyed(hp.current) {
                factory.paused = msg.paused;
                break;
            }
        }
        for data in registry.sectors.values_mut() {
            if let Some(saved) = data
                .structures
                .iter_mut()
                .find(|s| s.structure_id == msg.structure_id)
            {
                saved.paused = msg.paused;
                break;
            }
        }
    }

    for msg in msgs.set_output_mode.read() {
        if msg.structure_id == 0 {
            continue;
        }
        for (_, mut factory, _, hp, _) in &mut factories_q {
            if factory.structure_id == msg.structure_id
                && factory.kind == FactoryKind::FleetShipyard
                && !is_destroyed(hp.current)
            {
                factory.output_mode = msg.output_mode;
                break;
            }
        }
        for data in registry.sectors.values_mut() {
            if let Some(saved) = data.structures.iter_mut().find(|s| {
                s.structure_id == msg.structure_id
                    && s.kind == StructureKind::Factory(FactoryKind::FleetShipyard)
            }) {
                saved.output_mode = msg.output_mode;
                break;
            }
        }
    }

    // 0e. Repair entire Outpost (Hub + linked factories + nearby turrets) in any active or off-screen sector
    for msg in msgs.repair_outpost.read() {
        if msg.hub_id == 0 || !sector_supports_outposts(msg.sector) {
            continue;
        }
        let (paid_credits, paid_scrap) = if msg.sector == sector {
            let live_hub_count = hubs_q
                .iter()
                .filter(|(_, _, _, hp, _)| !is_destroyed(hp.current))
                .count();
            let Some(hub_pos) = hubs_q
                .iter()
                .find(|(_, h, _, hp, _)| h.structure_id == msg.hub_id && !is_destroyed(hp.current))
                .map(|(_, _, p, _, _)| p.0)
            else {
                continue;
            };

            let mut total_credits = 0u32;
            let mut total_scrap = 0u32;

            for (_, h, _, hp, _) in &hubs_q {
                if h.structure_id == msg.hub_id && !is_destroyed(hp.current) {
                    let (c, s) =
                        structure_repair_cost(StructureKind::MiningHub, hp.current, hp.max);
                    total_credits = total_credits.saturating_add(c);
                    total_scrap = total_scrap.saturating_add(s);
                }
            }
            for (_, f, _, hp, _) in &factories_q {
                if !is_destroyed(hp.current)
                    && (f.parent_hub_id == msg.hub_id
                        || (f.parent_hub_id == 0 && live_hub_count == 1))
                {
                    let (c, s) =
                        structure_repair_cost(StructureKind::Factory(f.kind), hp.current, hp.max);
                    total_credits = total_credits.saturating_add(c);
                    total_scrap = total_scrap.saturating_add(s);
                }
            }
            for (_, t, pos, hp, _) in &turrets_q {
                if t.structure_id > 0
                    && !is_destroyed(hp.current)
                    && pos.0.distance(hub_pos) <= MINING_HUB_TURRET_PERIMETER_RADIUS
                {
                    let (c, s) =
                        structure_repair_cost(StructureKind::Turret(t.kind), hp.current, hp.max);
                    total_credits = total_credits.saturating_add(c);
                    total_scrap = total_scrap.saturating_add(s);
                }
            }

            if (total_credits == 0 && total_scrap == 0)
                || progression.credits < total_credits
                || progression.scrap < total_scrap
            {
                continue;
            }

            progression.credits -= total_credits;
            progression.scrap -= total_scrap;

            let mut repaired_ids: Vec<u64> = Vec::new();
            for (_, h, _, mut hp, _) in &mut hubs_q {
                if h.structure_id == msg.hub_id && !is_destroyed(hp.current) {
                    hp.current = hp.max;
                    repaired_ids.push(h.structure_id);
                }
            }
            for (_, f, _, mut hp, _) in &mut factories_q {
                if !is_destroyed(hp.current)
                    && (f.parent_hub_id == msg.hub_id
                        || (f.parent_hub_id == 0 && live_hub_count == 1))
                {
                    hp.current = hp.max;
                    repaired_ids.push(f.structure_id);
                }
            }
            for (_, t, pos, mut hp, _) in &mut turrets_q {
                if t.structure_id > 0
                    && !is_destroyed(hp.current)
                    && pos.0.distance(hub_pos) <= MINING_HUB_TURRET_PERIMETER_RADIUS
                {
                    hp.current = hp.max;
                    repaired_ids.push(t.structure_id);
                }
            }

            if let Some(entry) = registry.sectors.get_mut(&sector) {
                for saved in &mut entry.structures {
                    if repaired_ids.contains(&saved.structure_id) {
                        let (max_hp, _) = saved_structure_max_pools(saved.kind, saved.tier);
                        saved.hp = max_hp;
                    }
                }
            }
            (total_credits, total_scrap)
        } else {
            let Some(entry) = registry.sectors.get_mut(&msg.sector) else {
                continue;
            };
            let live_hub_count = entry
                .structures
                .iter()
                .filter(|s| s.kind == StructureKind::MiningHub && s.hp > 0.0)
                .count();
            let Some(hub_pos) = entry
                .structures
                .iter()
                .find(|s| {
                    s.kind == StructureKind::MiningHub && s.structure_id == msg.hub_id && s.hp > 0.0
                })
                .map(|s| s.position)
            else {
                continue;
            };

            let mut total_credits = 0u32;
            let mut total_scrap = 0u32;
            let mut target_indices: Vec<usize> = Vec::new();
            for (idx, st) in entry.structures.iter().enumerate() {
                if st.hp <= 0.0 {
                    continue;
                }
                let belongs = match st.kind {
                    StructureKind::MiningHub => st.structure_id == msg.hub_id,
                    StructureKind::Factory(_) => {
                        st.parent_hub_id == msg.hub_id
                            || (st.parent_hub_id == 0 && live_hub_count == 1)
                    }
                    StructureKind::Turret(_) => {
                        domain::math::distance(st.position, hub_pos)
                            <= MINING_HUB_TURRET_PERIMETER_RADIUS
                    }
                };
                if belongs {
                    let (max_hp, _) = saved_structure_max_pools(st.kind, st.tier);
                    let (c, s) = structure_repair_cost(st.kind, st.hp, max_hp);
                    total_credits = total_credits.saturating_add(c);
                    total_scrap = total_scrap.saturating_add(s);
                    target_indices.push(idx);
                }
            }

            if (total_credits == 0 && total_scrap == 0)
                || progression.credits < total_credits
                || progression.scrap < total_scrap
            {
                continue;
            }

            progression.credits -= total_credits;
            progression.scrap -= total_scrap;
            for idx in target_indices {
                let st = &mut entry.structures[idx];
                let (max_hp, _) = saved_structure_max_pools(st.kind, st.tier);
                st.hp = max_hp;
            }
            (total_credits, total_scrap)
        };

        if let Some(outpost) = empire_cache
            .outposts
            .iter_mut()
            .find(|o| o.sector == msg.sector && o.hub_id == msg.hub_id)
        {
            outpost.hp = outpost.max_hp;
            outpost.lowest_structure_hp_ratio = 1.0;
            outpost.repair_credits = 0;
            outpost.repair_scrap = 0;
        }
        empire_cache.refresh_timer = 0.0;

        let def = sector_definition(msg.sector);
        msgs.alert_writer.write(EmpireAlertMessage {
            severity: AlertSeverity::Logistics,
            sector: msg.sector,
            hub_id: Some(msg.hub_id),
            title: "OUTPOST REPAIRED".to_string(),
            detail: format!(
                "{} Hub #{} structures restored (-{paid_credits} C, -{paid_scrap} Scrap)",
                def.name, msg.hub_id
            ),
        });
    }

    if !sector_supports_outposts(sector) {
        msgs.place.clear();
        msgs.sell.clear();
        msgs.upgrade.clear();
        msgs.set_recipe.clear();
        msgs.repair_structure.clear();
        return;
    }

    // 1. Sell / Dismantle open-sector structures (70% Credits, Scrap & Ore refund)
    let mut sold_ids: Vec<u64> = Vec::new();
    for msg in msgs.sell.read() {
        if msg.structure_id == 0 || sold_ids.contains(&msg.structure_id) {
            continue;
        }
        let mut sold_kind: Option<(Entity, StructureKind)> = None;
        for (entity, hub, _, hp, _) in &hubs_q {
            if hub.structure_id == msg.structure_id && !is_destroyed(hp.current) {
                sold_kind = Some((entity, StructureKind::MiningHub));
                break;
            }
        }
        if sold_kind.is_none() {
            for (entity, turret, _, hp, _) in &turrets_q {
                if turret.structure_id == msg.structure_id && !is_destroyed(hp.current) {
                    sold_kind = Some((entity, StructureKind::Turret(turret.kind)));
                    break;
                }
            }
        }
        if sold_kind.is_none() {
            for (entity, factory, _, hp, _) in &factories_q {
                if factory.structure_id == msg.structure_id && !is_destroyed(hp.current) {
                    sold_kind = Some((entity, StructureKind::Factory(factory.kind)));
                    break;
                }
            }
        }
        if let Some((entity, kind)) = sold_kind {
            let (c_ref, s_ref, o_ref) = structure_sell_refund_full(kind);
            progression.credits = progression.credits.saturating_add(c_ref);
            progression.scrap = progression.scrap.saturating_add(s_ref);
            progression.ore = progression.ore.saturating_add(o_ref);
            commands.entity(entity).despawn();
            if kind == StructureKind::MiningHub {
                for (bot_e, bot) in &bots_q {
                    if bot.hub_structure_id == msg.structure_id {
                        commands.entity(bot_e).despawn();
                    }
                }
            }
            registry.remove_structure(sector, msg.structure_id);
            sold_ids.push(msg.structure_id);
        }
    }

    // 2. Switch Factory Recipes (MunitionsForge / FleetShipyard)
    for msg in msgs.set_recipe.read() {
        if msg.structure_id == 0 || sold_ids.contains(&msg.structure_id) {
            continue;
        }
        for (_, mut factory, _, hp, _) in &mut factories_q {
            if factory.structure_id != msg.structure_id || is_destroyed(hp.current) {
                continue;
            }
            if let Some(forge_rec) = msg.forge_recipe
                && factory.kind == FactoryKind::MunitionsForge
            {
                factory.forge_recipe = forge_rec;
                factory.cycle_progress = 0.0;
            }
            if let Some(ship_rec) = msg.shipyard_recipe
                && factory.kind == FactoryKind::FleetShipyard
            {
                factory.shipyard_recipe = ship_rec;
                factory.cycle_progress = 0.0;
            }
            if let Some(entry) = registry.sectors.get_mut(&sector)
                && let Some(saved) = entry
                    .structures
                    .iter_mut()
                    .find(|s| s.structure_id == factory.structure_id)
            {
                saved.forge_recipe = factory.forge_recipe;
                saved.shipyard_recipe = factory.shipyard_recipe;
            }
            break;
        }
    }

    // 3. Upgrade Mining Hubs (Tier 1 -> 2 -> 3)
    for msg in msgs.upgrade.read() {
        if msg.structure_id == 0 || sold_ids.contains(&msg.structure_id) {
            continue;
        }
        for (_, mut hub, pos, mut hp, mut sh) in &mut hubs_q {
            if hub.structure_id != msg.structure_id || is_destroyed(hp.current) {
                continue;
            }
            if hub.tier >= MAX_MINING_HUB_TIER {
                break;
            }
            let next_tier = hub.tier + 1;
            let Some(cost) = mining_hub_upgrade_cost(next_tier) else {
                break;
            };
            if progression.credits < cost.credits
                || progression.scrap < cost.scrap
                || progression.ore < cost.ore
            {
                break;
            }

            progression.credits -= cost.credits;
            progression.scrap -= cost.scrap;
            progression.ore -= cost.ore;

            let old_stats = mining_hub_tier_stats(hub.tier);
            let new_stats = mining_hub_tier_stats(next_tier);
            hub.tier = next_tier;

            let hp_gain = (new_stats.max_hp - old_stats.max_hp).max(0.0);
            let sh_gain = (new_stats.max_shield - old_stats.max_shield).max(0.0);
            hp.max = new_stats.max_hp;
            hp.current = (hp.current + hp_gain).min(hp.max);
            sh.max = new_stats.max_shield;
            sh.current = (sh.current + sh_gain).min(sh.max);

            let existing_bot_count = bots_q
                .iter()
                .filter(|(_, b)| b.hub_structure_id == hub.structure_id)
                .count();
            for slot in existing_bot_count..new_stats.bot_cap {
                spawn_mining_bot(&mut commands, hub.structure_id, pos.0, slot);
            }

            if let Some(entry) = registry.sectors.get_mut(&sector)
                && let Some(saved) = entry
                    .structures
                    .iter_mut()
                    .find(|s| s.structure_id == hub.structure_id)
            {
                saved.tier = next_tier;
                saved.hp = hp.current;
                saved.shield = sh.current;
            }
            break;
        }
    }

    // 3b. Repair individual active-sector structure (MiningHub, OutpostFactory, or DefenseTurret)
    for msg in msgs.repair_structure.read() {
        if msg.structure_id == 0 || sold_ids.contains(&msg.structure_id) {
            continue;
        }
        let mut repaired_info: Option<(StructureKind, Option<u64>, u32, u32, f32)> = None;

        for (_, hub, _, mut hp, _) in &mut hubs_q {
            if hub.structure_id == msg.structure_id && !is_destroyed(hp.current) {
                let (c, s) = structure_repair_cost(StructureKind::MiningHub, hp.current, hp.max);
                if (c > 0 || s > 0) && progression.credits >= c && progression.scrap >= s {
                    progression.credits -= c;
                    progression.scrap -= s;
                    hp.current = hp.max;
                    repaired_info = Some((
                        StructureKind::MiningHub,
                        Some(hub.structure_id),
                        c,
                        s,
                        hp.max,
                    ));
                }
                break;
            }
        }

        if repaired_info.is_none() {
            for (_, factory, _, mut hp, _) in &mut factories_q {
                if factory.structure_id == msg.structure_id && !is_destroyed(hp.current) {
                    let kind = StructureKind::Factory(factory.kind);
                    let (c, s) = structure_repair_cost(kind, hp.current, hp.max);
                    if (c > 0 || s > 0) && progression.credits >= c && progression.scrap >= s {
                        progression.credits -= c;
                        progression.scrap -= s;
                        hp.current = hp.max;
                        let hub_id = (factory.parent_hub_id > 0).then_some(factory.parent_hub_id);
                        repaired_info = Some((kind, hub_id, c, s, hp.max));
                    }
                    break;
                }
            }
        }

        if repaired_info.is_none() {
            for (_, turret, _, mut hp, _) in &mut turrets_q {
                if turret.structure_id == msg.structure_id && !is_destroyed(hp.current) {
                    let kind = StructureKind::Turret(turret.kind);
                    let (c, s) = structure_repair_cost(kind, hp.current, hp.max);
                    if (c > 0 || s > 0) && progression.credits >= c && progression.scrap >= s {
                        progression.credits -= c;
                        progression.scrap -= s;
                        hp.current = hp.max;
                        repaired_info = Some((kind, None, c, s, hp.max));
                    }
                    break;
                }
            }
        }

        if let Some((kind, hub_id, credits, scrap, max_hp)) = repaired_info {
            if let Some(entry) = registry.sectors.get_mut(&sector)
                && let Some(saved) = entry
                    .structures
                    .iter_mut()
                    .find(|s| s.structure_id == msg.structure_id)
            {
                saved.hp = max_hp;
            }
            if kind == StructureKind::MiningHub
                && let Some(outpost) = empire_cache
                    .outposts
                    .iter_mut()
                    .find(|o| o.sector == sector && o.hub_id == msg.structure_id)
            {
                outpost.hp = outpost.max_hp;
            }
            empire_cache.refresh_timer = 0.0;
            let stats = structure_stats(kind);
            msgs.alert_writer.write(EmpireAlertMessage {
                severity: AlertSeverity::Logistics,
                sector,
                hub_id,
                title: "STRUCTURE REPAIRED".to_string(),
                detail: format!(
                    "{} repaired (-{credits} C, -{scrap} Scrap)",
                    stats.display_name
                ),
            });
        }
    }

    // 4. Place new Mining Hubs, Turrets, and Modular Factories
    let asteroids = sector_asteroid_nodes(sector);
    let mut existing_hub_records: Vec<(u64, Position)> = hubs_q
        .iter()
        .filter(|(_, hub, _, hp, _)| {
            !is_destroyed(hp.current) && !sold_ids.contains(&hub.structure_id)
        })
        .map(|(_, hub, p, _, _)| (hub.structure_id, from_bevy_vec2(p.0)))
        .collect();
    let mut existing_other: Vec<Position> = turrets_q
        .iter()
        .filter(|(_, t, _, hp, _)| !is_destroyed(hp.current) && !sold_ids.contains(&t.structure_id))
        .map(|(_, _, p, _, _)| from_bevy_vec2(p.0))
        .chain(
            factories_q
                .iter()
                .filter(|(_, f, _, hp, _)| {
                    !is_destroyed(hp.current) && !sold_ids.contains(&f.structure_id)
                })
                .map(|(_, _, p, _, _)| from_bevy_vec2(p.0)),
        )
        .collect();

    for msg in msgs.place.read() {
        let stats = structure_stats(msg.kind);
        if progression.credits < stats.credit_cost
            || progression.scrap < stats.scrap_cost
            || progression.ore < stats.ore_cost
        {
            continue;
        }
        let candidate = from_bevy_vec2(msg.position);
        let hub_positions: Vec<Position> = existing_hub_records.iter().map(|(_, p)| *p).collect();
        if can_place_outpost_structure(
            sector,
            msg.kind,
            candidate,
            &hub_positions,
            &existing_other,
            &asteroids,
        )
        .is_err()
        {
            continue;
        }

        progression.credits -= stats.credit_cost;
        progression.scrap -= stats.scrap_cost;
        progression.ore -= stats.ore_cost;
        let structure_id = registry.allocate_structure_id();
        let mut parent_hub_id = 0u64;

        match msg.kind {
            StructureKind::MiningHub => {
                existing_hub_records.push((structure_id, candidate));
                spawn_mining_hub(&mut commands, structure_id, 1, msg.position, None, None);
            }
            StructureKind::Turret(turret_kind) => {
                existing_other.push(candidate);
                spawn_outpost_turret(
                    &mut commands,
                    structure_id,
                    turret_kind,
                    msg.position,
                    None,
                    None,
                );
            }
            StructureKind::Factory(factory_kind) => {
                parent_hub_id = existing_hub_records
                    .iter()
                    .min_by(|(_, a), (_, b)| {
                        let da = to_bevy_vec2(*a).distance_squared(msg.position);
                        let db = to_bevy_vec2(*b).distance_squared(msg.position);
                        da.total_cmp(&db)
                    })
                    .map_or(0, |(id, _)| *id);
                existing_other.push(candidate);
                spawn_outpost_factory(
                    &mut commands,
                    structure_id,
                    parent_hub_id,
                    factory_kind,
                    msg.position,
                    ForgeRecipe::default(),
                    ShipyardRecipe::default(),
                    false,
                    ShipyardOutputMode::default(),
                    None,
                    None,
                );
            }
        }

        let elapsed = registry.sim_elapsed_secs;
        let entry = registry.sectors.entry(sector).or_default();
        entry.last_sim_elapsed_secs = elapsed;
        entry.structures.push(SavedSectorStructure {
            structure_id,
            kind: msg.kind,
            position: candidate,
            hp: stats.hp,
            shield: stats.shield,
            tier: 1,
            parent_hub_id,
            forge_recipe: ForgeRecipe::default(),
            shipyard_recipe: ShipyardRecipe::default(),
            paused: false,
            output_mode: ShipyardOutputMode::default(),
        });

        msgs.placed_writer.write(OutpostStructurePlacedMessage {
            kind: msg.kind,
            position: msg.position,
        });
    }
}

struct AsteroidSnapshot {
    node_id: u32,
    pos: Vec2,
    radius: f32,
    grade: AsteroidGrade,
}

struct HubSnapshot {
    pos: Vec2,
    tier: u8,
    tether_radius: f32,
}

/// Steps autonomous [`MiningBot`] harvesting loops and parent [`MiningHub`] bot rebuild timers
/// in `SimSet::Ai`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn mining_hub_and_bots_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut progression: ResMut<PlayerProgression>,
    mut ore_msgs: MessageWriter<OreDepositedMessage>,
    asteroids_q: Query<(&AsteroidNode, &Position2D), (Without<MiningBot>, Without<MiningHub>)>,
    mut hubs_q: Query<
        (&mut MiningHub, &Position2D, &Health),
        (Without<MiningBot>, Without<AsteroidNode>),
    >,
    mut bots_q: Query<
        (Entity, &mut MiningBot, &mut Position2D, &Health),
        (Without<MiningHub>, Without<AsteroidNode>),
    >,
) {
    let dt = time.delta_secs();
    let bot_step = MINING_BOT_SPEED_PER_60HZ * 60.0 * dt;

    let asteroids: Vec<AsteroidSnapshot> = asteroids_q
        .iter()
        .map(|(node, pos)| AsteroidSnapshot {
            node_id: node.node_id,
            pos: pos.0,
            radius: node.radius,
            grade: node.grade,
        })
        .collect();

    let mut live_hubs: HashMap<u64, HubSnapshot> = HashMap::new();
    for (hub, pos, hp) in &hubs_q {
        if !is_destroyed(hp.current) {
            live_hubs.insert(
                hub.structure_id,
                HubSnapshot {
                    pos: pos.0,
                    tier: hub.tier,
                    tether_radius: hub.tether_radius,
                },
            );
        }
    }

    let mut bot_counts: HashMap<u64, usize> = HashMap::new();
    for (bot_entity, mut bot, mut pos, hp) in &mut bots_q {
        if is_destroyed(hp.current) {
            continue;
        }
        let Some(hub) = live_hubs.get(&bot.hub_structure_id) else {
            commands.entity(bot_entity).despawn();
            continue;
        };
        let slot_in_hub = {
            let count = bot_counts.entry(bot.hub_structure_id).or_insert(0);
            let idx = *count;
            *count += 1;
            idx
        };

        let in_range: Vec<&AsteroidSnapshot> = asteroids
            .iter()
            .filter(|a| a.pos.distance(hub.pos) <= hub.tether_radius)
            .collect();

        match bot.state {
            MiningBotState::MovingToAsteroid => {
                if in_range.is_empty() {
                    continue;
                }
                let target_asteroid = bot
                    .target_asteroid_id
                    .and_then(|id| in_range.iter().copied().find(|a| a.node_id == id))
                    .unwrap_or_else(|| {
                        let pick = in_range[slot_in_hub % in_range.len()];
                        bot.target_asteroid_id = Some(pick.node_id);
                        pick
                    });

                let from_asteroid = (hub.pos - target_asteroid.pos).normalize_or(Vec2::X);
                let fan_angle = ((slot_in_hub as f32) - 1.0) * 0.28;
                let (sin_f, cos_f) = fan_angle.sin_cos();
                let rim_dir = Vec2::new(
                    from_asteroid.x * cos_f - from_asteroid.y * sin_f,
                    from_asteroid.x * sin_f + from_asteroid.y * cos_f,
                );
                let rim_pos = target_asteroid.pos
                    + rim_dir * (target_asteroid.radius + MINING_BOT_ASTEROID_RIM_PADDING);
                bot.target_pos = target_asteroid.pos;

                let to_rim = rim_pos - pos.0;
                let dist = to_rim.length();
                if dist <= BOT_ARRIVAL_THRESHOLD_PX || dist <= bot_step {
                    pos.0 = rim_pos;
                    let face = target_asteroid.pos - pos.0;
                    bot.heading = face.y.atan2(face.x);
                    bot.mine_timer = mining_duration_secs(hub.tier);
                    bot.state = MiningBotState::Mining;
                } else {
                    let dir = to_rim / dist;
                    pos.0 += dir * bot_step;
                    bot.heading = dir.y.atan2(dir.x);
                }
            }
            MiningBotState::Mining => {
                let target_asteroid = bot
                    .target_asteroid_id
                    .and_then(|id| in_range.iter().copied().find(|a| a.node_id == id));
                let Some(asteroid) = target_asteroid else {
                    bot.target_asteroid_id = None;
                    bot.state = MiningBotState::MovingToAsteroid;
                    continue;
                };

                let face = asteroid.pos - pos.0;
                bot.heading = face.y.atan2(face.x);
                bot.target_pos = asteroid.pos;
                bot.mine_timer -= dt;
                if bot.mine_timer <= 0.0 {
                    bot.cargo_ore = mining_trip_ore_yield(hub.tier, asteroid.grade);
                    bot.mine_timer = 0.0;
                    bot.state = MiningBotState::ReturningToHub;
                }
            }
            MiningBotState::ReturningToHub => {
                let to_hub = hub.pos - pos.0;
                let dist = to_hub.length();
                if dist <= MINING_BOT_DEPOSIT_RADIUS {
                    if bot.cargo_ore > 0 {
                        let deposited = bot.cargo_ore;
                        progression.ore = progression.ore.saturating_add(deposited);
                        ore_msgs.write(OreDepositedMessage {
                            hub_pos: hub.pos,
                            amount: deposited,
                            from_offscreen: false,
                        });
                        bot.cargo_ore = 0;
                    }
                    if !in_range.is_empty() {
                        let next_idx = bot
                            .target_asteroid_id
                            .and_then(|id| in_range.iter().position(|a| a.node_id == id))
                            .map_or(slot_in_hub % in_range.len(), |idx| {
                                (idx + 1) % in_range.len()
                            });
                        bot.target_asteroid_id = Some(in_range[next_idx].node_id);
                    }
                    bot.state = MiningBotState::MovingToAsteroid;
                } else {
                    let dir = to_hub / dist;
                    pos.0 += dir * bot_step;
                    bot.heading = dir.y.atan2(dir.x);
                }
            }
        }
    }

    for (mut hub, pos, hp) in &mut hubs_q {
        if is_destroyed(hp.current) {
            continue;
        }
        let cap = hub_bot_cap(hub.tier);
        let live_count = bot_counts.get(&hub.structure_id).copied().unwrap_or(0);
        if live_count < cap {
            hub.bot_rebuild_timer -= dt;
            if hub.bot_rebuild_timer <= 0.0 {
                spawn_mining_bot(&mut commands, hub.structure_id, pos.0, live_count);
                hub.bot_rebuild_timer = MINING_BOT_REBUILD_DELAY_SECS;
            }
        } else {
            hub.bot_rebuild_timer = MINING_BOT_REBUILD_DELAY_SECS;
        }
    }
}

fn apply_forge_recipe_output(ammo: &mut AmmoStock, recipe: ForgeRecipe) -> String {
    let amount = recipe.output_amount();
    match recipe {
        ForgeRecipe::CryoX2 => {
            ammo.add(LaserAmmoType::Cryo, amount);
            format!("+{amount} CRYO")
        }
        ForgeRecipe::AcidX3 => {
            ammo.add(LaserAmmoType::Acid, amount);
            format!("+{amount} ACID")
        }
        ForgeRecipe::ArcX4 => {
            ammo.add(LaserAmmoType::Arc, amount);
            format!("+{amount} ARC")
        }
        ForgeRecipe::SabX5 => {
            ammo.add(LaserAmmoType::Sab, amount);
            format!("+{amount} SAB")
        }
        ForgeRecipe::HomingRockets => {
            ammo.add_rockets(amount);
            format!("+{amount} ROCKETS")
        }
    }
}

/// Steps all active-sector [`OutpostFactory`] production cycles (`ScrapSmelter`, `MunitionsForge`,
/// `FleetShipyard`) in `SimSet::Ai`, pausing cleanly without wasting Ore when paused, at global
/// supply cap, or when output is full.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn outpost_factory_production_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    registry: Res<SectorRegistry>,
    transit_registry: Res<FleetTransitRegistry>,
    mut reserve_state: ResMut<EmpireReserveState>,
    mut progression: ResMut<PlayerProgression>,
    mut ammo: ResMut<AmmoStock>,
    mut fleet_state: ResMut<FleetCommandState>,
    mut cycle_msgs: MessageWriter<FactoryCycleCompletedMessage>,
    hubs_q: Query<(&MiningHub, &Health), Without<OutpostFactory>>,
    fleet_q: Query<(&FleetUnit, &Health), (Without<MiningHub>, Without<OutpostFactory>)>,
    mut factories_q: Query<(&mut OutpostFactory, &Position2D, &Health), Without<MiningHub>>,
) {
    let dt = time.delta_secs();
    let mut sector_fleet_count: usize = fleet_q
        .iter()
        .filter(|(_, hp)| !is_destroyed(hp.current))
        .count();

    let live_hub_ids: Vec<u64> = hubs_q
        .iter()
        .filter(|(_, hp)| !is_destroyed(hp.current))
        .map(|(h, _)| h.structure_id)
        .collect();

    let (mut total_empire_ships, global_supply_cap) = count_total_empire_supply_and_cap(
        active_sector.current,
        sector_fleet_count,
        live_hub_ids.len(),
        &registry,
        &transit_registry,
        &reserve_state,
    );

    for (mut factory, pos, hp) in &mut factories_q {
        if is_destroyed(hp.current) {
            continue;
        }
        // Respect individual factory pause and global shipyard pause (preserves cycle_progress & Ore)
        if factory.paused
            || (factory.kind == FactoryKind::FleetShipyard
                && reserve_state.shipyards_globally_paused)
        {
            continue;
        }
        // Factory requires its parent MiningHub (or any live hub if legacy id == 0) to power it
        let has_power = if factory.parent_hub_id > 0 {
            live_hub_ids.contains(&factory.parent_hub_id)
        } else {
            !live_hub_ids.is_empty()
        };
        if !has_power {
            continue;
        }

        let fstats = factory_stats(factory.kind);
        let (ore_cost, cycle_secs, has_capacity) = match factory.kind {
            FactoryKind::ScrapSmelter => (fstats.ore_per_cycle, fstats.cycle_secs, true),
            FactoryKind::MunitionsForge => (
                fstats.ore_per_cycle,
                fstats.cycle_secs,
                !ammo.is_pack_full(factory.forge_recipe.ammo_pack_kind()),
            ),
            FactoryKind::FleetShipyard => {
                let under_global_cap = total_empire_ships < global_supply_cap;
                let mode_has_space = match factory.output_mode {
                    ShipyardOutputMode::Reserve => true,
                    ShipyardOutputMode::LocalGarrison => {
                        sector_fleet_count < MAX_SECTOR_FLEET_UNITS
                    }
                };
                (
                    factory.shipyard_recipe.ore_cost(),
                    factory.shipyard_recipe.cycle_secs(),
                    under_global_cap && mode_has_space,
                )
            }
        };

        if !has_capacity || progression.ore < ore_cost {
            continue;
        }

        factory.cycle_progress += dt / cycle_secs.max(0.1);
        if factory.cycle_progress < 1.0 {
            continue;
        }

        factory.cycle_progress = 0.0;
        progression.ore -= ore_cost;

        let summary = match factory.kind {
            FactoryKind::ScrapSmelter => {
                progression.credits = progression
                    .credits
                    .saturating_add(fstats.smelter_credits_output);
                progression.scrap = progression
                    .scrap
                    .saturating_add(fstats.smelter_scrap_output);
                format!("+{} SCRAP", fstats.smelter_scrap_output)
            }
            FactoryKind::MunitionsForge => {
                apply_forge_recipe_output(&mut ammo, factory.forge_recipe)
            }
            FactoryKind::FleetShipyard => {
                let unit_kind = factory.shipyard_recipe.fleet_unit_kind();
                match factory.output_mode {
                    ShipyardOutputMode::Reserve => {
                        reserve_state.pool.add(unit_kind, 1);
                        total_empire_ships += 1;
                        format!("RESERVE: {}", factory.shipyard_recipe.short_label())
                    }
                    ShipyardOutputMode::LocalGarrison => {
                        let spawn_pos = to_bevy_vec2(clamp_to_world_bounds(
                            from_bevy_vec2(pos.0 + Vec2::new(56.0, 0.0)),
                            config.world_bounds(),
                        ));
                        spawn_fleet_unit(
                            &mut commands,
                            &mut fleet_state,
                            unit_kind,
                            spawn_pos,
                            0.0,
                            sector_fleet_count,
                            FleetOrder::EscortFlagship,
                            FleetAssignment::Garrison {
                                sector: active_sector.current,
                                hub_id: factory.parent_hub_id,
                            },
                            None,
                            None,
                        );
                        sector_fleet_count += 1;
                        total_empire_ships += 1;
                        format!("GARRISON: {}", factory.shipyard_recipe.short_label())
                    }
                }
            }
        };

        cycle_msgs.write(FactoryCycleCompletedMessage {
            kind: factory.kind,
            pos: pos.0,
            summary,
            from_offscreen: false,
        });
    }
}

struct PendingOffscreenFactory {
    sector_id: SectorId,
    structure_id: u64,
    parent_hub_id: u64,
    kind: FactoryKind,
    forge_recipe: ForgeRecipe,
    shipyard_recipe: ShipyardRecipe,
    paused: bool,
    output_mode: ShipyardOutputMode,
    pos: Vec2,
    elapsed: f32,
}

/// Periodic 5-second background production tick over all *non-active* sectors in
/// [`SectorRegistry`], awarding deterministic off-screen Ore from Mining Hubs and running
/// off-screen `ScrapSmelter`, `MunitionsForge`, and `FleetShipyard` cycles.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn background_sector_production_system(
    time: Res<Time<Fixed>>,
    active_sector: Res<ActiveSector>,
    mut registry: ResMut<SectorRegistry>,
    raid_state: Res<SectorRaidState>,
    transit_registry: Res<FleetTransitRegistry>,
    mut reserve_state: ResMut<EmpireReserveState>,
    mut progression: ResMut<PlayerProgression>,
    mut ammo: ResMut<AmmoStock>,
    mut ore_msgs: MessageWriter<OreDepositedMessage>,
    mut factory_msgs: MessageWriter<FactoryCycleCompletedMessage>,
    active_hubs_q: Query<&Health, (With<MiningHub>, Without<FleetUnit>)>,
    active_fleet_q: Query<&Health, (With<FleetUnit>, Without<MiningHub>)>,
) {
    registry.background_prod_accumulator += time.delta_secs();
    if registry.background_prod_accumulator < BACKGROUND_PROD_TICK_SECS {
        return;
    }
    registry.background_prod_accumulator -= BACKGROUND_PROD_TICK_SECS;

    let now_elapsed = registry.sim_elapsed_secs;
    let active = active_sector.current;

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
        &registry,
        &transit_registry,
        &reserve_state,
    );

    let mut pending_factories: Vec<PendingOffscreenFactory> = Vec::new();

    for (&sector_id, data) in &mut registry.sectors {
        if sector_id == active || !sector_supports_outposts(sector_id) {
            continue;
        }
        let elapsed = (now_elapsed - data.last_sim_elapsed_secs).max(0.0);
        data.last_sim_elapsed_secs = now_elapsed;
        if elapsed <= 0.0 {
            continue;
        }

        // Slowly regenerate persisted off-screen garrison, sweep, and structure shields
        // whenever this sector is not under an active off-screen raid.
        let under_offscreen_raid = raid_state
            .offscreen_raids
            .iter()
            .any(|r| r.sector == sector_id);
        if !under_offscreen_raid {
            const OFFSCREEN_SHIELD_REGEN_RATE: f32 = 0.05;
            for st in &mut data.structures {
                if st.hp <= 0.0 {
                    continue;
                }
                let (_, max_shield) = saved_structure_max_pools(st.kind, st.tier);
                st.shield = calculate_out_of_combat_regen(
                    st.shield,
                    max_shield,
                    elapsed,
                    0.0,
                    OFFSCREEN_SHIELD_REGEN_RATE,
                    elapsed,
                );
            }
            for u in &mut data.garrison_units {
                if u.hp <= 0.0 {
                    continue;
                }
                let max_shield = fleet_unit_stats(u.kind).shield;
                u.shield = calculate_out_of_combat_regen(
                    u.shield,
                    max_shield,
                    elapsed,
                    0.0,
                    OFFSCREEN_SHIELD_REGEN_RATE,
                    elapsed,
                );
            }
            for u in &mut data.sweep_units {
                if u.hp <= 0.0 {
                    continue;
                }
                let max_shield = fleet_unit_stats(u.kind).shield;
                u.shield = calculate_out_of_combat_regen(
                    u.shield,
                    max_shield,
                    elapsed,
                    0.0,
                    OFFSCREEN_SHIELD_REGEN_RATE,
                    elapsed,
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

        for st in &data.structures {
            if st.hp <= 0.0 {
                continue;
            }
            match st.kind {
                StructureKind::MiningHub => {
                    let best_grade =
                        best_asteroid_grade_near(st.position, MINING_HUB_TETHER_RADIUS, &asteroids);
                    let ore = calculate_offscreen_ore_yield(elapsed, st.tier, best_grade);
                    if ore > 0 {
                        progression.ore = progression.ore.saturating_add(ore);
                        ore_msgs.write(OreDepositedMessage {
                            hub_pos: to_bevy_vec2(st.position),
                            amount: ore,
                            from_offscreen: true,
                        });
                    }
                }
                StructureKind::Factory(fkind) => {
                    let has_power = if st.parent_hub_id > 0 {
                        live_hub_ids.contains(&st.parent_hub_id)
                    } else {
                        !live_hub_ids.is_empty()
                    };
                    if has_power {
                        pending_factories.push(PendingOffscreenFactory {
                            sector_id,
                            structure_id: st.structure_id,
                            parent_hub_id: st.parent_hub_id,
                            kind: fkind,
                            forge_recipe: st.forge_recipe,
                            shipyard_recipe: st.shipyard_recipe,
                            paused: st.paused,
                            output_mode: st.output_mode,
                            pos: to_bevy_vec2(st.position),
                            elapsed,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    for pf in pending_factories {
        if pf.paused
            || (pf.kind == FactoryKind::FleetShipyard && reserve_state.shipyards_globally_paused)
        {
            continue;
        }
        let stats = factory_stats(pf.kind);
        let (ore_cost, cycle_secs) = match pf.kind {
            FactoryKind::ScrapSmelter | FactoryKind::MunitionsForge => {
                (stats.ore_per_cycle, stats.cycle_secs)
            }
            FactoryKind::FleetShipyard => (
                pf.shipyard_recipe.ore_cost(),
                pf.shipyard_recipe.cycle_secs(),
            ),
        };
        let current_garrison = if pf.kind == FactoryKind::FleetShipyard {
            registry
                .sectors
                .get(&pf.sector_id)
                .map_or(0, |d| d.garrison_units.len())
        } else {
            0
        };
        let progress = registry
            .offscreen_factory_progress
            .entry(pf.structure_id)
            .or_insert(0.0);
        *progress += pf.elapsed / cycle_secs.max(0.1);

        let mut local_garrison_added = 0u32;
        while *progress >= 1.0 {
            if progression.ore < ore_cost {
                *progress = progress.min(0.99);
                break;
            }
            if pf.kind == FactoryKind::MunitionsForge
                && ammo.is_pack_full(pf.forge_recipe.ammo_pack_kind())
            {
                *progress = progress.min(0.99);
                break;
            }
            if pf.kind == FactoryKind::FleetShipyard {
                if total_empire_ships >= global_supply_cap {
                    *progress = progress.min(0.99);
                    break;
                }
                if pf.output_mode == ShipyardOutputMode::LocalGarrison
                    && current_garrison + (local_garrison_added as usize) >= MAX_SECTOR_FLEET_UNITS
                {
                    *progress = progress.min(0.99);
                    break;
                }
            }
            *progress -= 1.0;
            progression.ore -= ore_cost;

            let summary = match pf.kind {
                FactoryKind::ScrapSmelter => {
                    progression.credits = progression
                        .credits
                        .saturating_add(stats.smelter_credits_output);
                    progression.scrap =
                        progression.scrap.saturating_add(stats.smelter_scrap_output);
                    format!("+{} SCRAP", stats.smelter_scrap_output)
                }
                FactoryKind::MunitionsForge => {
                    apply_forge_recipe_output(&mut ammo, pf.forge_recipe)
                }
                FactoryKind::FleetShipyard => {
                    let unit_kind = pf.shipyard_recipe.fleet_unit_kind();
                    total_empire_ships += 1;
                    match pf.output_mode {
                        ShipyardOutputMode::Reserve => {
                            reserve_state.pool.add(unit_kind, 1);
                            format!("RESERVE: {}", pf.shipyard_recipe.short_label())
                        }
                        ShipyardOutputMode::LocalGarrison => {
                            local_garrison_added += 1;
                            format!("GARRISON: {}", pf.shipyard_recipe.short_label())
                        }
                    }
                }
            };
            factory_msgs.write(FactoryCycleCompletedMessage {
                kind: pf.kind,
                pos: pf.pos,
                summary,
                from_offscreen: true,
            });
        }

        if pf.kind == FactoryKind::FleetShipyard && local_garrison_added > 0 {
            let unit_kind = pf.shipyard_recipe.fleet_unit_kind();
            let ustats = fleet_unit_stats(unit_kind);
            let entry = registry.sectors.entry(pf.sector_id).or_default();
            for _ in 0..local_garrison_added {
                if entry.garrison_units.len() >= MAX_SECTOR_FLEET_UNITS {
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

/// Builds raid threat in contested open sectors (`AmberBelt`, `CrimsonRift`) both on-screen
/// and off-screen, spawning live raiders in the active sector and resolving off-screen raids
/// gradually every `2.0s` while emitting [`EmpireAlertMessage`]s.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sector_base_raid_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    mut rng: ResMut<SimRng>,
    mut next_alien_id: ResMut<NextAlienId>,
    mut registry: ResMut<SectorRegistry>,
    mut raid_state: ResMut<SectorRaidState>,
    mut raid_msgs: MessageWriter<OutpostRaidStartedMessage>,
    mut alert_msgs: MessageWriter<EmpireAlertMessage>,
    hubs_q: Query<(&MiningHub, &Position2D, &Health), Without<OutpostFactory>>,
    factories_q: Query<&Health, (With<OutpostFactory>, Without<MiningHub>)>,
) {
    let dt = time.delta_secs();
    let sector = active_sector.current;

    // 1. On-screen contested-sector threat & live raid spawning
    if sector_is_contested_for_raids(sector) {
        let live_hubs: Vec<(u64, Vec2)> = hubs_q
            .iter()
            .filter(|(_, _, hp)| !is_destroyed(hp.current))
            .map(|(h, p, _)| (h.structure_id, p.0))
            .collect();
        if !live_hubs.is_empty() {
            let factory_count = factories_q
                .iter()
                .filter(|hp| !is_destroyed(hp.current))
                .count();
            let rate = sector_raid_threat_rate(sector, live_hubs.len(), factory_count);

            let (triggered, raid_level) = {
                let entry = raid_state.sectors.entry(sector).or_default();
                entry.threat = (entry.threat + rate * dt).min(100.0);
                if entry.threat >= 100.0 {
                    entry.threat = 0.0;
                    entry.raid_count = entry.raid_count.saturating_add(1);
                    (true, entry.raid_count)
                } else {
                    (false, entry.raid_count)
                }
            };

            if triggered {
                let (target_hub_id, target_pos) =
                    live_hubs[(rng.next_u64() as usize) % live_hubs.len()];
                let plan = calculate_raid_plan(sector, live_hubs.len() + factory_count, raid_level);
                if !plan.enemies.is_empty() {
                    let bounds = config.world_bounds();
                    let edge_candidates = [
                        Vec2::new(bounds.min_x + 140.0, target_pos.y),
                        Vec2::new(bounds.max_x - 140.0, target_pos.y),
                        Vec2::new(target_pos.x, bounds.min_y + 140.0),
                        Vec2::new(target_pos.x, bounds.max_y - 140.0),
                    ];
                    let spawn_anchor = edge_candidates
                        .into_iter()
                        .min_by(|a, b| {
                            a.distance_squared(target_pos)
                                .total_cmp(&b.distance_squared(target_pos))
                        })
                        .unwrap_or(Vec2::new(140.0, target_pos.y));

                    let raider_count = plan.enemies.len();
                    for alien_type in plan.enemies {
                        let jitter = Vec2::new(
                            (rng.next_f32() - 0.5) * 220.0,
                            (rng.next_f32() - 0.5) * 220.0,
                        );
                        let spawn_pos = to_bevy_vec2(clamp_to_world_bounds(
                            from_bevy_vec2(spawn_anchor + jitter),
                            bounds,
                        ));
                        let entity = spawn_alien_entity(
                            &mut commands,
                            alien_type,
                            spawn_pos,
                            &mut next_alien_id,
                            &mut rng,
                        );
                        commands.entity(entity).insert(RaiderTarget(target_pos));
                    }

                    raid_state.active_raid_sector = Some(sector);
                    raid_msgs.write(OutpostRaidStartedMessage {
                        sector,
                        target_pos,
                        raider_count,
                    });
                    let def = sector_definition(sector);
                    alert_msgs.write(EmpireAlertMessage {
                        severity: AlertSeverity::Critical,
                        sector,
                        hub_id: Some(target_hub_id),
                        title: "OUTPOST UNDER ATTACK".to_string(),
                        detail: format!(
                            "{} Hub #{} — {} Raiders Incoming!",
                            def.name, target_hub_id, raider_count
                        ),
                    });
                }
            }
        }
    }

    // 2. Off-screen contested-sector threat accumulation (~140–180s interval)
    let offscreen_sectors: Vec<(SectorId, Vec<u64>, usize)> = registry
        .sectors
        .iter()
        .filter(|&(&sec, _)| {
            sec != sector
                && sector_is_contested_for_raids(sec)
                && !raid_state.offscreen_raids.iter().any(|r| r.sector == sec)
        })
        .filter_map(|(&sec, data)| {
            let hub_ids: Vec<u64> = data
                .structures
                .iter()
                .filter(|s| s.kind == StructureKind::MiningHub && s.hp > 0.0)
                .map(|s| s.structure_id)
                .collect();
            if hub_ids.is_empty() {
                return None;
            }
            let fac_count = data
                .structures
                .iter()
                .filter(|s| matches!(s.kind, StructureKind::Factory(_)) && s.hp > 0.0)
                .count();
            Some((sec, hub_ids, fac_count))
        })
        .collect();

    for (sec, hub_ids, fac_count) in offscreen_sectors {
        let rate = sector_raid_threat_rate(sec, hub_ids.len(), fac_count) * 0.65;
        let (triggered, raid_level) = {
            let entry = raid_state.sectors.entry(sec).or_default();
            entry.threat = (entry.threat + rate * dt).min(100.0);
            if entry.threat >= 100.0 {
                entry.threat = 0.0;
                entry.raid_count = entry.raid_count.saturating_add(1);
                (true, entry.raid_count)
            } else {
                (false, entry.raid_count)
            }
        };
        if triggered {
            let target_hub_id = hub_ids[(rng.next_u64() as usize) % hub_ids.len()];
            let plan = calculate_raid_plan(sec, hub_ids.len() + fac_count, raid_level);
            if !plan.enemies.is_empty() {
                let power = calculate_raider_squad_power(&plan.enemies).max(10.0);
                let count = plan.enemies.len();
                raid_state.offscreen_raids.push(ActiveOffscreenRaid {
                    sector: sec,
                    target_hub_id,
                    raider_power: power,
                    initial_raider_power: power,
                    remaining_raiders: count,
                    alert_cooldown: 10.0,
                    low_hp_alerted: false,
                });
                let def = sector_definition(sec);
                alert_msgs.write(EmpireAlertMessage {
                    severity: AlertSeverity::Critical,
                    sector: sec,
                    hub_id: Some(target_hub_id),
                    title: "OUTPOST UNDER ATTACK".to_string(),
                    detail: format!(
                        "{} Hub #{} — {} Raiders Incoming!",
                        def.name, target_hub_id, count
                    ),
                });
            }
        }
    }

    // 3. Step active off-screen raids every 2.0s
    if raid_state.offscreen_raids.is_empty() {
        raid_state.offscreen_raid_step_accumulator = 0.0;
        return;
    }

    raid_state.offscreen_raid_step_accumulator += dt;
    if raid_state.offscreen_raid_step_accumulator < OFFSCREEN_RAID_STEP_SECS {
        return;
    }
    raid_state.offscreen_raid_step_accumulator -= OFFSCREEN_RAID_STEP_SECS;

    let mut surviving_raids: Vec<ActiveOffscreenRaid> =
        Vec::with_capacity(raid_state.offscreen_raids.len());
    for mut raid in raid_state.offscreen_raids.drain(..) {
        if raid.sector == sector {
            // Player is already in this sector (handled on warp)
            continue;
        }
        let Some(sector_data) = registry.sectors.get_mut(&raid.sector) else {
            continue;
        };
        let Some(hub_pos) = sector_data
            .structures
            .iter()
            .find(|s| {
                s.kind == StructureKind::MiningHub
                    && s.structure_id == raid.target_hub_id
                    && s.hp > 0.0
            })
            .map(|s| s.position)
        else {
            continue;
        };

        let turret_count = sector_data
            .structures
            .iter()
            .filter(|s| {
                matches!(s.kind, StructureKind::Turret(_))
                    && s.hp > 0.0
                    && domain::math::distance(s.position, hub_pos)
                        <= MINING_HUB_TURRET_PERIMETER_RADIUS
            })
            .count();

        let mut vanguards = 0u32;
        let mut aegis = 0u32;
        let mut frigates = 0u32;
        for u in &sector_data.garrison_units {
            if u.hp > 0.0 && (u.hub_id == raid.target_hub_id || u.hub_id == 0) {
                match u.kind {
                    FleetUnitKind::VanguardInterceptor => vanguards += 1,
                    FleetUnitKind::AegisSupportDrone => aegis += 1,
                    FleetUnitKind::SiegeFrigate => frigates += 1,
                }
            }
        }

        let defender_power = calculate_defender_power(vanguards, aegis, frigates, turret_count);
        let step = calculate_offscreen_raid_step(
            raid.raider_power,
            defender_power,
            OFFSCREEN_RAID_STEP_SECS,
        );

        let prev_power = raid.raider_power.max(1.0);
        raid.raider_power = (raid.raider_power - step.raider_power_lost).max(0.0);
        if raid.raider_power <= 0.0 {
            raid.remaining_raiders = 0;
        } else {
            let ratio = (raid.raider_power / prev_power).clamp(0.0, 1.0);
            raid.remaining_raiders =
                ((raid.remaining_raiders as f32) * ratio).ceil().max(1.0) as usize;
        }

        // Apply light attrition to stationed garrison units
        if step.garrison_attrition_damage > 0.0 {
            let mut remaining_attrition = step.garrison_attrition_damage;
            for u in &mut sector_data.garrison_units {
                if remaining_attrition <= 0.0 {
                    break;
                }
                if u.hp > 0.0 && (u.hub_id == raid.target_hub_id || u.hub_id == 0) {
                    let hit = remaining_attrition.min(u.hp + u.shield);
                    let dmg = distribute_damage(hit, u.shield, u.hp, SHIELD_DAMAGE_RATIO);
                    u.shield = dmg.remaining_shield;
                    u.hp = dmg.remaining_hp;
                    remaining_attrition -= hit;
                }
            }
            sector_data.garrison_units.retain(|u| u.hp > 0.0);
        }

        // Apply structure damage to target MiningHub
        let def = sector_definition(raid.sector);
        let mut hub_destroyed = false;
        if let Some(hub) = sector_data
            .structures
            .iter_mut()
            .find(|s| s.structure_id == raid.target_hub_id)
        {
            let dmg = distribute_damage(
                step.structure_damage,
                hub.shield,
                hub.hp,
                SHIELD_DAMAGE_RATIO,
            );
            hub.shield = dmg.remaining_shield;
            hub.hp = dmg.remaining_hp;
            let max_hp = mining_hub_tier_stats(hub.tier).max_hp.max(1.0);
            if hub.hp <= 0.0 {
                hub_destroyed = true;
            } else if !raid.low_hp_alerted && (hub.hp / max_hp) < 0.50 {
                raid.low_hp_alerted = true;
                alert_msgs.write(EmpireAlertMessage {
                    severity: AlertSeverity::Critical,
                    sector: raid.sector,
                    hub_id: Some(raid.target_hub_id),
                    title: "HUB HULL CRITICAL".to_string(),
                    detail: format!("{} Hub #{} below 50% HP!", def.name, raid.target_hub_id),
                });
            }
        }

        if hub_destroyed {
            sector_data
                .structures
                .retain(|s| s.structure_id != raid.target_hub_id);
            alert_msgs.write(EmpireAlertMessage {
                severity: AlertSeverity::Warning,
                sector: raid.sector,
                hub_id: Some(raid.target_hub_id),
                title: "OUTPOST DESTROYED".to_string(),
                detail: format!(
                    "{} Hub #{} fell to alien raiders!",
                    def.name, raid.target_hub_id
                ),
            });
            continue;
        }

        if raid.raider_power <= 0.0 {
            alert_msgs.write(EmpireAlertMessage {
                severity: AlertSeverity::Logistics,
                sector: raid.sector,
                hub_id: Some(raid.target_hub_id),
                title: "RAID REPELLED".to_string(),
                detail: format!(
                    "{} Hub #{} garrison repelled the raid!",
                    def.name, raid.target_hub_id
                ),
            });
            continue;
        }

        raid.alert_cooldown = (raid.alert_cooldown - OFFSCREEN_RAID_STEP_SECS).max(0.0);
        surviving_raids.push(raid);
    }
    raid_state.offscreen_raids = surviving_raids;
}

/// Refreshes [`EmpireOverviewCache`] every `0.5s` across both the active sector and all persisted
/// off-screen sectors in [`SectorRegistry`], emitting periodic Ore bottleneck warnings.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn refresh_empire_overview_system(
    time: Res<Time<Fixed>>,
    active_sector: Res<ActiveSector>,
    registry: Res<SectorRegistry>,
    transit_registry: Res<FleetTransitRegistry>,
    reserve_state: Res<EmpireReserveState>,
    mut raid_state: ResMut<SectorRaidState>,
    mut cache: ResMut<EmpireOverviewCache>,
    mut alert_msgs: MessageWriter<EmpireAlertMessage>,
    hubs_q: Query<(&MiningHub, &Position2D, &Health, &Shield)>,
    turrets_q: Query<
        (&DefenseTurret, &Position2D, &Health),
        (Without<MiningHub>, Without<OutpostFactory>),
    >,
    factories_q: Query<
        (&OutpostFactory, &Position2D, &Health),
        (Without<MiningHub>, Without<DefenseTurret>),
    >,
    fleet_q: Query<(&FleetUnit, &Health), (Without<MiningHub>, Without<OutpostFactory>)>,
    raiders_q: Query<&RaiderTarget, With<Alien>>,
) {
    let dt = time.delta_secs();
    raid_state.bottleneck_alert_cooldown = (raid_state.bottleneck_alert_cooldown - dt).max(0.0);

    cache.refresh_timer -= dt;
    if cache.refresh_timer > 0.0 {
        return;
    }
    cache.refresh_timer = EMPIRE_CACHE_REFRESH_SECS;

    let active = active_sector.current;
    let mut outposts: Vec<OutpostSnapshot> = Vec::new();
    let mut econ_hubs: Vec<EconomyHubInput> = Vec::new();
    let mut econ_factories: Vec<EconomyFactoryInput> = Vec::new();
    let mut total_turrets = 0usize;
    let mut total_fleet_ships = 0usize;

    // 1. Active sector live entities
    let active_asteroids = sector_asteroid_nodes(active);
    let live_hubs: Vec<(u64, u8, Vec2, f32, f32, f32, f32)> = hubs_q
        .iter()
        .filter(|(_, _, hp, _)| !is_destroyed(hp.current))
        .map(|(h, p, hp, sh)| {
            (
                h.structure_id,
                h.tier,
                p.0,
                hp.current.max(0.0),
                hp.max.max(1.0),
                sh.current.max(0.0),
                sh.max.max(1.0),
            )
        })
        .collect();
    let live_hub_ids: Vec<u64> = live_hubs.iter().map(|(id, ..)| *id).collect();
    let live_turrets: Vec<(TurretKind, Vec2, f32, f32)> = turrets_q
        .iter()
        .filter(|(t, _, hp)| t.structure_id > 0 && !is_destroyed(hp.current))
        .map(|(t, p, hp)| {
            (
                t.kind,
                p.0,
                hp.current.max(0.0),
                turret_stats(t.kind).hp.max(1.0),
            )
        })
        .collect();
    let live_factories: Vec<(
        u64,
        FactoryKind,
        ForgeRecipe,
        ShipyardRecipe,
        bool,
        f32,
        f32,
    )> = factories_q
        .iter()
        .filter(|(_, _, hp)| !is_destroyed(hp.current))
        .map(|(f, _, hp)| {
            (
                f.parent_hub_id,
                f.kind,
                f.forge_recipe,
                f.shipyard_recipe,
                f.paused,
                hp.current.max(0.0),
                factory_stats(f.kind).hp.max(1.0),
            )
        })
        .collect();

    total_turrets += live_turrets.len();

    let mut active_garrison_by_hub: HashMap<u64, (u32, u32, u32)> = HashMap::new();
    for (unit, hp) in &fleet_q {
        if is_destroyed(hp.current) {
            continue;
        }
        total_fleet_ships += 1;
        if let FleetAssignment::Garrison { hub_id, .. } = unit.assignment {
            let entry = active_garrison_by_hub.entry(hub_id).or_insert((0, 0, 0));
            match unit.kind {
                FleetUnitKind::VanguardInterceptor => entry.0 += 1,
                FleetUnitKind::AegisSupportDrone => entry.1 += 1,
                FleetUnitKind::SiegeFrigate => entry.2 += 1,
            }
        }
    }

    let live_raiders: Vec<Vec2> = raiders_q.iter().map(|r| r.0).collect();

    for &(hub_id, tier, hub_pos, hp, max_hp, sh, max_sh) in &live_hubs {
        let best_grade = best_asteroid_grade_near(
            from_bevy_vec2(hub_pos),
            MINING_HUB_TETHER_RADIUS,
            &active_asteroids,
        );
        econ_hubs.push(EconomyHubInput { tier, best_grade });

        let mut lowest_ratio = (hp / max_hp).clamp(0.0, 1.0);
        let (mut repair_credits, mut repair_scrap) =
            structure_repair_cost(StructureKind::MiningHub, hp, max_hp);
        let mut turret_count = 0usize;
        for &(tkind, tpos, thp, tmax) in &live_turrets {
            if tpos.distance(hub_pos) <= MINING_HUB_TURRET_PERIMETER_RADIUS {
                turret_count += 1;
                lowest_ratio = lowest_ratio.min((thp / tmax).clamp(0.0, 1.0));
                let (c, s) = structure_repair_cost(StructureKind::Turret(tkind), thp, tmax);
                repair_credits = repair_credits.saturating_add(c);
                repair_scrap = repair_scrap.saturating_add(s);
            }
        }

        let mut factory_count = 0usize;
        for &(parent_id, fkind, _, _, _, fhp, fmax) in &live_factories {
            if parent_id == hub_id || (parent_id == 0 && live_hubs.len() == 1) {
                factory_count += 1;
                lowest_ratio = lowest_ratio.min((fhp / fmax).clamp(0.0, 1.0));
                let (c, s) = structure_repair_cost(StructureKind::Factory(fkind), fhp, fmax);
                repair_credits = repair_credits.saturating_add(c);
                repair_scrap = repair_scrap.saturating_add(s);
            }
        }

        let (vanguards, aegis_drones, frigates) = active_garrison_by_hub
            .get(&hub_id)
            .copied()
            .unwrap_or((0, 0, 0));
        let active_raiders = live_raiders
            .iter()
            .filter(|rpos| rpos.distance(hub_pos) <= 120.0)
            .count();
        let under_attack = active_raiders > 0;
        let def_power = calculate_defender_power(vanguards, aegis_drones, frigates, turret_count);
        let defense_rating =
            calculate_outpost_defense_rating(active, def_power, hp / max_hp, under_attack);

        outposts.push(OutpostSnapshot {
            sector: active,
            hub_id,
            tier,
            hp,
            max_hp,
            shield: sh,
            max_shield: max_sh,
            lowest_structure_hp_ratio: lowest_ratio,
            turret_count,
            factory_count,
            vanguards,
            aegis_drones,
            frigates,
            defense_rating,
            under_attack,
            active_raiders,
            repair_credits,
            repair_scrap,
        });
    }

    for &(parent_id, kind, forge_recipe, shipyard_recipe, paused, _, _) in &live_factories {
        let powered = if parent_id > 0 {
            live_hub_ids.contains(&parent_id)
        } else {
            !live_hub_ids.is_empty()
        };
        let is_running = powered
            && !paused
            && !(kind == FactoryKind::FleetShipyard && reserve_state.shipyards_globally_paused);
        econ_factories.push(EconomyFactoryInput {
            kind,
            forge_recipe,
            shipyard_recipe,
            has_power: is_running,
        });
    }

    // 2. Non-active persisted sectors in SectorRegistry
    for (&sec, data) in &registry.sectors {
        if sec == active || !sector_supports_outposts(sec) {
            continue;
        }
        let sec_asteroids = sector_asteroid_nodes(sec);
        let sec_hub_ids: Vec<u64> = data
            .structures
            .iter()
            .filter(|s| s.kind == StructureKind::MiningHub && s.hp > 0.0)
            .map(|s| s.structure_id)
            .collect();

        let sec_turrets: Vec<(TurretKind, Position, f32, f32)> = data
            .structures
            .iter()
            .filter_map(|s| {
                if let StructureKind::Turret(tk) = s.kind
                    && s.hp > 0.0
                {
                    Some((tk, s.position, s.hp, turret_stats(tk).hp.max(1.0)))
                } else {
                    None
                }
            })
            .collect();
        total_turrets += sec_turrets.len();

        let mut sec_garrison_by_hub: HashMap<u64, (u32, u32, u32)> = HashMap::new();
        for u in &data.garrison_units {
            if u.hp <= 0.0 {
                continue;
            }
            total_fleet_ships += 1;
            let entry = sec_garrison_by_hub.entry(u.hub_id).or_insert((0, 0, 0));
            match u.kind {
                FleetUnitKind::VanguardInterceptor => entry.0 += 1,
                FleetUnitKind::AegisSupportDrone => entry.1 += 1,
                FleetUnitKind::SiegeFrigate => entry.2 += 1,
            }
        }
        for u in &data.sweep_units {
            if u.hp > 0.0 {
                total_fleet_ships += 1;
            }
        }

        for st in &data.structures {
            if st.hp <= 0.0 {
                continue;
            }
            match st.kind {
                StructureKind::MiningHub => {
                    let best_grade = best_asteroid_grade_near(
                        st.position,
                        MINING_HUB_TETHER_RADIUS,
                        &sec_asteroids,
                    );
                    econ_hubs.push(EconomyHubInput {
                        tier: st.tier,
                        best_grade,
                    });

                    let tier_stats = mining_hub_tier_stats(st.tier);
                    let max_hp = tier_stats.max_hp.max(1.0);
                    let max_sh = tier_stats.max_shield.max(1.0);
                    let mut lowest_ratio = (st.hp / max_hp).clamp(0.0, 1.0);
                    let (mut repair_credits, mut repair_scrap) =
                        structure_repair_cost(StructureKind::MiningHub, st.hp, max_hp);

                    let mut turret_count = 0usize;
                    for &(tkind, tpos, thp, tmax) in &sec_turrets {
                        if domain::math::distance(tpos, st.position)
                            <= MINING_HUB_TURRET_PERIMETER_RADIUS
                        {
                            turret_count += 1;
                            lowest_ratio = lowest_ratio.min((thp / tmax).clamp(0.0, 1.0));
                            let (c, s) =
                                structure_repair_cost(StructureKind::Turret(tkind), thp, tmax);
                            repair_credits = repair_credits.saturating_add(c);
                            repair_scrap = repair_scrap.saturating_add(s);
                        }
                    }

                    let mut factory_count = 0usize;
                    for fst in &data.structures {
                        if let StructureKind::Factory(fk) = fst.kind
                            && fst.hp > 0.0
                            && (fst.parent_hub_id == st.structure_id
                                || (fst.parent_hub_id == 0 && sec_hub_ids.len() == 1))
                        {
                            factory_count += 1;
                            let fmax = factory_stats(fk).hp.max(1.0);
                            lowest_ratio = lowest_ratio.min((fst.hp / fmax).clamp(0.0, 1.0));
                            let (c, s) =
                                structure_repair_cost(StructureKind::Factory(fk), fst.hp, fmax);
                            repair_credits = repair_credits.saturating_add(c);
                            repair_scrap = repair_scrap.saturating_add(s);
                        }
                    }

                    let (vanguards, aegis_drones, frigates) = sec_garrison_by_hub
                        .get(&st.structure_id)
                        .copied()
                        .unwrap_or((0, 0, 0));

                    let active_raid = raid_state
                        .offscreen_raids
                        .iter()
                        .find(|r| r.sector == sec && r.target_hub_id == st.structure_id);
                    let under_attack = active_raid.is_some();
                    let active_raiders = active_raid.map_or(0, |r| r.remaining_raiders);

                    let def_power =
                        calculate_defender_power(vanguards, aegis_drones, frigates, turret_count);
                    let defense_rating = calculate_outpost_defense_rating(
                        sec,
                        def_power,
                        st.hp / max_hp,
                        under_attack,
                    );

                    outposts.push(OutpostSnapshot {
                        sector: sec,
                        hub_id: st.structure_id,
                        tier: st.tier,
                        hp: st.hp,
                        max_hp,
                        shield: st.shield,
                        max_shield: max_sh,
                        lowest_structure_hp_ratio: lowest_ratio,
                        turret_count,
                        factory_count,
                        vanguards,
                        aegis_drones,
                        frigates,
                        defense_rating,
                        under_attack,
                        active_raiders,
                        repair_credits,
                        repair_scrap,
                    });
                }
                StructureKind::Factory(fkind) => {
                    let powered = if st.parent_hub_id > 0 {
                        sec_hub_ids.contains(&st.parent_hub_id)
                    } else {
                        !sec_hub_ids.is_empty()
                    };
                    let is_running = powered
                        && !st.paused
                        && !(fkind == FactoryKind::FleetShipyard
                            && reserve_state.shipyards_globally_paused);
                    econ_factories.push(EconomyFactoryInput {
                        kind: fkind,
                        forge_recipe: st.forge_recipe,
                        shipyard_recipe: st.shipyard_recipe,
                        has_power: is_running,
                    });
                }
                StructureKind::Turret(_) => {}
            }
        }
    }

    outposts.sort_by_key(|o| (!o.under_attack, o.sector.number(), o.hub_id));
    let ships_in_transit: usize = transit_registry.squads.iter().map(|s| s.units.len()).sum();
    total_fleet_ships += ships_in_transit;

    let economy = calculate_economy_telemetry(
        &econ_hubs,
        &econ_factories,
        total_turrets,
        total_fleet_ships,
        ships_in_transit,
        reserve_state.pool,
        0,
        reserve_state.shipyards_globally_paused,
    );

    if economy.has_ore_bottleneck && raid_state.bottleneck_alert_cooldown <= 0.0 {
        raid_state.bottleneck_alert_cooldown = BOTTLENECK_ALERT_COOLDOWN_SECS;
        alert_msgs.write(EmpireAlertMessage {
            severity: AlertSeverity::Warning,
            sector: active,
            hub_id: outposts.first().map(|o| o.hub_id),
            title: "ORE BOTTLENECK".to_string(),
            detail: format!(
                "Ore demand ({:.0}/m) exceeds production ({:.0}/m)",
                economy.ore_consumed_per_min, economy.ore_produced_per_min
            ),
        });
    }

    // 3. Build SectorSweepSnapshots for all 3 open sectors
    let mut sweep_snapshots: Vec<SectorSweepSnapshot> = Vec::with_capacity(3);
    for sec in [
        SectorId::FrontierBay,
        SectorId::AmberBelt,
        SectorId::CrimsonRift,
    ] {
        let order = registry
            .sectors
            .get(&sec)
            .map_or_else(Default::default, |d| d.sweep_order);
        let (mut live_v, mut live_a, mut live_f) = (0u32, 0u32, 0u32);
        if sec == active {
            for (unit, hp) in &fleet_q {
                if !is_destroyed(hp.current)
                    && matches!(unit.assignment, FleetAssignment::SectorSweep { .. })
                {
                    match unit.kind {
                        FleetUnitKind::VanguardInterceptor => live_v += 1,
                        FleetUnitKind::AegisSupportDrone => live_a += 1,
                        FleetUnitKind::SiegeFrigate => live_f += 1,
                    }
                }
            }
        } else if let Some(data) = registry.sectors.get(&sec) {
            for u in &data.sweep_units {
                if u.hp > 0.0 {
                    match u.kind {
                        FleetUnitKind::VanguardInterceptor => live_v += 1,
                        FleetUnitKind::AegisSupportDrone => live_a += 1,
                        FleetUnitKind::SiegeFrigate => live_f += 1,
                    }
                }
            }
        }
        sweep_snapshots.push(SectorSweepSnapshot {
            sector: sec,
            order,
            live_vanguards: live_v,
            live_aegis: live_a,
            live_frigates: live_f,
        });
    }

    cache.outposts = outposts;
    cache.economy = economy;
    cache.sweep_snapshots = sweep_snapshots;
}

/// Despawns destroyed [`MiningHub`] and [`OutpostFactory`] entities in `SimSet::Combat`, removes
/// them from [`SectorRegistry`], and emits [`OutpostStructureDestroyedMessage`] + [`EmpireAlertMessage`].
#[allow(clippy::type_complexity)]
pub fn outpost_destruction_system(
    mut commands: Commands,
    active_sector: Res<ActiveSector>,
    mut registry: ResMut<SectorRegistry>,
    mut destroyed_writer: MessageWriter<OutpostStructureDestroyedMessage>,
    mut alert_writer: MessageWriter<EmpireAlertMessage>,
    hubs_q: Query<(Entity, &MiningHub, &Position2D, &Health), Without<OutpostFactory>>,
    factories_q: Query<(Entity, &OutpostFactory, &Position2D, &Health), Without<MiningHub>>,
) {
    let sec_name = sector_definition(active_sector.current).name;
    for (entity, hub, pos, hp) in &hubs_q {
        if is_destroyed(hp.current) {
            registry.remove_structure(active_sector.current, hub.structure_id);
            destroyed_writer.write(OutpostStructureDestroyedMessage {
                kind: StructureKind::MiningHub,
                position: pos.0,
            });
            alert_writer.write(EmpireAlertMessage {
                severity: AlertSeverity::Warning,
                sector: active_sector.current,
                hub_id: Some(hub.structure_id),
                title: "STRUCTURE DESTROYED".to_string(),
                detail: format!("{sec_name} Mining Hub #{} destroyed!", hub.structure_id),
            });
            commands.entity(entity).despawn();
        }
    }
    for (entity, factory, pos, hp) in &factories_q {
        if is_destroyed(hp.current) {
            registry.remove_structure(active_sector.current, factory.structure_id);
            destroyed_writer.write(OutpostStructureDestroyedMessage {
                kind: StructureKind::Factory(factory.kind),
                position: pos.0,
            });
            alert_writer.write(EmpireAlertMessage {
                severity: AlertSeverity::Warning,
                sector: active_sector.current,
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
