//! Active-sector autonomous Mining Bot harvesting loops (using reusable `Local` scratch buffers)
//! and active-sector modular OutpostFactory production.

use std::collections::HashMap;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::fleet::{FleetAssignment, MAX_SECTOR_FLEET_UNITS};
use domain::industry::{
    AsteroidGrade, FactoryCycleInput, FactoryKind, ForgeRecipe, MINING_BOT_ASTEROID_RIM_PADDING,
    MINING_BOT_DEPOSIT_RADIUS, MINING_BOT_REBUILD_DELAY_SECS, MINING_BOT_SPEED_PER_60HZ,
    ShipyardOutputMode, factory_has_power, factory_stats, hub_bot_cap, mining_duration_secs,
    mining_trip_ore_yield_with_bonus, step_factory_cycle,
};
use domain::models::LaserAmmoType;
use domain::movement::clamp_to_world_bounds;

use crate::components::{
    AsteroidNode, FleetOrder, FleetUnit, Health, MiningBot, MiningBotState, MiningHub,
    OutpostFactory, Position2D,
};
use crate::messages::{FactoryCycleCompletedMessage, OreDepositedMessage};
use crate::resources::{
    ActiveSector, AmmoStock, ConquestState, EmpireReserveState, FleetCommandState,
    FleetTransitRegistry, PlayerProgression, SectorRegistry, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::super::fleet::{FleetSpawnParams, spawn_fleet_unit};
use super::count_total_empire_supply_and_cap;
use super::spawns::spawn_mining_bot;

const BOT_ARRIVAL_THRESHOLD_PX: f32 = 10.0;

#[derive(Clone, Copy)]
struct AsteroidSnapshot {
    node_id: u32,
    pos: Vec2,
    radius: f32,
    grade: AsteroidGrade,
}

#[derive(Clone, Copy)]
struct HubSnapshot {
    pos: Vec2,
    tier: u8,
    tether_radius: f32,
}

/// Reusable per-system scratch buffers avoiding 60 Hz allocations in [`mining_hub_and_bots_system`].
#[derive(Default)]
pub struct MiningBotScratch {
    asteroids: Vec<AsteroidSnapshot>,
    live_hubs: HashMap<u64, HubSnapshot>,
    bot_counts: HashMap<u64, usize>,
    in_range: Vec<AsteroidSnapshot>,
}

type MiningAsteroidsQuery<'w, 's> = Query<
    'w,
    's,
    (&'static AsteroidNode, &'static Position2D),
    (Without<MiningBot>, Without<MiningHub>),
>;
type MiningHubsQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut MiningHub, &'static Position2D, &'static Health),
    (Without<MiningBot>, Without<AsteroidNode>),
>;
type MiningBotsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut MiningBot,
        &'static mut Position2D,
        &'static Health,
    ),
    (Without<MiningHub>, Without<AsteroidNode>),
>;

#[derive(SystemParam)]
pub struct MiningBotQueries<'w, 's> {
    asteroids: MiningAsteroidsQuery<'w, 's>,
    hubs: MiningHubsQuery<'w, 's>,
    bots: MiningBotsQuery<'w, 's>,
}

#[derive(SystemParam)]
pub struct MiningBotResources<'w> {
    time: Res<'w, Time<Fixed>>,
    active_sector: Res<'w, ActiveSector>,
    conquest_state: Res<'w, ConquestState>,
    progression: ResMut<'w, PlayerProgression>,
    ore_msgs: MessageWriter<'w, OreDepositedMessage>,
}

