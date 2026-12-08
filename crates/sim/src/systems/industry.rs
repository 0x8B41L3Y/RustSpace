//! Open-sector industry systems: Asteroid Resource Node spawning, Mining Hub / Turret / Factory
//! placement, selling & upgrades, Autonomous Mining Bot state machine, Modular Factory production,
//! persistent `SectorRegistry` snapshot/restore, periodic off-screen catch-up, and Base Raids.

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::defense::{TurretKind, turret_stats};
use domain::fleet::{fleet_unit_stats, hull_command_capacity};
use domain::industry::{
    AsteroidGrade, FactoryKind, ForgeRecipe, MAX_MINING_HUB_TIER, MINING_BOT_ASTEROID_RIM_PADDING,
    MINING_BOT_DEPOSIT_RADIUS, MINING_BOT_HIT_RADIUS, MINING_BOT_MAX_HP, MINING_BOT_MAX_SHIELD,
    MINING_BOT_REBUILD_DELAY_SECS, MINING_BOT_SPEED_PER_60HZ, MINING_HUB_HIT_RADIUS,
    MINING_HUB_TETHER_RADIUS, SavedSectorState, SavedSectorStructure, ShipyardRecipe,
    StructureKind, best_asteroid_grade_near, calculate_offscreen_ore_yield, calculate_raid_plan,
    can_place_outpost_structure, factory_stats, hub_bot_cap, mining_duration_secs,
    mining_hub_tier_stats, mining_hub_upgrade_cost, mining_trip_ore_yield, sector_asteroid_nodes,
    sector_is_contested_for_raids, sector_raid_threat_rate, sector_supports_outposts,
    structure_sell_refund_full, structure_stats,
};
use domain::models::{Faction, LaserAmmoType, Position};
use domain::movement::clamp_to_world_bounds;
use domain::sector::SectorId;

use crate::components::{
    AsteroidNode, Combatant, DefenseTurret, FireCooldown, FleetUnit, Health, MiningBot,
    MiningBotState, MiningHub, OutpostFactory, Position2D, RaiderTarget, Shield,
};
use crate::messages::{
    FactoryCycleCompletedMessage, OreDepositedMessage, OutpostRaidStartedMessage,
    OutpostStructureDestroyedMessage, OutpostStructurePlacedMessage, PlaceOutpostStructureMessage,
    SellOutpostStructureMessage, SetFactoryRecipeMessage, UpgradeMiningHubMessage,
};
use crate::resources::{
    ActiveSector, AmmoStock, FleetCommandState, NextAlienId, PersistentSectorData, PlayerLoadout,
    PlayerProgression, SectorRaidState, SectorRegistry, SimRng, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::fleet::{default_order_for_stance, spawn_fleet_unit};
use super::spawn_alien_entity;

const BACKGROUND_PROD_TICK_SECS: f32 = 5.0;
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
    ));
}

/// Restores all persisted structures for `sector_id` from [`SectorRegistry`] into the live ECS world.
pub(super) fn restore_sector_outposts(
    commands: &mut Commands,
    sector_id: SectorId,
    registry: &SectorRegistry,
) {
    if !sector_supports_outposts(sector_id) {
        return;
    }
    let Some(data) = registry.sectors.get(&sector_id) else {
        return;
    };
    for st in &data.structures {
        if st.hp <= 0.0 {
            continue;
        }
        let pos = to_bevy_vec2(st.position);
        match st.kind {
            StructureKind::MiningHub => {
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
                    Some(st.hp),
                    Some(st.shield),
                );
            }
        }
    }
}

