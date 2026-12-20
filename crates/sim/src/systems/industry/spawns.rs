//! Outpost entity spawners (`AsteroidNode`, `MiningBot`, `MiningHub`, `DefenseTurret`,
//! `OutpostFactory`) and persistent `SectorRegistry` snapshot / restore helpers.

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::defense::{TurretKind, turret_shield_mult, turret_stats};
use domain::fleet::{
    FleetAssignment, MAX_SECTOR_FLEET_UNITS, SavedGarrisonUnit, calculate_garrison_patrol_position,
};
use domain::industry::{
    FactoryKind, ForgeRecipe, MAX_MINING_HUB_TIER, MINING_BOT_HIT_RADIUS, MINING_BOT_MAX_HP,
    MINING_BOT_MAX_SHIELD, MINING_BOT_REBUILD_DELAY_SECS, MINING_HUB_HIT_RADIUS,
    MINING_HUB_TETHER_RADIUS, SavedSectorState, SavedSectorStructure, ShipyardOutputMode,
    ShipyardRecipe, StructureKind, factory_stats, mining_hub_tier_stats, sector_asteroid_nodes,
    sector_supports_outposts,
};
use domain::models::Faction;
use domain::movement::clamp_to_world_bounds;
use domain::save::SavedFleetUnit;
use domain::sector::{SectorId, sector_definition};

