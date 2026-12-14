//! Goal and target resolution helpers for [`super::ai::fleet_ai_system`]:
//! Sector Sweep hunting, Garrison patrol/intercept, and explicit RTS order execution.

use std::collections::HashMap;

use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::fleet::{
    FleetAssignment, FleetUnitStats, calculate_garrison_patrol_position,
    calculate_sweep_patrol_waypoint, fleet_unit_stats,
};
use domain::models::{Faction, Rect};

use crate::components::{Boss, FleetOrder, FleetStance, StrongholdCore};
use crate::resources::SpatialIndex;
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::ai::{FleetAiSnapshot, FleetCombatantsQuery, find_nearest_hostile_in_radius};
use super::{
    FLEET_ARRIVAL_RADIUS, FLEET_ENGAGE_SCAN_RANGE, GARRISON_INTERCEPT_RADIUS,
    SWEEP_EXPANDED_SCAN_RADIUS, SWEEP_SCAN_RADIUS, SWEEP_WAYPOINT_ARRIVAL_RADIUS,
    default_order_for_stance,
};

pub(super) struct GoalContext<'a, 'w, 's> {
    pub world_rect: Rect,
    pub elapsed: f32,
    pub default_stance: FleetStance,
    pub live_hubs: &'a HashMap<u64, Vec2>,
    pub enemy_samples: &'a [Option<(Entity, Vec2)>; 6],
    pub fallback_combat_pos: Option<Vec2>,
    pub spatial_index: &'a SpatialIndex,
    pub combatants_q: &'a FleetCombatantsQuery<'w, 's>,
}

pub(super) fn resolve_sweep_goal(
    snap: &FleetAiSnapshot,
    stats: FleetUnitStats,
    nearest_hostile: Option<(Entity, Vec2, f32)>,
    ctx: &GoalContext<'_, '_, '_>,
    nearby: &mut Vec<Entity>,
    next_patrol_index: &mut usize,
    combat_target: &mut Option<(Entity, Vec2, f32)>,
) -> Vec2 {
    if stats.shield_heal_rate > 0.0 {
        // Query nearby SectorSweep combat allies via SpatialIndex instead of O(F^2) scan
        ctx.spatial_index
            .query_radius(snap.pos, SWEEP_SCAN_RADIUS, nearby);
        let mut nearest_ally: Option<(Vec2, f32)> = None;
        for &cand in nearby.iter() {
            if cand == snap.entity {
                continue;
            }
            if let Ok((_, _, cand_pos, cand_hp, _, _, Some(cand_unit), ..)) =
                ctx.combatants_q.get(cand)
                && !is_destroyed(cand_hp.current)
                && matches!(cand_unit.assignment, FleetAssignment::SectorSweep { .. })
                && fleet_unit_stats(cand_unit.kind).shield_heal_rate == 0.0
            {
                let d_sq = cand_pos.0.distance_squared(snap.pos);
                if nearest_ally.is_none_or(|(_, best_sq)| d_sq < best_sq) {
                    nearest_ally = Some((cand_pos.0, d_sq));
                }
            }
        }
        let ally_pos = nearest_ally.map(|(p, _)| p).or(ctx.fallback_combat_pos);
        if let Some(ally) = ally_pos {
            let offset_dir = (snap.pos - ally).normalize_or(Vec2::X);
            ally + offset_dir * 85.0
        } else {
            advance_sweep_waypoint(snap.pos, ctx.world_rect, next_patrol_index)
        }
    } else {
        // Expanding SpatialIndex rings -> O(1) 6-quadrant sample fallback -> 6-point patrol grid
        let mut sweep_target = nearest_hostile;
        if sweep_target.is_none() {
            sweep_target = find_nearest_hostile_in_radius(
                snap.pos,
                SWEEP_SCAN_RADIUS,
                ctx.spatial_index,
                ctx.combatants_q,
                nearby,
            );
        }
        if sweep_target.is_none() {
            sweep_target = find_nearest_hostile_in_radius(
                snap.pos,
                SWEEP_EXPANDED_SCAN_RADIUS,
                ctx.spatial_index,
                ctx.combatants_q,
                nearby,
            );
        }
        if sweep_target.is_none() {
            for sample in ctx.enemy_samples.iter().flatten() {
                let dist = snap.pos.distance(sample.1);
                if sweep_target.is_none_or(|(_, _, best_d)| dist < best_d) {
                    sweep_target = Some((sample.0, sample.1, dist));
                }
            }
        }

        if let Some((h_ent, h_pos, h_dist)) = sweep_target {
            if h_dist <= stats.range {
                *combat_target = Some((h_ent, h_pos, h_dist));
            }
            let approach_dir = (snap.pos - h_pos).normalize_or_zero();
            h_pos + approach_dir * (stats.range * 0.78)
        } else {
            advance_sweep_waypoint(snap.pos, ctx.world_rect, next_patrol_index)
        }
    }
}

