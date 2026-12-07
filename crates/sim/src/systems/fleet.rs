//! Personal Fleet recruitment, dismissal, stance management, boid-flocking AI,
//! allied shield-tether support, and destruction handling.

use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::fleet::{
    FleetUnitKind, calculate_boid_separation, calculate_escort_slot_position,
    calculate_fleet_move_velocity, calculate_grid_formation_offsets, dismiss_credit_refund,
    fleet_unit_stats, hull_command_capacity,
};
use domain::models::{Faction, LaserAmmoType, Position};
use domain::movement::clamp_to_world_bounds;

use crate::components::{
    AimState, AlliedShieldTether, Combatant, FireCooldown, FleetOrder, FleetStance, FleetUnit,
    Health, LaserProjectile, Player, Position2D, Shield,
};
use crate::messages::{
    DismissFleetUnitMessage, FleetOrderCommand, FleetOrderIssuedMessage, FleetUnitDestroyedMessage,
    IssueFleetOrderMessage, RecruitFleetUnitMessage, SetFleetStanceMessage,
};
use crate::resources::{
    FleetCommandState, PlayerLoadout, PlayerProgression, SpatialIndex, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

pub const FLEET_SEPARATION_RADIUS: f32 = 65.0;
pub const FLEET_FORMATION_SPACING: f32 = 72.0;
pub const FLEET_ENGAGE_SCAN_RANGE: f32 = 500.0;
pub const FLEET_ARRIVAL_RADIUS: f32 = 18.0;

/// Spawns a single allied [`FleetUnit`] entity with unified `Faction::Player` [`Combatant`] components.
#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_fleet_unit(
    commands: &mut Commands,
    fleet_state: &mut FleetCommandState,
    kind: FleetUnitKind,
    pos: Vec2,
    heading: f32,
    slot_index: usize,
    order: FleetOrder,
    hp_override: Option<f32>,
    shield_override: Option<f32>,
) -> Entity {
    let stats = fleet_unit_stats(kind);
    let id = fleet_state.allocate_unit_id();
    let hp = hp_override.unwrap_or(stats.hp).clamp(1.0, stats.hp);
    let shield = shield_override
        .unwrap_or(stats.shield)
        .clamp(0.0, stats.shield);

    commands
        .spawn((
            FleetUnit {
                id,
                kind,
                heading,
                order,
                slot_index,
            },
            Combatant {
                faction: Faction::Player,
                hit_radius: stats.hit_radius,
                is_targetable: true,
            },
            Position2D(pos),
            Transform::from_xyz(pos.x, pos.y, 7.0).with_rotation(Quat::from_rotation_z(heading)),
            Health {
                current: hp,
                max: stats.hp,
            },
            Shield {
                current: shield,
                max: stats.shield,
            },
            FireCooldown(0.0),
        ))
        .id()
}

/// Converts a [`FleetStance`] into the corresponding default [`FleetOrder`] for a unit at `pos`.
#[must_use]
pub const fn default_order_for_stance(stance: FleetStance, pos: Vec2) -> FleetOrder {
    match stance {
        FleetStance::Escort | FleetStance::Engage => FleetOrder::EscortFlagship,
        FleetStance::Hold => FleetOrder::HoldPosition(pos),
    }
}