use crate::components::{
    AsteroidNode, CombatDamageTimer, Combatant, DefenseTurret, FireCooldown, FleetOrder, FleetUnit,
    Health, MiningBot, MiningBotState, MiningHub, OutpostFactory, Position2D, SectorScoped, Shield,
};
use crate::resources::{
    EmpireReserveState, FleetCommandState, PersistentSectorData, SectorRegistry,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::super::fleet::{FleetSpawnParams, spawn_fleet_unit};

/// Spawn configuration for [`spawn_outpost_factory`].
#[derive(Debug, Clone, Copy)]
pub(super) struct FactorySpawnParams {
    pub structure_id: u64,
    pub parent_hub_id: u64,
    pub kind: FactoryKind,
    pub pos: Vec2,
    pub forge_recipe: ForgeRecipe,
    pub shipyard_recipe: ShipyardRecipe,
    pub paused: bool,
    pub output_mode: ShipyardOutputMode,
    pub cycle_progress: f32,
    pub hp_override: Option<f32>,
    pub shield_override: Option<f32>,
}

/// Spawns deterministic [`AsteroidNode`] entities for `sector_id` (empty for `DefenseGate`).
pub(crate) fn spawn_sector_asteroids(commands: &mut Commands, sector_id: SectorId) {
    for node in sector_asteroid_nodes(sector_id) {
        let pos = to_bevy_vec2(node.position);
        commands.spawn((
            SectorScoped,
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
        SectorScoped,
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
        CombatDamageTimer::default(),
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
    ore_remainder: f32,
) {
    let clamped_tier = tier.clamp(1, MAX_MINING_HUB_TIER);
    let tier_stats = mining_hub_tier_stats(clamped_tier);
    let hp = hp_override
        .unwrap_or(tier_stats.max_hp)
        .clamp(1.0, tier_stats.max_hp);
    let shield = shield_override
        .unwrap_or(tier_stats.max_shield)
        .clamp(0.0, tier_stats.max_shield);
    let safe_ore_remainder = if ore_remainder.is_finite() {
        ore_remainder.clamp(0.0, 0.999_999)
    } else {
        0.0
    };

    commands.spawn((
        SectorScoped,
        MiningHub {
            structure_id,
            tier: clamped_tier,
            tether_radius: MINING_HUB_TETHER_RADIUS,
            bot_rebuild_timer: MINING_BOT_REBUILD_DELAY_SECS,
            ore_remainder: safe_ore_remainder,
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

/// Spawns a [`DefenseTurret`] combatant entity (`structure_id == 0` for `DefenseGate` arena turrets,
/// `structure_id > 0` for persistent open-sector turrets), applying Galaxy Gate Mastery's `+15%`
/// shield bonus when `has_mastery` is `true`.
pub(crate) fn spawn_outpost_turret(
    commands: &mut Commands,
    structure_id: u64,
    kind: TurretKind,
    pos: Vec2,
    hp_override: Option<f32>,
    shield_override: Option<f32>,
    has_mastery: bool,
) {
    let stats = turret_stats(kind);
    let max_shield = stats.shield * turret_shield_mult(has_mastery);
    let hp = hp_override.unwrap_or(stats.hp).clamp(1.0, stats.hp);
    let shield = shield_override.unwrap_or(max_shield).clamp(0.0, max_shield);

    commands.spawn((
        SectorScoped,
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
            max: max_shield,
        },
        CombatDamageTimer::default(),
        FireCooldown(0.0),
    ));
}

/// Spawns a persistent modular [`OutpostFactory`] combatant entity tethered to `parent_hub_id`.
pub(super) fn spawn_outpost_factory(commands: &mut Commands, params: FactorySpawnParams) {
    let stats = factory_stats(params.kind);
    let hp = params.hp_override.unwrap_or(stats.hp).clamp(1.0, stats.hp);
    let shield = params
        .shield_override
        .unwrap_or(stats.shield)
        .clamp(0.0, stats.shield);
    let safe_progress = if params.cycle_progress.is_finite() {
        params.cycle_progress.clamp(0.0, 0.999_999)
    } else {
        0.0
    };

    commands.spawn((
        SectorScoped,
        OutpostFactory {
            structure_id: params.structure_id,
            parent_hub_id: params.parent_hub_id,
            kind: params.kind,
            cycle_progress: safe_progress,
            forge_recipe: params.forge_recipe,
            shipyard_recipe: params.shipyard_recipe,
            paused: params.paused,
            output_mode: params.output_mode,
        },
        Combatant {
            faction: Faction::Player,
            hit_radius: stats.hit_radius,
            is_targetable: true,
        },
        Position2D(params.pos),
        Transform::from_xyz(params.pos.x, params.pos.y, 6.0),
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

/// Restores all persisted structures, garrison units, and sweep units for `sector_id` from
/// [`SectorRegistry`] into the live ECS world, capping spawned fleet units to
/// `MAX_SECTOR_FLEET_UNITS - live_wing_count` and docking any overflow into [`EmpireReserveState`].
pub(crate) fn restore_sector_outposts(
    commands: &mut Commands,
    sector_id: SectorId,
    registry: &SectorRegistry,
    fleet_state: &mut FleetCommandState,
    reserve_state: &mut EmpireReserveState,
    live_wing_count: usize,
    has_mastery: bool,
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
                    st.ore_remainder,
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
                    has_mastery,
                );
            }
            StructureKind::Factory(factory_kind) => {
                spawn_outpost_factory(
                    commands,
                    FactorySpawnParams {
                        structure_id: st.structure_id,
                        parent_hub_id: st.parent_hub_id,
                        kind: factory_kind,
                        pos,
                        forge_recipe: st.forge_recipe,
                        shipyard_recipe: st.shipyard_recipe,
                        paused: st.paused,
                        output_mode: st.output_mode,
                        cycle_progress: st.cycle_progress,
                        hp_override: Some(st.hp),
                        shield_override: Some(st.shield),
                    },
                );
            }
        }
    }

    let sector_cap = MAX_SECTOR_FLEET_UNITS.saturating_sub(live_wing_count);
    let mut restored_units = 0usize;
    let bounds = sector_definition(sector_id).world_bounds;
    let fallback_center = Vec2::new(
        (bounds.min_x + bounds.max_x) * 0.5,
        (bounds.min_y + bounds.max_y) * 0.5,
    );

    if !data.garrison_units.is_empty() {
        let total = data.garrison_units.len().min(sector_cap).max(1);
        for (idx, u) in data.garrison_units.iter().enumerate() {
            if u.hp <= 0.0 {
                continue;
            }
            if restored_units >= sector_cap {
                reserve_state.pool.add(u.kind, 1);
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
                FleetSpawnParams {
                    kind: u.kind,
                    pos: clamped,
                    heading: angle,
                    slot_index: idx,
                    order: FleetOrder::EscortFlagship,
                    assignment: FleetAssignment::Garrison {
                        sector: sector_id,
                        hub_id: u.hub_id,
                    },
                    hp_override: Some(u.hp),
                    shield_override: Some(u.shield),
                },
            );
            restored_units += 1;
        }
    }

    if !data.sweep_units.is_empty() {
        let remaining_cap = sector_cap.saturating_sub(restored_units);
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
        let total = data.sweep_units.len().min(remaining_cap).max(1);
        let mut spawned_sweep = 0usize;
        for (idx, u) in data.sweep_units.iter().enumerate() {
            if u.hp <= 0.0 {
                continue;
            }
            if spawned_sweep >= remaining_cap {
                reserve_state.pool.add(u.kind, 1);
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
                FleetSpawnParams {
                    kind: u.kind,
                    pos: clamped,
                    heading: angle,
                    slot_index: idx,
                    order: FleetOrder::EscortFlagship,
                    assignment: FleetAssignment::SectorSweep { sector: sector_id },
                    hp_override: Some(u.hp),
                    shield_override: Some(u.shield),
                },
            );
            spawned_sweep += 1;
        }
    }
}

/// Snapshots all surviving live `MiningHub`s, open-sector `DefenseTurret`s, `OutpostFactory`s,
/// `Garrison` and `SectorSweep` [`FleetUnit`]s into `registry` for `sector_id` and stamps
/// `last_sim_elapsed_secs` from `sim_elapsed_secs`.
pub(crate) fn snapshot_active_sector_outposts<'a>(
    sector_id: SectorId,
    sim_elapsed_secs: f64,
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
                cycle_progress: 0.0,
                ore_remainder: if hub.ore_remainder.is_finite() {
                    hub.ore_remainder.clamp(0.0, 0.999_999)
                } else {
                    0.0
                },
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
                cycle_progress: 0.0,
                ore_remainder: 0.0,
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
                cycle_progress: if factory.cycle_progress.is_finite() {
                    factory.cycle_progress.clamp(0.0, 0.999_999)
                } else {
                    0.0
                },
                ore_remainder: 0.0,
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
    let remaining_sweep_slots = MAX_SECTOR_FLEET_UNITS.saturating_sub(garrison_units.len());
    let sweep_units: Vec<SavedFleetUnit> = sweep_items
        .into_iter()
        .take(remaining_sweep_slots)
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
            last_sim_elapsed_secs: sim_elapsed_secs,
            out_of_combat_secs: 0.0,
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
    sim_elapsed_secs: f64,
    registry: &SectorRegistry,
    hubs: impl IntoIterator<Item = (&'a MiningHub, &'a Position2D, &'a Health, &'a Shield)>,
    turrets: impl IntoIterator<Item = (&'a DefenseTurret, &'a Position2D, &'a Health, &'a Shield)>,
    factories: impl IntoIterator<Item = (&'a OutpostFactory, &'a Position2D, &'a Health, &'a Shield)>,
    fleet_units: impl IntoIterator<Item = (&'a FleetUnit, &'a Health, &'a Shield)>,
) -> Vec<SavedSectorState> {
    let mut merged = registry.clone();
    snapshot_active_sector_outposts(
        active_sector,
        sim_elapsed_secs,
        &mut merged,
        hubs,
        turrets,
        factories,
        fleet_units,
    );
    merged.to_saved_sector_states()
}
