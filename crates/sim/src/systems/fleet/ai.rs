//! High-throughput 200+ unit fleet AI: boid-flocking, RTS order execution, garrison
//! patrol/intercept, Sector Sweep hunting, weapon firing, and Aegis shield-tether support.
//!
//! Uses `Local<FleetAiScratch>` reusable buffers, `SpatialIndex` queries (no `O(S*E)` or `O(F^2)`
//! scans), and in-place `AlliedShieldTether` mutation to avoid structural archetype churn at 60 Hz.

use std::collections::HashMap;

use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::defense::fleet_damage_mult;
use domain::fleet::{
    FleetAssignment, FleetUnitKind, MAX_BOID_NEIGHBORS, calculate_boid_separation,
    calculate_escort_slot_position, calculate_fleet_move_velocity, fleet_unit_stats,
};
use domain::models::{Faction, LaserAmmoType, Position, Rect};
use domain::movement::clamp_to_world_bounds;

use crate::components::{
    AimState, AlliedShieldTether, Boss, BossShieldPylon, Combatant, FireCooldown, FleetOrder,
    FleetUnit, Health, LaserProjectile, MiningHub, Position2D, SectorScoped, Shield,
    StrongholdCore, StrongholdShieldPylon,
};
use crate::resources::{DefenseWaveState, FleetCommandState, SpatialIndex, WorldConfig};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::ai_goals::{GoalContext, resolve_garrison_goal, resolve_order_goal, resolve_sweep_goal};
use super::{FLEET_ARRIVAL_RADIUS, FLEET_ENGAGE_SCAN_RANGE, FLEET_SEPARATION_RADIUS};

pub(super) struct FleetAiSnapshot {
    pub entity: Entity,
    pub id: u64,
    pub kind: FleetUnitKind,
    pub pos: Vec2,
    pub heading: f32,
    pub order: FleetOrder,
    pub assignment: FleetAssignment,
    pub slot_index: usize,
    pub sweep_patrol_index: usize,
    pub fire_cd: f32,
    pub had_tether: bool,
}

type MovementUpdate = (Entity, Vec2, f32, FleetOrder, usize, usize, f32);

/// Reusable per-system scratch buffers eliminating 60 Hz heap allocations in [`fleet_ai_system`].
#[derive(Default)]
pub struct FleetAiScratch {
    live_hubs: HashMap<u64, Vec2>,
    /// Up to 6 quadrant-bucketed live enemy samples (`O(1)` fallback for SectorSweep hunters).
    sector_enemy_samples: [Option<(Entity, Vec2)>; 6],
    /// First live combat sweeper position (`O(1)` fallback for out-of-range Aegis support drones).
    fallback_sweep_combat_pos: Option<Vec2>,
    snapshots: Vec<FleetAiSnapshot>,
    nearby: Vec<Entity>,
    neighbor_positions: Vec<Position>,
    movement_updates: Vec<MovementUpdate>,
    projectiles_to_spawn: Vec<(Vec2, LaserProjectile)>,
    heal_ops: Vec<(Entity, f32)>,
    tether_updates: Vec<(Entity, Option<(Entity, Vec2)>)>,
}

impl FleetAiScratch {
    fn clear_for_tick(&mut self) {
        self.live_hubs.clear();
        self.sector_enemy_samples = [None; 6];
        self.fallback_sweep_combat_pos = None;
        self.snapshots.clear();
        self.nearby.clear();
        self.neighbor_positions.clear();
        self.movement_updates.clear();
        self.projectiles_to_spawn.clear();
        self.heal_ops.clear();
        self.tether_updates.clear();
    }
}

type FleetStrongholdTags = (
    Option<&'static StrongholdCore>,
    Option<&'static StrongholdShieldPylon>,
);

type FleetCombatantRow = (
    Entity,
    &'static Combatant,
    &'static mut Position2D,
    &'static Health,
    &'static mut Shield,
    Option<&'static AimState>,
    Option<&'static mut FleetUnit>,
    Option<&'static mut FireCooldown>,
    Option<&'static mut AlliedShieldTether>,
    Option<&'static MiningHub>,
    Option<&'static Boss>,
    Option<&'static BossShieldPylon>,
    FleetStrongholdTags,
);