/// Steps autonomous [`MiningBot`] harvesting loops and parent [`MiningHub`] bot rebuild timers
/// in `SimSet::Ai`.
pub fn mining_hub_and_bots_system(
    mut commands: Commands,
    mut res: MiningBotResources,
    mut q: MiningBotQueries,
    mut scratch: Local<MiningBotScratch>,
) {
    let time = &res.time;
    let active_sector = &res.active_sector;
    let conquest_state = &res.conquest_state;
    let progression = &mut res.progression;
    let ore_msgs = &mut res.ore_msgs;
    let dt = time.delta_secs();
    let bot_step = MINING_BOT_SPEED_PER_60HZ * 60.0 * dt;
    let ore_bonus_mult = conquest_state.mining_bonus_mult(active_sector.current);

    let scratch = &mut *scratch;
    scratch.asteroids.clear();
    scratch.live_hubs.clear();
    scratch.bot_counts.clear();

    for (node, pos) in &q.asteroids {
        scratch.asteroids.push(AsteroidSnapshot {
            node_id: node.node_id,
            pos: pos.0,
            radius: node.radius,
            grade: node.grade,
        });
    }

    for (hub, pos, hp) in &q.hubs {
        if !is_destroyed(hp.current) {
            scratch.live_hubs.insert(
                hub.structure_id,
                HubSnapshot {
                    pos: pos.0,
                    tier: hub.tier,
                    tether_radius: hub.tether_radius,
                },
            );
        }
    }

    for (bot_entity, mut bot, mut pos, hp) in &mut q.bots {
        if is_destroyed(hp.current) {
            continue;
        }
        let Some(&hub) = scratch.live_hubs.get(&bot.hub_structure_id) else {
            commands.entity(bot_entity).despawn();
            continue;
        };
        let slot_in_hub = {
            let count = scratch.bot_counts.entry(bot.hub_structure_id).or_insert(0);
            let idx = *count;
            *count += 1;
            idx
        };

        scratch.in_range.clear();
        let tether_sq = hub.tether_radius * hub.tether_radius;
        for &a in &scratch.asteroids {
            if a.pos.distance_squared(hub.pos) <= tether_sq {
                scratch.in_range.push(a);
            }
        }

        match bot.state {
            MiningBotState::MovingToAsteroid => {
                if scratch.in_range.is_empty() {
                    continue;
                }
                let target_asteroid = bot
                    .target_asteroid_id
                    .and_then(|id| scratch.in_range.iter().copied().find(|a| a.node_id == id))
                    .unwrap_or_else(|| {
                        let pick = scratch.in_range[slot_in_hub % scratch.in_range.len()];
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
                    .and_then(|id| scratch.in_range.iter().copied().find(|a| a.node_id == id));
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
                    bot.cargo_ore =
                        mining_trip_ore_yield_with_bonus(hub.tier, asteroid.grade, ore_bonus_mult);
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
                        });
                        bot.cargo_ore = 0;
                    }
                    if !scratch.in_range.is_empty() {
                        let next_idx = bot
                            .target_asteroid_id
                            .and_then(|id| scratch.in_range.iter().position(|a| a.node_id == id))
                            .map_or(slot_in_hub % scratch.in_range.len(), |idx| {
                                (idx + 1) % scratch.in_range.len()
                            });
                        bot.target_asteroid_id = Some(scratch.in_range[next_idx].node_id);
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

    for (mut hub, pos, hp) in &mut q.hubs {
        if is_destroyed(hp.current) {
            continue;
        }
        let cap = hub_bot_cap(hub.tier);
        let live_count = scratch
            .bot_counts
            .get(&hub.structure_id)
            .copied()
            .unwrap_or(0);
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

pub(super) fn apply_forge_recipe_output(ammo: &mut AmmoStock, recipe: ForgeRecipe) -> String {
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

#[derive(SystemParam)]
pub struct ActiveFactoryResources<'w> {
    active_sector: Res<'w, ActiveSector>,
    conquest_state: Res<'w, ConquestState>,
    config: Res<'w, WorldConfig>,
    registry: Res<'w, SectorRegistry>,
    transit_registry: Res<'w, FleetTransitRegistry>,
    reserve_state: ResMut<'w, EmpireReserveState>,
    progression: ResMut<'w, PlayerProgression>,
    ammo: ResMut<'w, AmmoStock>,
    fleet_state: ResMut<'w, FleetCommandState>,
}

type ActiveFactoryHubsQuery<'w, 's> =
    Query<'w, 's, (&'static MiningHub, &'static Health), Without<OutpostFactory>>;
type ActiveFactoryFleetQuery<'w, 's> = Query<
    'w,
    's,
    (&'static FleetUnit, &'static Health),
    (Without<MiningHub>, Without<OutpostFactory>),
>;
type ActiveFactoriesMutQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut OutpostFactory,
        &'static Position2D,
        &'static Health,
    ),
    Without<MiningHub>,
>;

/// Reusable scratch buffer avoiding 60 Hz heap allocations in [`outpost_factory_production_system`].
#[derive(Default)]
pub struct ActiveFactoryScratch {
    live_hub_ids: Vec<u64>,
}

#[derive(SystemParam)]
pub struct ActiveFactoryQueries<'w, 's> {
    hubs_q: ActiveFactoryHubsQuery<'w, 's>,
    fleet_q: ActiveFactoryFleetQuery<'w, 's>,
    factories_q: ActiveFactoriesMutQuery<'w, 's>,
}

/// Steps all active-sector [`OutpostFactory`] production cycles (`ScrapSmelter`, `MunitionsForge`,
/// `FleetShipyard`) in `SimSet::Ai`, pausing cleanly without wasting Ore when paused, at global
/// supply cap, or when output is full.
pub fn outpost_factory_production_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut res: ActiveFactoryResources,
    mut cycle_msgs: MessageWriter<FactoryCycleCompletedMessage>,
    q: ActiveFactoryQueries,
    mut scratch: Local<ActiveFactoryScratch>,
) {
    let ActiveFactoryQueries {
        hubs_q,
        fleet_q,
        mut factories_q,
    } = q;
    if factories_q.is_empty() {
        return;
    }

    let dt = time.delta_secs();
    let mut sector_fleet_count: usize = fleet_q
        .iter()
        .filter(|(_, hp)| !is_destroyed(hp.current))
        .count();

    scratch.live_hub_ids.clear();
    for (h, hp) in &hubs_q {
        if !is_destroyed(hp.current) {
            scratch.live_hub_ids.push(h.structure_id);
        }
    }

    let (mut total_empire_ships, global_supply_cap) = count_total_empire_supply_and_cap(
        res.active_sector.current,
        sector_fleet_count,
        scratch.live_hub_ids.len(),
        &res.registry,
        &res.transit_registry,
        &res.reserve_state,
        res.conquest_state.liberated_count(),
    );

    for (mut factory, pos, hp) in &mut factories_q {
        if is_destroyed(hp.current) {
            continue;
        }
        let is_paused = factory.paused
            || (factory.kind == FactoryKind::FleetShipyard
                && res.reserve_state.shipyards_globally_paused);
        let has_power = factory_has_power(factory.parent_hub_id, &scratch.live_hub_ids);
        let has_capacity = match factory.kind {
            FactoryKind::ScrapSmelter => true,
            FactoryKind::MunitionsForge => {
                !res.ammo.is_pack_full(factory.forge_recipe.ammo_pack_kind())
            }
            FactoryKind::FleetShipyard => {
                let under_global_cap = total_empire_ships < global_supply_cap;
                let mode_has_space = match factory.output_mode {
                    ShipyardOutputMode::Reserve => true,
                    ShipyardOutputMode::LocalGarrison => {
                        sector_fleet_count < MAX_SECTOR_FLEET_UNITS
                    }
                };
                under_global_cap && mode_has_space
            }
        };

        let step = step_factory_cycle(FactoryCycleInput {
            kind: factory.kind,
            shipyard_recipe: factory.shipyard_recipe,
            current_progress: factory.cycle_progress,
            dt_secs: dt,
            has_power,
            paused: is_paused,
            available_ore: res.progression.ore,
            has_output_capacity: has_capacity,
        });
        factory.cycle_progress = step.next_progress;
        if step.completed_cycles == 0 {
            continue;
        }

        res.progression.ore = res.progression.ore.saturating_sub(step.ore_consumed);
        let fstats = factory_stats(factory.kind);

        for _ in 0..step.completed_cycles {
            let summary = match factory.kind {
                FactoryKind::ScrapSmelter => {
                    res.progression.credits = res
                        .progression
                        .credits
                        .saturating_add(fstats.smelter_credits_output);
                    res.progression.scrap = res
                        .progression
                        .scrap
                        .saturating_add(fstats.smelter_scrap_output);
                    format!("+{} SCRAP", fstats.smelter_scrap_output)
                }
                FactoryKind::MunitionsForge => {
                    apply_forge_recipe_output(&mut res.ammo, factory.forge_recipe)
                }
                FactoryKind::FleetShipyard => {
                    let unit_kind = factory.shipyard_recipe.fleet_unit_kind();
                    match factory.output_mode {
                        ShipyardOutputMode::Reserve => {
                            res.reserve_state.pool.add(unit_kind, 1);
                            total_empire_ships += 1;
                            format!("RESERVE: {}", factory.shipyard_recipe.short_label())
                        }
                        ShipyardOutputMode::LocalGarrison => {
                            let spawn_pos = to_bevy_vec2(clamp_to_world_bounds(
                                from_bevy_vec2(pos.0 + Vec2::new(56.0, 0.0)),
                                res.config.world_bounds(),
                            ));
                            spawn_fleet_unit(
                                &mut commands,
                                &mut res.fleet_state,
                                FleetSpawnParams {
                                    kind: unit_kind,
                                    pos: spawn_pos,
                                    heading: 0.0,
                                    slot_index: sector_fleet_count,
                                    order: FleetOrder::EscortFlagship,
                                    assignment: FleetAssignment::Garrison {
                                        sector: res.active_sector.current,
                                        hub_id: factory.parent_hub_id,
                                    },
                                    hp_override: None,
                                    shield_override: None,
                                },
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
}