fn advance_sweep_waypoint(pos: Vec2, world_rect: Rect, next_patrol_index: &mut usize) -> Vec2 {
    let wp = to_bevy_vec2(calculate_sweep_patrol_waypoint(
        world_rect,
        *next_patrol_index,
    ));
    if pos.distance(wp) <= SWEEP_WAYPOINT_ARRIVAL_RADIUS {
        *next_patrol_index = (*next_patrol_index + 1) % 6;
    }
    wp
}

pub(super) fn resolve_garrison_goal(
    snap: &FleetAiSnapshot,
    hub_id: u64,
    stats: FleetUnitStats,
    nearest_hostile: Option<(Entity, Vec2, f32)>,
    ctx: &GoalContext<'_, '_, '_>,
    nearby: &mut Vec<Entity>,
    combat_target: &mut Option<(Entity, Vec2, f32)>,
) -> Vec2 {
    let is_support = stats.shield_heal_rate > 0.0;
    if let Some(&hub_pos) = ctx.live_hubs.get(&hub_id) {
        let orbit_radius = 180.0 + ((snap.id % 5) as f32) * 25.0;
        let orbit_angle = ctx.elapsed * 0.35 + (snap.id as f32) * 1.15;
        let patrol_pos = to_bevy_vec2(calculate_garrison_patrol_position(
            from_bevy_vec2(hub_pos),
            orbit_angle,
            orbit_radius,
        ));

        let mut hub_threat: Option<(Entity, Vec2, f32)> = None;
        if !is_support {
            if let Some((h_ent, h_pos, h_dist)) = nearest_hostile
                && h_pos.distance(hub_pos) <= GARRISON_INTERCEPT_RADIUS
            {
                hub_threat = Some((h_ent, h_pos, h_dist));
            } else {
                ctx.spatial_index
                    .query_radius(hub_pos, GARRISON_INTERCEPT_RADIUS, nearby);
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
                        _,
                        (sh_core, _),
                    )) = ctx.combatants_q.get(cand)
                        && cand_c.is_targetable
                        && !is_destroyed(cand_hp.current)
                        && !boss.is_some_and(Boss::is_invulnerable)
                        && !sh_core.is_some_and(StrongholdCore::is_invulnerable)
                        && Faction::Player.is_hostile_to(cand_c.faction)
                        && cand_pos.0.distance(hub_pos) <= GARRISON_INTERCEPT_RADIUS
                    {
                        let dist = snap.pos.distance(cand_pos.0);
                        if hub_threat.is_none_or(|(_, _, best_d)| dist < best_d) {
                            hub_threat = Some((cand, cand_pos.0, dist));
                        }
                    }
                }
            }
        }

        if let Some((h_ent, h_pos, h_dist)) = hub_threat {
            if h_dist <= stats.range {
                *combat_target = Some((h_ent, h_pos, h_dist));
            }
            let approach_dir = (snap.pos - h_pos).normalize_or_zero();
            h_pos + approach_dir * (stats.range * 0.78)
        } else {
            patrol_pos
        }
    } else {
        if let Some((h_ent, h_pos, h_dist)) = nearest_hostile
            && h_dist <= stats.range
        {
            *combat_target = Some((h_ent, h_pos, h_dist));
        }
        match snap.order {
            FleetOrder::HoldPosition(anchor) => anchor,
            _ => snap.pos,
        }
    }
}