pub(super) type FleetCombatantsQuery<'w, 's> = Query<'w, 's, FleetCombatantRow>;

#[inline]
fn enemy_quadrant_bucket(pos: Vec2, rect: Rect) -> usize {
    let nx = ((pos.x - rect.x) / rect.width.max(1.0)).clamp(0.0, 0.999);
    let ny = ((pos.y - rect.y) / rect.height.max(1.0)).clamp(0.0, 0.999);
    let col = (nx * 3.0) as usize;
    let row = (ny * 2.0) as usize;
    (row * 3 + col).min(5)
}

pub(super) fn find_nearest_hostile_in_radius(
    origin: Vec2,
    radius: f32,
    spatial_index: &SpatialIndex,
    combatants_q: &FleetCombatantsQuery,
    nearby: &mut Vec<Entity>,
) -> Option<(Entity, Vec2, f32)> {
    let radius_sq = radius * radius;
    spatial_index.query_radius(origin, radius, nearby);
    let mut best_pylon: Option<(Entity, Vec2, f32)> = None;
    let mut best_other: Option<(Entity, Vec2, f32)> = None;
    for &cand in nearby.iter() {
        if let Ok((
            _,
            cand_c,
            cand_pos,
            cand_hp,
            _,
            _,
            _,
            _,
            _,
            _,
            boss,
            pylon,
            (sh_core, sh_pylon),
        )) = combatants_q.get(cand)
            && cand_c.is_targetable
            && !is_destroyed(cand_hp.current)
            && !boss.is_some_and(Boss::is_invulnerable)
            && !sh_core.is_some_and(StrongholdCore::is_invulnerable)
            && Faction::Player.is_hostile_to(cand_c.faction)
        {
            let dist_sq = origin.distance_squared(cand_pos.0);
            if dist_sq <= radius_sq {
                if pylon.is_some() || sh_pylon.is_some() {
                    if best_pylon.is_none_or(|(_, _, best_sq)| dist_sq < best_sq) {
                        best_pylon = Some((cand, cand_pos.0, dist_sq));
                    }
                } else if best_other.is_none_or(|(_, _, best_sq)| dist_sq < best_sq) {
                    best_other = Some((cand, cand_pos.0, dist_sq));
                }
            }
        }
    }
    best_pylon
        .or(best_other)
        .map(|(e, p, d_sq)| (e, p, d_sq.sqrt()))
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct FleetAiResources<'w> {
    time: Res<'w, Time<Fixed>>,
    config: Res<'w, WorldConfig>,
    defense_state: Res<'w, DefenseWaveState>,
    fleet_state: Res<'w, FleetCommandState>,
    spatial_index: Res<'w, SpatialIndex>,
}