/// Processes [`RecruitFleetUnitMessage`], [`DismissFleetUnitMessage`], [`SetFleetStanceMessage`],
/// and [`IssueFleetOrderMessage`].
/// Runs in `Update` even while [`crate::SimPaused`] is `true` so Shop/Hangar & RTS clicks react immediately.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn process_fleet_commands_system(
    mut commands: Commands,
    config: Res<WorldConfig>,
    loadout: Res<PlayerLoadout>,
    mut progression: ResMut<PlayerProgression>,
    mut fleet_state: ResMut<FleetCommandState>,
    mut recruit_msgs: MessageReader<RecruitFleetUnitMessage>,
    mut dismiss_msgs: MessageReader<DismissFleetUnitMessage>,
    mut stance_msgs: MessageReader<SetFleetStanceMessage>,
    mut order_msgs: MessageReader<IssueFleetOrderMessage>,
    mut order_issued_msgs: MessageWriter<FleetOrderIssuedMessage>,
    player_q: Query<(&Position2D, &AimState), With<Player>>,
    target_pos_q: Query<&Position2D, (Without<Player>, Without<FleetUnit>)>,
    mut fleet_q: Query<(Entity, &mut FleetUnit, &Position2D, &Health), Without<Player>>,
) {
    // 1. Handle Stance changes
    let mut latest_stance: Option<FleetStance> = None;
    for msg in stance_msgs.read() {
        latest_stance = Some(msg.stance);
    }
    if let Some(stance) = latest_stance {
        fleet_state.default_stance = stance;
        for (_, mut unit, pos, hp) in &mut fleet_q {
            if !is_destroyed(hp.current) {
                unit.order = default_order_for_stance(stance, pos.0);
            }
        }
    }

    // 2. Handle Dismissals (50% Credit refund)
    let mut dismissed_ids: Vec<u64> = Vec::new();
    for msg in dismiss_msgs.read() {
        if dismissed_ids.contains(&msg.unit_id) {
            continue;
        }
        if let Some((entity, unit, _, _)) = fleet_q
            .iter()
            .find(|(_, u, _, hp)| u.id == msg.unit_id && !is_destroyed(hp.current))
        {
            let refund = dismiss_credit_refund(unit.kind);
            progression.credits = progression.credits.saturating_add(refund);
            commands.entity(entity).despawn();
            dismissed_ids.push(msg.unit_id);
        }
    }

    // Compute current living command usage & unit count (excluding just-dismissed units)
    let mut used_cmd: u32 = 0;
    let mut active_count: usize = 0;
    for (_, unit, _, hp) in &fleet_q {
        if is_destroyed(hp.current) || dismissed_ids.contains(&unit.id) {
            continue;
        }
        used_cmd = used_cmd.saturating_add(fleet_unit_stats(unit.kind).command_cost);
        active_count += 1;
    }

    // 3. Handle Recruitments
    let max_cmd = hull_command_capacity(loadout.active_hull);
    let (flagship_pos, flagship_angle) = player_q
        .single()
        .map_or((Vec2::ZERO, 0.0), |(p, aim)| (p.0, aim.angle));
    let bounds = config.world_bounds();

    for msg in recruit_msgs.read() {
        let stats = fleet_unit_stats(msg.kind);
        if used_cmd.saturating_add(stats.command_cost) > max_cmd {
            continue;
        }
        if progression.credits < stats.credit_cost || progression.scrap < stats.scrap_cost {
            continue;
        }

        progression.credits -= stats.credit_cost;
        progression.scrap -= stats.scrap_cost;

        let slot_index = active_count;
        active_count += 1;
        used_cmd = used_cmd.saturating_add(stats.command_cost);

        let raw_slot = calculate_escort_slot_position(
            from_bevy_vec2(flagship_pos),
            flagship_angle,
            slot_index,
            active_count,
        );
        let spawn_pos = to_bevy_vec2(clamp_to_world_bounds(raw_slot, bounds));
        let order = default_order_for_stance(fleet_state.default_stance, spawn_pos);

        spawn_fleet_unit(
            &mut commands,
            &mut fleet_state,
            msg.kind,
            spawn_pos,
            flagship_angle,
            slot_index,
            order,
            None,
            None,
        );
    }

    // 4. Handle Tactical RTS Orders (MoveTo, AttackMove, FocusTarget, HoldPosition, EscortFlagship)
    for msg in order_msgs.read() {
        let mut matched: Vec<(Entity, usize, u64, Vec2)> = fleet_q
            .iter()
            .filter(|(_, u, _, hp)| {
                !is_destroyed(hp.current)
                    && !dismissed_ids.contains(&u.id)
                    && (msg.unit_ids.is_empty() || msg.unit_ids.contains(&u.id))
            })
            .map(|(e, u, pos, _)| (e, u.slot_index, u.id, pos.0))
            .collect();

        if matched.is_empty() {
            continue;
        }
        matched.sort_by_key(|(_, slot, id, _)| (*slot, *id));

        let offsets = calculate_grid_formation_offsets(matched.len(), FLEET_FORMATION_SPACING);
        let unit_count = matched.len();

        let (marker_pos, is_attack) = match msg.order_kind {
            FleetOrderCommand::MoveTo(dest) => {
                for ((entity, _, _, _), offset) in matched.iter().zip(offsets.iter()) {
                    if let Ok((_, mut unit, _, _)) = fleet_q.get_mut(*entity) {
                        let slot_dest = to_bevy_vec2(clamp_to_world_bounds(
                            Position::new(dest.x + offset.x, dest.y + offset.y),
                            bounds,
                        ));
                        unit.order = FleetOrder::MoveTo(slot_dest);
                    }
                }
                (dest, false)
            }
            FleetOrderCommand::AttackMove(dest) => {
                for ((entity, _, _, _), offset) in matched.iter().zip(offsets.iter()) {
                    if let Ok((_, mut unit, _, _)) = fleet_q.get_mut(*entity) {
                        let slot_dest = to_bevy_vec2(clamp_to_world_bounds(
                            Position::new(dest.x + offset.x, dest.y + offset.y),
                            bounds,
                        ));
                        unit.order = FleetOrder::AttackMove(slot_dest);
                    }
                }
                (dest, true)
            }
            FleetOrderCommand::FocusTarget(target_entity) => {
                for (entity, _, _, _) in &matched {
                    if let Ok((_, mut unit, _, _)) = fleet_q.get_mut(*entity) {
                        unit.order = FleetOrder::FocusTarget(target_entity);
                    }
                }
                let t_pos = target_pos_q
                    .get(target_entity)
                    .map_or(matched[0].3, |p| p.0);
                (t_pos, true)
            }
            FleetOrderCommand::HoldPosition => {
                let mut centroid = Vec2::ZERO;
                for (entity, _, _, pos) in &matched {
                    centroid += *pos;
                    if let Ok((_, mut unit, _, _)) = fleet_q.get_mut(*entity) {
                        unit.order = FleetOrder::HoldPosition(*pos);
                    }
                }
                (centroid / (unit_count as f32), false)
            }
            FleetOrderCommand::EscortFlagship => {
                for (entity, _, _, _) in &matched {
                    if let Ok((_, mut unit, _, _)) = fleet_q.get_mut(*entity) {
                        unit.order = FleetOrder::EscortFlagship;
                    }
                }
                (flagship_pos, false)
            }
        };

        order_issued_msgs.write(FleetOrderIssuedMessage {
            target_pos: marker_pos,
            is_attack,
            unit_count,
        });
    }
}