pub(super) fn resolve_order_goal(
    snap: &FleetAiSnapshot,
    stats: FleetUnitStats,
    escort_slot: Vec2,
    nearest_hostile: Option<(Entity, Vec2, f32)>,
    ctx: &GoalContext<'_, '_, '_>,
    next_order: &mut FleetOrder,
    combat_target: &mut Option<(Entity, Vec2, f32)>,
) -> Vec2 {
    match snap.order {
        FleetOrder::EscortFlagship => {
            if let Some((h_ent, h_pos, h_dist)) = nearest_hostile {
                if h_dist <= stats.range {
                    *combat_target = Some((h_ent, h_pos, h_dist));
                }
                if ctx.default_stance == FleetStance::Engage && h_dist <= FLEET_ENGAGE_SCAN_RANGE {
                    let approach_dir = (snap.pos - h_pos).normalize_or_zero();
                    h_pos + approach_dir * (stats.range * 0.78)
                } else {
                    escort_slot
                }
            } else {
                escort_slot
            }
        }
        FleetOrder::MoveTo(dest) => {
            if snap.pos.distance(dest) <= FLEET_ARRIVAL_RADIUS {
                *next_order = FleetOrder::HoldPosition(dest);
            }
            dest
        }
        FleetOrder::AttackMove(dest) => {
            if let Some((h_ent, h_pos, h_dist)) = nearest_hostile {
                if h_dist <= stats.range {
                    *combat_target = Some((h_ent, h_pos, h_dist));
                }
                if h_dist <= FLEET_ENGAGE_SCAN_RANGE {
                    let approach_dir = (snap.pos - h_pos).normalize_or_zero();
                    h_pos + approach_dir * (stats.range * 0.82)
                } else {
                    dest
                }
            } else {
                if snap.pos.distance(dest) <= FLEET_ARRIVAL_RADIUS {
                    *next_order = FleetOrder::HoldPosition(dest);
                }
                dest
            }
        }
        FleetOrder::FocusTarget(target_entity) => {
            let live_target = ctx
                .combatants_q
                .get(target_entity)
                .ok()
                .filter(|(_, c, _, hp, _, _, _, _, _, _, boss, _, (sh_core, _))| {
                    c.is_targetable
                        && !is_destroyed(hp.current)
                        && !boss.is_some_and(Boss::is_invulnerable)
                        && !sh_core.is_some_and(StrongholdCore::is_invulnerable)
                        && Faction::Player.is_hostile_to(c.faction)
                })
                .map(|(_, _, p, ..)| p.0);

            if let Some(t_pos) = live_target {
                let dist = snap.pos.distance(t_pos);
                if dist <= stats.range {
                    *combat_target = Some((target_entity, t_pos, dist));
                }
                let approach_dir = (snap.pos - t_pos).normalize_or_zero();
                t_pos + approach_dir * (stats.range * 0.82)
            } else if matches!(
                snap.assignment,
                FleetAssignment::Garrison { .. } | FleetAssignment::SectorSweep { .. }
            ) {
                *next_order = FleetOrder::EscortFlagship;
                snap.pos
            } else {
                *next_order = default_order_for_stance(ctx.default_stance, snap.pos);
                escort_slot
            }
        }
        FleetOrder::HoldPosition(anchor) => {
            if let Some((h_ent, h_pos, h_dist)) = nearest_hostile
                && h_dist <= stats.range
            {
                *combat_target = Some((h_ent, h_pos, h_dist));
            }
            anchor
        }
    }
}