/// Boid-flocking, order execution, garrison patrol/intercept, weapon firing, and Aegis shield-tether AI
/// for all [`FleetUnit`]s. Reuses [`SpatialIndex`] and `Local<FleetAiScratch>` buffers for allocation-free
/// `O(1)` local neighbor & hostile queries with neighbor checks strictly bounded to [`MAX_BOID_NEIGHBORS`].
pub fn fleet_ai_system(
    mut commands: Commands,
    res: FleetAiResources,
    mut combatants_q: FleetCombatantsQuery,
    mut scratch: Local<FleetAiScratch>,
) {
    let FleetAiResources {
        time,
        config,
        defense_state,
        fleet_state,
        spatial_index,
    } = res;
    let dt = time.delta_secs();
    let elapsed = time.elapsed_secs();
    let frame_scale = dt * 60.0;
    let fleet_dmg_mult = fleet_damage_mult(defense_state.has_mastery());
    let bounds = config.world_bounds();
    let world_rect = Rect::new(
        bounds.min_x,
        bounds.min_y,
        bounds.max_x - bounds.min_x,
        bounds.max_y - bounds.min_y,
    );

    scratch.clear_for_tick();
    let scratch = &mut *scratch;

    let mut flagship_pos = Vec2::ZERO;
    let mut flagship_angle = 0.0f32;

    // Single pass over combatants: gather flagship, live hubs, 6-quadrant enemy samples, and fleet snapshots
    for (entity, c, pos, hp, _, aim, unit, cd, tether, hub, boss, _, (sh_core, _)) in &combatants_q
    {
        if let Some(a) = aim {
            flagship_pos = pos.0;
            flagship_angle = a.angle;
        }
        if is_destroyed(hp.current) {
            continue;
        }
        if let Some(h) = hub {
            scratch.live_hubs.insert(h.structure_id, pos.0);
        }
        if c.is_targetable
            && !boss.is_some_and(Boss::is_invulnerable)
            && !sh_core.is_some_and(StrongholdCore::is_invulnerable)
            && Faction::Player.is_hostile_to(c.faction)
        {
            let bucket = enemy_quadrant_bucket(pos.0, world_rect);
            if scratch.sector_enemy_samples[bucket].is_none() {
                scratch.sector_enemy_samples[bucket] = Some((entity, pos.0));
            }
        }
        if let Some(u) = unit {
            if scratch.fallback_sweep_combat_pos.is_none()
                && matches!(u.assignment, FleetAssignment::SectorSweep { .. })
                && fleet_unit_stats(u.kind).shield_heal_rate == 0.0
            {
                scratch.fallback_sweep_combat_pos = Some(pos.0);
            }
            scratch.snapshots.push(FleetAiSnapshot {
                entity,
                id: u.id,
                kind: u.kind,
                pos: pos.0,
                heading: u.heading,
                order: u.order,
                assignment: u.assignment,
                slot_index: u.slot_index,
                sweep_patrol_index: u.sweep_patrol_index,
                fire_cd: cd.map_or(0.0, |c| c.0),
                had_tether: tether.is_some(),
            });
        }
    }

    if scratch.snapshots.is_empty() {
        return;
    }

    scratch
        .snapshots
        .sort_by_key(|s| (s.slot_index, s.entity.to_bits()));
    let total_wing_units = scratch
        .snapshots
        .iter()
        .filter(|s| s.assignment == FleetAssignment::FlagshipWing)
        .count()
        .max(1);
    let mut wing_slot = 0usize;
    for (idx, snap) in scratch.snapshots.iter_mut().enumerate() {
        if snap.assignment == FleetAssignment::FlagshipWing {
            snap.slot_index = wing_slot;
            wing_slot += 1;
        } else {
            snap.slot_index = idx;
        }
    }

    let goal_ctx = GoalContext {
        world_rect,
        elapsed,
        default_stance: fleet_state.default_stance,
        live_hubs: &scratch.live_hubs,
        enemy_samples: &scratch.sector_enemy_samples,
        fallback_combat_pos: scratch.fallback_sweep_combat_pos,
        spatial_index: &spatial_index,
        combatants_q: &combatants_q,
    };

    for snap in &scratch.snapshots {
        let stats = fleet_unit_stats(snap.kind);
        let is_support = stats.shield_heal_rate > 0.0;
        let mut next_order = snap.order;
        let mut next_patrol_index = snap.sweep_patrol_index;
        let mut next_cd = (snap.fire_cd - dt).max(0.0);

        // 1. Gather up to MAX_BOID_NEIGHBORS nearby allied positions via SpatialIndex
        spatial_index.query_radius(snap.pos, FLEET_SEPARATION_RADIUS, &mut scratch.nearby);
        scratch.neighbor_positions.clear();
        for &cand in &scratch.nearby {
            if cand == snap.entity {
                continue;
            }
            if let Ok((_, cand_c, cand_pos, cand_hp, ..)) = combatants_q.get(cand)
                && cand_c.is_targetable
                && !is_destroyed(cand_hp.current)
                && cand_c.faction == Faction::Player
            {
                scratch.neighbor_positions.push(from_bevy_vec2(cand_pos.0));
                if scratch.neighbor_positions.len() >= MAX_BOID_NEIGHBORS {
                    break;
                }
            }
        }
        let separation = calculate_boid_separation(
            from_bevy_vec2(snap.pos),
            &scratch.neighbor_positions,
            FLEET_SEPARATION_RADIUS,
        );

        // 2. Find nearest hostile within weapon/engage scan range (for combat units)
        let nearest_hostile = if is_support {
            None
        } else {
            let scan_radius = stats.range.max(FLEET_ENGAGE_SCAN_RANGE);
            find_nearest_hostile_in_radius(
                snap.pos,
                scan_radius,
                &spatial_index,
                &combatants_q,
                &mut scratch.nearby,
            )
        };

        // 3. Determine movement goal & active combat target from FleetAssignment + FleetOrder
        let escort_slot = to_bevy_vec2(calculate_escort_slot_position(
            from_bevy_vec2(flagship_pos),
            flagship_angle,
            snap.slot_index,
            total_wing_units,
        ));
        let mut combat_target: Option<(Entity, Vec2, f32)> = None;
        let has_explicit_override = matches!(
            snap.order,
            FleetOrder::MoveTo(_) | FleetOrder::AttackMove(_) | FleetOrder::FocusTarget(_)
        );

        let goal_pos = if matches!(snap.assignment, FleetAssignment::SectorSweep { .. })
            && !has_explicit_override
        {
            resolve_sweep_goal(
                snap,
                stats,
                nearest_hostile,
                &goal_ctx,
                &mut scratch.nearby,
                &mut next_patrol_index,
                &mut combat_target,
            )
        } else if let FleetAssignment::Garrison { hub_id, .. } = snap.assignment
            && !has_explicit_override
        {
            resolve_garrison_goal(
                snap,
                hub_id,
                stats,
                nearest_hostile,
                &goal_ctx,
                &mut scratch.nearby,
                &mut combat_target,
            )
        } else {
            resolve_order_goal(
                snap,
                stats,
                escort_slot,
                nearest_hostile,
                &goal_ctx,
                &mut next_order,
                &mut combat_target,
            )
        };

        // 4. Compute boid-blended velocity & clamp to world bounds
        let step_speed = stats.speed * frame_scale;
        let vel = calculate_fleet_move_velocity(
            from_bevy_vec2(snap.pos),
            from_bevy_vec2(goal_pos),
            separation,
            step_speed,
            FLEET_ARRIVAL_RADIUS,
        );
        let next_pos = to_bevy_vec2(clamp_to_world_bounds(
            Position::new(snap.pos.x + vel.dx, snap.pos.y + vel.dy),
            bounds,
        ));

        let mut next_heading = snap.heading;
        if let Some((_, t_pos, _)) = combat_target {
            let to_target = t_pos - next_pos;
            if to_target.length_squared() > 1e-4 {
                next_heading = to_target.y.atan2(to_target.x);
            }
        } else if vel.dx * vel.dx + vel.dy * vel.dy > 1e-4 {
            next_heading = vel.dy.atan2(vel.dx);
        }

        // 5. Combat firing (VanguardInterceptor & SiegeFrigate)
        if !is_support
            && next_cd <= 0.0
            && let Some((_, t_pos, _)) = combat_target
        {
            let delta = t_pos - next_pos;
            let fire_angle = delta.y.atan2(delta.x);
            let (ammo_type, proj_speed) = match snap.kind {
                FleetUnitKind::VanguardInterceptor => (LaserAmmoType::Cryo, config.laser_speed),
                FleetUnitKind::SiegeFrigate => (LaserAmmoType::Plasma, config.laser_speed * 1.25),
                FleetUnitKind::AegisSupportDrone => (LaserAmmoType::Cryo, config.laser_speed),
            };
            let muzzle =
                next_pos + Vec2::new(fire_angle.cos(), fire_angle.sin()) * stats.hit_radius;
            scratch.projectiles_to_spawn.push((
                muzzle,
                LaserProjectile {
                    faction: Faction::Player,
                    owner_entity: Some(snap.entity),
                    ammo_type,
                    angle: fire_angle,
                    speed: proj_speed,
                    traveled: 0.0,
                    max_range: stats.range + 80.0,
                    damage: stats.damage * fleet_dmg_mult,
                    is_mortar: false,
                    splash_radius: 0.0,
                },
            ));
            next_cd = stats.fire_delay_secs;
        }

        // 6. Support Shield Tether (AegisSupportDrone)
        if is_support {
            spatial_index.query_radius(next_pos, stats.range, &mut scratch.nearby);
            let mut best_ally: Option<(Entity, Vec2, f32)> = None;
            for &cand in &scratch.nearby {
                if cand == snap.entity {
                    continue;
                }
                if let Ok((_, cand_c, cand_pos, cand_hp, cand_sh, ..)) = combatants_q.get(cand)
                    && cand_c.is_targetable
                    && !is_destroyed(cand_hp.current)
                    && cand_c.faction == Faction::Player
                    && cand_sh.max > 0.0
                    && cand_sh.current < cand_sh.max
                    && next_pos.distance(cand_pos.0) <= stats.range
                {
                    let ratio = cand_sh.current / cand_sh.max;
                    if best_ally.is_none_or(|(_, _, best_r)| ratio < best_r) {
                        best_ally = Some((cand, cand_pos.0, ratio));
                    }
                }
            }

            if let Some((ally_entity, ally_pos, _)) = best_ally {
                scratch
                    .heal_ops
                    .push((ally_entity, stats.shield_heal_rate * dt));
                scratch
                    .tether_updates
                    .push((snap.entity, Some((ally_entity, ally_pos))));
                let to_ally = ally_pos - next_pos;
                if to_ally.length_squared() > 1e-4 {
                    next_heading = to_ally.y.atan2(to_ally.x);
                }
            } else if snap.had_tether {
                scratch.tether_updates.push((snap.entity, None));
            }
        }

        scratch.movement_updates.push((
            snap.entity,
            next_pos,
            next_heading,
            next_order,
            snap.slot_index,
            next_patrol_index,
            next_cd,
        ));
    }

    // Apply movement, heading, order, slot_index, sweep_patrol_index, and fire cooldown updates
    for &(entity, next_pos, next_heading, next_order, slot_index, sweep_patrol_index, next_cd) in
        &scratch.movement_updates
    {
        if let Ok((_, _, mut pos, _, _, _, Some(mut unit), mut cd, ..)) =
            combatants_q.get_mut(entity)
        {
            pos.0 = next_pos;
            unit.heading = next_heading;
            unit.order = next_order;
            unit.slot_index = slot_index;
            unit.sweep_patrol_index = sweep_patrol_index;
            if let Some(ref mut fire_cd) = cd {
                fire_cd.0 = next_cd;
            }
        }
    }

    // Apply Aegis Drone shield heals
    for &(ally_entity, heal_amount) in &scratch.heal_ops {
        if let Ok((_, _, _, hp, mut shield, ..)) = combatants_q.get_mut(ally_entity)
            && !is_destroyed(hp.current)
        {
            shield.current = (shield.current + heal_amount).min(shield.max);
        }
    }

    // Update AlliedShieldTether in-place when already present; insert/remove only on state transitions
    for &(drone_entity, maybe_tether) in &scratch.tether_updates {
        if let Some((target_entity, target_pos)) = maybe_tether {
            if let Ok((_, _, _, _, _, _, _, _, Some(mut existing), ..)) =
                combatants_q.get_mut(drone_entity)
            {
                existing.target_entity = target_entity;
                existing.target_pos = target_pos;
            } else {
                commands.entity(drone_entity).insert(AlliedShieldTether {
                    target_entity,
                    target_pos,
                });
            }
        } else {
            commands.entity(drone_entity).remove::<AlliedShieldTether>();
        }
    }

    // Spawn fired fleet projectiles
    for (muzzle, proj) in scratch.projectiles_to_spawn.drain(..) {
        commands.spawn((
            SectorScoped,
            proj,
            Position2D(muzzle),
            Transform::from_xyz(muzzle.x, muzzle.y, 8.0)
                .with_rotation(Quat::from_rotation_z(proj.angle)),
        ));
    }
}