struct FleetAiSnapshot {
    entity: Entity,
    kind: FleetUnitKind,
    pos: Vec2,
    heading: f32,
    order: FleetOrder,
    slot_index: usize,
    fire_cd: f32,
    had_tether: bool,
}

/// Boid-flocking, order execution, weapon firing, and Aegis shield-tether AI for all [`FleetUnit`]s.
/// Reuses [`SpatialIndex`] for `O(1)` local neighbor & hostile queries.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn fleet_ai_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    fleet_state: Res<FleetCommandState>,
    spatial_index: Res<SpatialIndex>,
    mut combatants_q: Query<(
        Entity,
        &Combatant,
        &mut Position2D,
        &Health,
        &mut Shield,
        Option<&AimState>,
        Option<&mut FleetUnit>,
        Option<&mut FireCooldown>,
        Option<&AlliedShieldTether>,
    )>,
) {
    let dt = time.delta_secs();
    let frame_scale = dt * 60.0;
    let bounds = config.world_bounds();

    let (flagship_pos, flagship_angle) = combatants_q
        .iter()
        .find_map(|(_, _, pos, _, _, aim, ..)| aim.map(|a| (pos.0, a.angle)))
        .unwrap_or((Vec2::ZERO, 0.0));

    // Snapshot all living fleet units and normalize slot indices cleanly
    let mut snapshots: Vec<FleetAiSnapshot> = combatants_q
        .iter()
        .filter_map(|(entity, _, pos, hp, _, _, unit, cd, tether)| {
            let u = unit?;
            if is_destroyed(hp.current) {
                return None;
            }
            Some(FleetAiSnapshot {
                entity,
                kind: u.kind,
                pos: pos.0,
                heading: u.heading,
                order: u.order,
                slot_index: u.slot_index,
                fire_cd: cd.map_or(0.0, |c| c.0),
                had_tether: tether.is_some(),
            })
        })
        .collect();

    if snapshots.is_empty() {
        return;
    }

    snapshots.sort_by_key(|s| (s.slot_index, s.entity.to_bits()));
    let total_units = snapshots.len();
    for (idx, snap) in snapshots.iter_mut().enumerate() {
        snap.slot_index = idx;
    }

    let mut nearby: Vec<Entity> = Vec::with_capacity(32);
    let mut neighbor_positions: Vec<Position> = Vec::with_capacity(16);

    let mut movement_updates: Vec<(Entity, Vec2, f32, FleetOrder, usize, f32)> =
        Vec::with_capacity(total_units);
    let mut projectiles_to_spawn: Vec<(Vec2, LaserProjectile)> = Vec::new();
    let mut heal_ops: Vec<(Entity, f32)> = Vec::new();
    let mut tether_updates: Vec<(Entity, Option<(Entity, Vec2)>)> = Vec::new();

    for snap in &snapshots {
        let stats = fleet_unit_stats(snap.kind);
        let is_support = stats.shield_heal_rate > 0.0;
        let mut next_order = snap.order;
        let mut next_cd = (snap.fire_cd - dt).max(0.0);

        // 1. Gather nearby allied positions via SpatialIndex for boid separation
        spatial_index.query_radius(snap.pos, FLEET_SEPARATION_RADIUS, &mut nearby);
        neighbor_positions.clear();
        for &cand in &nearby {
            if cand == snap.entity {
                continue;
            }
            if let Ok((_, cand_c, cand_pos, cand_hp, ..)) = combatants_q.get(cand)
                && cand_c.is_targetable
                && !is_destroyed(cand_hp.current)
                && cand_c.faction == Faction::Player
            {
                neighbor_positions.push(from_bevy_vec2(cand_pos.0));
            }
        }
        let separation = calculate_boid_separation(
            from_bevy_vec2(snap.pos),
            &neighbor_positions,
            FLEET_SEPARATION_RADIUS,
        );

        // 2. Find nearest hostile within weapon/engage scan range (for combat units)
        let mut nearest_hostile: Option<(Entity, Vec2, f32)> = None;
        if !is_support {
            let scan_radius = stats.range.max(FLEET_ENGAGE_SCAN_RANGE);
            spatial_index.query_radius(snap.pos, scan_radius, &mut nearby);
            for &cand in &nearby {
                if let Ok((_, cand_c, cand_pos, cand_hp, ..)) = combatants_q.get(cand)
                    && cand_c.is_targetable
                    && !is_destroyed(cand_hp.current)
                    && Faction::Player.is_hostile_to(cand_c.faction)
                {
                    let dist = snap.pos.distance(cand_pos.0);
                    if dist <= scan_radius
                        && nearest_hostile.is_none_or(|(_, _, best_d)| dist < best_d)
                    {
                        nearest_hostile = Some((cand, cand_pos.0, dist));
                    }
                }
            }
        }

        // 3. Determine movement goal & active combat target from FleetOrder
        let escort_slot = to_bevy_vec2(calculate_escort_slot_position(
            from_bevy_vec2(flagship_pos),
            flagship_angle,
            snap.slot_index,
            total_units,
        ));

        let mut combat_target: Option<(Entity, Vec2, f32)> = None;
        let goal_pos: Vec2 = match snap.order {
            FleetOrder::EscortFlagship => {
                if let Some((h_ent, h_pos, h_dist)) = nearest_hostile {
                    if h_dist <= stats.range {
                        combat_target = Some((h_ent, h_pos, h_dist));
                    }
                    if fleet_state.default_stance == FleetStance::Engage
                        && h_dist <= FLEET_ENGAGE_SCAN_RANGE
                    {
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
                    next_order = FleetOrder::HoldPosition(dest);
                }
                dest
            }
            FleetOrder::AttackMove(dest) => {
                if let Some((h_ent, h_pos, h_dist)) = nearest_hostile {
                    if h_dist <= stats.range {
                        combat_target = Some((h_ent, h_pos, h_dist));
                    }
                    if h_dist <= FLEET_ENGAGE_SCAN_RANGE {
                        let approach_dir = (snap.pos - h_pos).normalize_or_zero();
                        h_pos + approach_dir * (stats.range * 0.82)
                    } else {
                        dest
                    }
                } else {
                    if snap.pos.distance(dest) <= FLEET_ARRIVAL_RADIUS {
                        next_order = FleetOrder::HoldPosition(dest);
                    }
                    dest
                }
            }
            FleetOrder::FocusTarget(target_entity) => {
                let live_target = combatants_q
                    .get(target_entity)
                    .ok()
                    .filter(|(_, c, _, hp, ..)| {
                        c.is_targetable
                            && !is_destroyed(hp.current)
                            && Faction::Player.is_hostile_to(c.faction)
                    })
                    .map(|(_, _, p, ..)| p.0);

                if let Some(t_pos) = live_target {
                    let dist = snap.pos.distance(t_pos);
                    if dist <= stats.range {
                        combat_target = Some((target_entity, t_pos, dist));
                    }
                    let approach_dir = (snap.pos - t_pos).normalize_or_zero();
                    t_pos + approach_dir * (stats.range * 0.82)
                } else {
                    next_order = default_order_for_stance(fleet_state.default_stance, snap.pos);
                    escort_slot
                }
            }
            FleetOrder::HoldPosition(anchor) => {
                if let Some((h_ent, h_pos, h_dist)) = nearest_hostile
                    && h_dist <= stats.range
                {
                    combat_target = Some((h_ent, h_pos, h_dist));
                }
                anchor
            }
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
            projectiles_to_spawn.push((
                muzzle,
                LaserProjectile {
                    faction: Faction::Player,
                    owner_entity: Some(snap.entity),
                    ammo_type,
                    angle: fire_angle,
                    speed: proj_speed,
                    traveled: 0.0,
                    max_range: stats.range + 80.0,
                    damage: stats.damage,
                    is_mortar: false,
                    splash_radius: 0.0,
                },
            ));
            next_cd = stats.fire_delay_secs;
        }

        // 6. Support Shield Tether (AegisSupportDrone)
        if is_support {
            spatial_index.query_radius(next_pos, stats.range, &mut nearby);
            let mut best_ally: Option<(Entity, Vec2, f32)> = None;
            for &cand in &nearby {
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
                heal_ops.push((ally_entity, stats.shield_heal_rate * dt));
                tether_updates.push((snap.entity, Some((ally_entity, ally_pos))));
                let to_ally = ally_pos - next_pos;
                if to_ally.length_squared() > 1e-4 {
                    next_heading = to_ally.y.atan2(to_ally.x);
                }
            } else if snap.had_tether {
                tether_updates.push((snap.entity, None));
            }
        }

        movement_updates.push((
            snap.entity,
            next_pos,
            next_heading,
            next_order,
            snap.slot_index,
            next_cd,
        ));
    }

    // Apply movement, heading, order, slot_index, and fire cooldown updates
    for (entity, next_pos, next_heading, next_order, slot_index, next_cd) in movement_updates {
        if let Ok((_, _, mut pos, _, _, _, Some(mut unit), mut cd, _)) =
            combatants_q.get_mut(entity)
        {
            pos.0 = next_pos;
            unit.heading = next_heading;
            unit.order = next_order;
            unit.slot_index = slot_index;
            if let Some(ref mut fire_cd) = cd {
                fire_cd.0 = next_cd;
            }
        }
    }

    // Apply Aegis Drone shield heals
    for (ally_entity, heal_amount) in heal_ops {
        if let Ok((_, _, _, hp, mut shield, ..)) = combatants_q.get_mut(ally_entity)
            && !is_destroyed(hp.current)
        {
            shield.current = (shield.current + heal_amount).min(shield.max);
        }
    }

    // Update AlliedShieldTether components
    for (drone_entity, maybe_tether) in tether_updates {
        if let Some((target_entity, target_pos)) = maybe_tether {
            commands.entity(drone_entity).insert(AlliedShieldTether {
                target_entity,
                target_pos,
            });
        } else {
            commands.entity(drone_entity).remove::<AlliedShieldTether>();
        }
    }

    // Spawn fired fleet projectiles
    for (muzzle, proj) in projectiles_to_spawn {
        commands.spawn((
            proj,
            Position2D(muzzle),
            Transform::from_xyz(muzzle.x, muzzle.y, 8.0)
                .with_rotation(Quat::from_rotation_z(proj.angle)),
        ));
    }
}

/// Emits [`FleetUnitDestroyedMessage`] and despawns destroyed [`FleetUnit`] entities.
pub fn fleet_destruction_system(
    mut commands: Commands,
    mut destroyed_msgs: MessageWriter<FleetUnitDestroyedMessage>,
    fleet_q: Query<(Entity, &FleetUnit, &Position2D, &Health)>,
) {
    for (entity, unit, pos, health) in &fleet_q {
        if is_destroyed(health.current) {
            destroyed_msgs.write(FleetUnitDestroyedMessage {
                unit_id: unit.id,
                kind: unit.kind,
                position: pos.0,
            });
            commands.entity(entity).despawn();
        }
    }
}