/// Snapshots all surviving live `MiningHub`s, open-sector `DefenseTurret`s, and `OutpostFactory`s
/// into `registry` for `sector_id` and stamps `last_sim_elapsed_secs`.
pub(super) fn snapshot_active_sector_outposts<'a>(
    sector_id: SectorId,
    registry: &mut SectorRegistry,
    hubs: impl IntoIterator<Item = (&'a MiningHub, &'a Position2D, &'a Health, &'a Shield)>,
    turrets: impl IntoIterator<Item = (&'a DefenseTurret, &'a Position2D, &'a Health, &'a Shield)>,
    factories: impl IntoIterator<Item = (&'a OutpostFactory, &'a Position2D, &'a Health, &'a Shield)>,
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
            });
        }
    }
    structures.sort_by_key(|s| s.structure_id);

    registry.sectors.insert(
        sector_id,
        PersistentSectorData {
            structures,
            last_sim_elapsed_secs: registry.sim_elapsed_secs,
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
) -> Vec<SavedSectorState> {
    let mut merged = registry.clone();
    snapshot_active_sector_outposts(active_sector, &mut merged, hubs, turrets, factories);
    merged.to_saved_sector_states()
}

/// Advances [`SectorRegistry::sim_elapsed_secs`] in `FixedUpdate` (`SimSet::Input`).
pub fn tick_sector_registry_clock_system(
    time: Res<Time<Fixed>>,
    mut registry: ResMut<SectorRegistry>,
) {
    registry.sim_elapsed_secs += time.delta_secs();
}

#[derive(SystemParam)]
pub struct OutpostCommandMessages<'w, 's> {
    place: MessageReader<'w, 's, PlaceOutpostStructureMessage>,
    sell: MessageReader<'w, 's, SellOutpostStructureMessage>,
    upgrade: MessageReader<'w, 's, UpgradeMiningHubMessage>,
    set_recipe: MessageReader<'w, 's, SetFactoryRecipeMessage>,
    placed_writer: MessageWriter<'w, OutpostStructurePlacedMessage>,
}

/// Processes [`PlaceOutpostStructureMessage`], [`SellOutpostStructureMessage`],
/// [`UpgradeMiningHubMessage`], and [`SetFactoryRecipeMessage`] in `Update`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn process_outpost_commands_system(
    mut commands: Commands,
    active_sector: Res<ActiveSector>,
    mut progression: ResMut<PlayerProgression>,
    mut registry: ResMut<SectorRegistry>,
    mut msgs: OutpostCommandMessages,
    mut hubs_q: Query<
        (
            Entity,
            &mut MiningHub,
            &Position2D,
            &mut Health,
            &mut Shield,
        ),
        (Without<DefenseTurret>, Without<OutpostFactory>),
    >,
    turrets_q: Query<
        (Entity, &DefenseTurret, &Position2D, &Health, &Shield),
        (Without<MiningHub>, Without<OutpostFactory>),
    >,
    mut factories_q: Query<
        (Entity, &mut OutpostFactory, &Position2D, &Health, &Shield),
        (Without<MiningHub>, Without<DefenseTurret>),
    >,
    bots_q: Query<(Entity, &MiningBot)>,
) {
    let sector = active_sector.current;
    if !sector_supports_outposts(sector) {
        msgs.place.clear();
        msgs.sell.clear();
        msgs.upgrade.clear();
        msgs.set_recipe.clear();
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
/// `FleetShipyard`) in `SimSet::Ai`, pausing cleanly without wasting Ore when output is full.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn outpost_factory_production_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    loadout: Res<PlayerLoadout>,
    mut progression: ResMut<PlayerProgression>,
    mut ammo: ResMut<AmmoStock>,
    mut fleet_state: ResMut<FleetCommandState>,
    mut cycle_msgs: MessageWriter<FactoryCycleCompletedMessage>,
    hubs_q: Query<(&MiningHub, &Health), Without<OutpostFactory>>,
    fleet_q: Query<(&FleetUnit, &Health), (Without<MiningHub>, Without<OutpostFactory>)>,
    mut factories_q: Query<(&mut OutpostFactory, &Position2D, &Health), Without<MiningHub>>,
) {
    let dt = time.delta_secs();
    let max_cmd = hull_command_capacity(loadout.active_hull);
    let mut used_cmd: u32 = fleet_q
        .iter()
        .filter(|(_, hp)| !is_destroyed(hp.current))
        .map(|(u, _)| fleet_unit_stats(u.kind).command_cost)
        .sum();
    let mut active_fleet_count: usize = fleet_q
        .iter()
        .filter(|(_, hp)| !is_destroyed(hp.current))
        .count();

    let live_hub_ids: Vec<u64> = hubs_q
        .iter()
        .filter(|(_, hp)| !is_destroyed(hp.current))
        .map(|(h, _)| h.structure_id)
        .collect();

    for (mut factory, pos, hp) in &mut factories_q {
        if is_destroyed(hp.current) {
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
                let unit_kind = factory.shipyard_recipe.fleet_unit_kind();
                let unit_cmd = fleet_unit_stats(unit_kind).command_cost;
                (
                    factory.shipyard_recipe.ore_cost(),
                    factory.shipyard_recipe.cycle_secs(),
                    used_cmd.saturating_add(unit_cmd) <= max_cmd,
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
                let unit_cmd = fleet_unit_stats(unit_kind).command_cost;
                let spawn_pos = to_bevy_vec2(clamp_to_world_bounds(
                    from_bevy_vec2(pos.0 + Vec2::new(56.0, 0.0)),
                    config.world_bounds(),
                ));
                let order = default_order_for_stance(fleet_state.default_stance, spawn_pos);
                spawn_fleet_unit(
                    &mut commands,
                    &mut fleet_state,
                    unit_kind,
                    spawn_pos,
                    0.0,
                    active_fleet_count,
                    order,
                    None,
                    None,
                );
                used_cmd = used_cmd.saturating_add(unit_cmd);
                active_fleet_count += 1;
                format!("BUILT: {}", factory.shipyard_recipe.short_label())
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

/// Periodic 5-second background production tick over all *non-active* sectors in
/// [`SectorRegistry`], awarding deterministic off-screen Ore from Mining Hubs and running
/// off-screen `ScrapSmelter` & `MunitionsForge` cycles.
#[allow(clippy::too_many_arguments)]
pub fn background_sector_production_system(
    time: Res<Time<Fixed>>,
    active_sector: Res<ActiveSector>,
    mut registry: ResMut<SectorRegistry>,
    mut progression: ResMut<PlayerProgression>,
    mut ammo: ResMut<AmmoStock>,
    mut ore_msgs: MessageWriter<OreDepositedMessage>,
    mut factory_msgs: MessageWriter<FactoryCycleCompletedMessage>,
) {
    registry.background_prod_accumulator += time.delta_secs();
    if registry.background_prod_accumulator < BACKGROUND_PROD_TICK_SECS {
        return;
    }
    registry.background_prod_accumulator -= BACKGROUND_PROD_TICK_SECS;

    let now_elapsed = registry.sim_elapsed_secs;
    let active = active_sector.current;

    let mut pending_factories: Vec<(u64, FactoryKind, ForgeRecipe, Vec2, f32)> = Vec::new();

    for (&sector_id, data) in &mut registry.sectors {
        if sector_id == active || !sector_supports_outposts(sector_id) {
            continue;
        }
        let elapsed = (now_elapsed - data.last_sim_elapsed_secs).max(0.0);
        data.last_sim_elapsed_secs = now_elapsed;
        if elapsed <= 0.0 || data.structures.is_empty() {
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
                StructureKind::Factory(
                    fkind @ (FactoryKind::ScrapSmelter | FactoryKind::MunitionsForge),
                ) => {
                    let has_power = if st.parent_hub_id > 0 {
                        live_hub_ids.contains(&st.parent_hub_id)
                    } else {
                        !live_hub_ids.is_empty()
                    };
                    if has_power {
                        pending_factories.push((
                            st.structure_id,
                            fkind,
                            st.forge_recipe,
                            to_bevy_vec2(st.position),
                            elapsed,
                        ));
                    }
                }
                _ => {}
            }
        }
    }

    for (structure_id, fkind, forge_recipe, pos, elapsed) in pending_factories {
        let stats = factory_stats(fkind);
        let progress = registry
            .offscreen_factory_progress
            .entry(structure_id)
            .or_insert(0.0);
        *progress += elapsed / stats.cycle_secs.max(0.1);

        while *progress >= 1.0 {
            if progression.ore < stats.ore_per_cycle {
                *progress = progress.min(0.99);
                break;
            }
            if fkind == FactoryKind::MunitionsForge
                && ammo.is_pack_full(forge_recipe.ammo_pack_kind())
            {
                *progress = progress.min(0.99);
                break;
            }
            *progress -= 1.0;
            progression.ore -= stats.ore_per_cycle;

            let summary = match fkind {
                FactoryKind::ScrapSmelter => {
                    progression.credits = progression
                        .credits
                        .saturating_add(stats.smelter_credits_output);
                    progression.scrap =
                        progression.scrap.saturating_add(stats.smelter_scrap_output);
                    format!("+{} SCRAP", stats.smelter_scrap_output)
                }
                FactoryKind::MunitionsForge => apply_forge_recipe_output(&mut ammo, forge_recipe),
                FactoryKind::FleetShipyard => String::new(),
            };
            factory_msgs.write(FactoryCycleCompletedMessage {
                kind: fkind,
                pos,
                summary,
                from_offscreen: true,
            });
        }
    }
}

/// Builds raid threat in contested open sectors (`AmberBelt`, `CrimsonRift`) while the player is
/// present with at least one `MiningHub`, and spawns a raiding squad marching toward the outpost
/// when threat reaches `100.0`.
#[allow(clippy::too_many_arguments)]
pub fn sector_base_raid_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    mut rng: ResMut<SimRng>,
    mut next_alien_id: ResMut<NextAlienId>,
    mut raid_state: ResMut<SectorRaidState>,
    mut raid_msgs: MessageWriter<OutpostRaidStartedMessage>,
    hubs_q: Query<(&Position2D, &Health), With<MiningHub>>,
    factories_q: Query<&Health, (With<OutpostFactory>, Without<MiningHub>)>,
) {
    let sector = active_sector.current;
    if !sector_is_contested_for_raids(sector) {
        return;
    }

    let live_hubs: Vec<Vec2> = hubs_q
        .iter()
        .filter(|(_, hp)| !is_destroyed(hp.current))
        .map(|(p, _)| p.0)
        .collect();
    if live_hubs.is_empty() {
        return;
    }

    let factory_count = factories_q
        .iter()
        .filter(|hp| !is_destroyed(hp.current))
        .count();
    let rate = sector_raid_threat_rate(sector, live_hubs.len(), factory_count);
    let dt = time.delta_secs();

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

    if !triggered {
        return;
    }

    let target_pos = live_hubs[(rng.next_u64() as usize) % live_hubs.len()];
    let plan = calculate_raid_plan(sector, live_hubs.len() + factory_count, raid_level);
    if plan.enemies.is_empty() {
        return;
    }

    // Spawn raiders along the nearest sector edge to target_pos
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
}

/// Despawns destroyed [`MiningHub`] and [`OutpostFactory`] entities in `SimSet::Combat`, removes
/// them from [`SectorRegistry`], and emits [`OutpostStructureDestroyedMessage`].
#[allow(clippy::type_complexity)]
pub fn outpost_destruction_system(
    mut commands: Commands,
    active_sector: Res<ActiveSector>,
    mut registry: ResMut<SectorRegistry>,
    mut destroyed_writer: MessageWriter<OutpostStructureDestroyedMessage>,
    hubs_q: Query<(Entity, &MiningHub, &Position2D, &Health), Without<OutpostFactory>>,
    factories_q: Query<(Entity, &OutpostFactory, &Position2D, &Health), Without<MiningHub>>,
) {
    for (entity, hub, pos, hp) in &hubs_q {
        if is_destroyed(hp.current) {
            registry.remove_structure(active_sector.current, hub.structure_id);
            destroyed_writer.write(OutpostStructureDestroyedMessage {
                kind: StructureKind::MiningHub,
                position: pos.0,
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
