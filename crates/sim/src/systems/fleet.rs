//! Personal Fleet recruitment, dismissal, stance management, boid-flocking AI,
//! allied shield-tether support, and destruction handling.

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::empire::AlertSeverity;
use domain::fleet::{
    FleetAssignment, FleetUnitKind, MAX_BOID_NEIGHBORS, MAX_SECTOR_FLEET_UNITS,
    ReinforcementDecision, SavedGarrisonUnit, SectorSweepOrder, TransitSquad,
    calculate_boid_separation, calculate_escort_slot_position, calculate_fleet_move_velocity,
    calculate_garrison_patrol_position, calculate_grid_formation_offsets,
    calculate_sweep_patrol_waypoint, calculate_transit_duration, dismiss_credit_refund,
    evaluate_sweep_reinforcement, fleet_unit_stats, hull_command_capacity,
};
use domain::industry::sector_supports_outposts;
use domain::models::{Faction, LaserAmmoType, Position, Rect};
use domain::movement::clamp_to_world_bounds;
use domain::save::SavedFleetUnit;
use domain::sector::{SectorId, sector_definition};

use crate::components::{
    AimState, AlliedShieldTether, CombatDamageTimer, Combatant, FireCooldown, FleetOrder,
    FleetStance, FleetUnit, Health, LaserProjectile, MiningHub, Player, Position2D, Shield,
};
use crate::messages::{
    AssignFleetToGarrisonMessage, AssignUnitsToSweepMessage, CancelSectorSweepMessage,
    DismissFleetUnitMessage, DispatchCrossSectorTransitMessage, EmpireAlertMessage,
    FleetOrderCommand, FleetOrderIssuedMessage, FleetUnitDestroyedMessage, IssueFleetOrderMessage,
    LaunchSectorSweepMessage, RecallGarrisonToWingMessage, RecruitFleetUnitMessage,
    SetFleetStanceMessage, ToggleSectorAutoReinforceMessage, TransitSquadArrivedMessage,
};
use crate::resources::{
    ActiveSector, EmpireReserveState, FleetCommandState, FleetTransitRegistry, PlayerLoadout,
    PlayerProgression, SectorRegistry, SpatialIndex, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

pub const FLEET_SEPARATION_RADIUS: f32 = 65.0;
pub const FLEET_FORMATION_SPACING: f32 = 72.0;
pub const FLEET_ENGAGE_SCAN_RANGE: f32 = 500.0;
pub const FLEET_ARRIVAL_RADIUS: f32 = 18.0;
pub const GARRISON_INTERCEPT_RADIUS: f32 = 560.0;
pub const SWEEP_SCAN_RADIUS: f32 = 950.0;
pub const SWEEP_WAYPOINT_ARRIVAL_RADIUS: f32 = 140.0;
const SWEEP_REINFORCE_TICK_SECS: f32 = 2.0;
const SWEEP_REINFORCE_COOLDOWN_SECS: f32 = 8.0;
const SWEEP_LOW_RESERVE_ALERT_COOLDOWN_SECS: f32 = 90.0;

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
    assignment: FleetAssignment,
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
                assignment,
                sweep_patrol_index: slot_index % 6,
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
            CombatDamageTimer::default(),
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

#[derive(SystemParam)]
pub struct FleetCommandMessages<'w, 's> {
    recruit: MessageReader<'w, 's, RecruitFleetUnitMessage>,
    dismiss: MessageReader<'w, 's, DismissFleetUnitMessage>,
    stance: MessageReader<'w, 's, SetFleetStanceMessage>,
    order: MessageReader<'w, 's, IssueFleetOrderMessage>,
    assign_garrison: MessageReader<'w, 's, AssignFleetToGarrisonMessage>,
    recall_garrison: MessageReader<'w, 's, RecallGarrisonToWingMessage>,
    dispatch_transit: MessageReader<'w, 's, DispatchCrossSectorTransitMessage>,
    order_issued: MessageWriter<'w, FleetOrderIssuedMessage>,
}

/// Processes [`RecruitFleetUnitMessage`], [`DismissFleetUnitMessage`], [`SetFleetStanceMessage`],
/// [`IssueFleetOrderMessage`], [`AssignFleetToGarrisonMessage`], [`RecallGarrisonToWingMessage`],
/// and [`DispatchCrossSectorTransitMessage`].
/// Runs in `Update` even while [`crate::SimPaused`] is `true` so Shop/Hangar & RTS clicks react immediately.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn process_fleet_commands_system(
    mut commands: Commands,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    loadout: Res<PlayerLoadout>,
    mut progression: ResMut<PlayerProgression>,
    mut fleet_state: ResMut<FleetCommandState>,
    mut sector_registry: ResMut<SectorRegistry>,
    mut transit_registry: ResMut<FleetTransitRegistry>,
    mut msgs: FleetCommandMessages,
    player_q: Query<(&Position2D, &AimState), With<Player>>,
    target_pos_q: Query<&Position2D, (Without<Player>, Without<FleetUnit>)>,
    mut fleet_q: Query<(Entity, &mut FleetUnit, &Position2D, &Health, &Shield), Without<Player>>,
) {
    // 1. Handle Stance changes (FlagshipWing only — never drags base garrisons off their posts)
    let mut latest_stance: Option<FleetStance> = None;
    for msg in msgs.stance.read() {
        latest_stance = Some(msg.stance);
    }
    if let Some(stance) = latest_stance {
        fleet_state.default_stance = stance;
        for (_, mut unit, pos, hp, _) in &mut fleet_q {
            if !is_destroyed(hp.current) && unit.assignment == FleetAssignment::FlagshipWing {
                unit.order = default_order_for_stance(stance, pos.0);
            }
        }
    }

    // 2. Handle Dismissals (50% Credit refund)
    let mut removed_ids: Vec<u64> = Vec::new();
    for msg in msgs.dismiss.read() {
        if removed_ids.contains(&msg.unit_id) {
            continue;
        }
        if let Some((entity, unit, _, _, _)) = fleet_q
            .iter()
            .find(|(_, u, _, hp, _)| u.id == msg.unit_id && !is_destroyed(hp.current))
        {
            let refund = dismiss_credit_refund(unit.kind);
            progression.credits = progression.credits.saturating_add(refund);
            commands.entity(entity).despawn();
            removed_ids.push(msg.unit_id);
        }
    }

    // 2b. Assign selected units to a Mining Hub Garrison (frees Flagship Wing command capacity)
    for msg in msgs.assign_garrison.read() {
        if msg.unit_ids.is_empty() {
            continue;
        }
        for (_, mut unit, _, hp, _) in &mut fleet_q {
            if !is_destroyed(hp.current)
                && !removed_ids.contains(&unit.id)
                && msg.unit_ids.contains(&unit.id)
            {
                unit.assignment = FleetAssignment::Garrison {
                    sector: active_sector.current,
                    hub_id: msg.hub_id,
                };
                unit.order = FleetOrder::EscortFlagship;
            }
        }
    }

    // Compute current living FlagshipWing command usage & total sector fleet count
    let mut used_wing_cmd: u32 = 0;
    let mut wing_count: usize = 0;
    let mut total_sector_count: usize = 0;
    for (_, unit, _, hp, _) in &fleet_q {
        if is_destroyed(hp.current) || removed_ids.contains(&unit.id) {
            continue;
        }
        total_sector_count += 1;
        if unit.assignment == FleetAssignment::FlagshipWing {
            used_wing_cmd = used_wing_cmd.saturating_add(fleet_unit_stats(unit.kind).command_cost);
            wing_count += 1;
        }
    }

    let max_cmd = hull_command_capacity(loadout.active_hull);

    // 2c. Recall garrisoned units back to FlagshipWing (up to hull_command_capacity)
    for msg in msgs.recall_garrison.read() {
        if msg.unit_ids.is_empty() {
            continue;
        }
        for (_, mut unit, pos, hp, _) in &mut fleet_q {
            if is_destroyed(hp.current)
                || removed_ids.contains(&unit.id)
                || unit.assignment == FleetAssignment::FlagshipWing
                || !msg.unit_ids.contains(&unit.id)
            {
                continue;
            }
            let cost = fleet_unit_stats(unit.kind).command_cost;
            if used_wing_cmd.saturating_add(cost) > max_cmd {
                continue;
            }
            unit.assignment = FleetAssignment::FlagshipWing;
            unit.order = default_order_for_stance(fleet_state.default_stance, pos.0);
            used_wing_cmd = used_wing_cmd.saturating_add(cost);
            wing_count += 1;
        }
    }

    // 3. Handle Recruitments into FlagshipWing
    let (flagship_pos, flagship_angle) = player_q
        .single()
        .map_or((Vec2::ZERO, 0.0), |(p, aim)| (p.0, aim.angle));
    let bounds = config.world_bounds();

    for msg in msgs.recruit.read() {
        let stats = fleet_unit_stats(msg.kind);
        if total_sector_count >= MAX_SECTOR_FLEET_UNITS
            || used_wing_cmd.saturating_add(stats.command_cost) > max_cmd
        {
            continue;
        }
        if progression.credits < stats.credit_cost || progression.scrap < stats.scrap_cost {
            continue;
        }

        progression.credits -= stats.credit_cost;
        progression.scrap -= stats.scrap_cost;

        let slot_index = wing_count;
        wing_count += 1;
        total_sector_count += 1;
        used_wing_cmd = used_wing_cmd.saturating_add(stats.command_cost);

        let raw_slot = calculate_escort_slot_position(
            from_bevy_vec2(flagship_pos),
            flagship_angle,
            slot_index,
            wing_count,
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
            FleetAssignment::FlagshipWing,
            None,
            None,
        );
    }

    // 3b. Handle Cross-Sector Troop Transit Dispatches
    for msg in msgs.dispatch_transit.read() {
        let mut need_v = msg.vanguards;
        let mut need_a = msg.aegis_drones;
        let mut need_f = msg.frigates;
        if need_v == 0 && need_a == 0 && need_f == 0 {
            continue;
        }

        let mut pulled: Vec<SavedFleetUnit> = Vec::new();

        if msg.from_sector == active_sector.current {
            // Pull from live entities in active sector (matching from_hub_id if specified, else prefer Garrison)
            let mut candidates: Vec<(Entity, u64, FleetUnitKind, f32, f32, bool)> = fleet_q
                .iter()
                .filter(|(_, u, _, hp, _)| {
                    if is_destroyed(hp.current) || removed_ids.contains(&u.id) {
                        return false;
                    }
                    match msg.from_hub_id {
                        Some(hid) => matches!(
                            u.assignment,
                            FleetAssignment::Garrison { hub_id, .. } if hub_id == hid
                        ),
                        None => true,
                    }
                })
                .map(|(e, u, _, hp, sh)| {
                    let is_garrison = matches!(u.assignment, FleetAssignment::Garrison { .. });
                    (
                        e,
                        u.id,
                        u.kind,
                        hp.current.max(1.0),
                        sh.current.max(0.0),
                        is_garrison,
                    )
                })
                .collect();
            // Prefer garrison units over flagship wing units when from_hub_id is None
            candidates.sort_by_key(|(_, id, _, _, _, is_gar)| (!*is_gar, *id));

            for (entity, unit_id, kind, hp, sh, _) in candidates {
                let slot = match kind {
                    FleetUnitKind::VanguardInterceptor => &mut need_v,
                    FleetUnitKind::AegisSupportDrone => &mut need_a,
                    FleetUnitKind::SiegeFrigate => &mut need_f,
                };
                if *slot > 0 {
                    *slot -= 1;
                    pulled.push(SavedFleetUnit {
                        kind,
                        hp,
                        shield: sh,
                    });
                    commands.entity(entity).despawn();
                    removed_ids.push(unit_id);
                }
            }
        } else if let Some(sector_data) = sector_registry.sectors.get_mut(&msg.from_sector) {
            let mut kept: Vec<SavedGarrisonUnit> =
                Vec::with_capacity(sector_data.garrison_units.len());
            for unit in sector_data.garrison_units.drain(..) {
                let hub_matches = msg.from_hub_id.is_none_or(|hid| unit.hub_id == hid);
                let slot = match unit.kind {
                    FleetUnitKind::VanguardInterceptor => &mut need_v,
                    FleetUnitKind::AegisSupportDrone => &mut need_a,
                    FleetUnitKind::SiegeFrigate => &mut need_f,
                };
                if hub_matches && *slot > 0 {
                    *slot -= 1;
                    pulled.push(SavedFleetUnit {
                        kind: unit.kind,
                        hp: unit.hp,
                        shield: unit.shield,
                    });
                } else {
                    kept.push(unit);
                }
            }
            sector_data.garrison_units = kept;
        }

        if !pulled.is_empty() {
            let duration = calculate_transit_duration(msg.from_sector, msg.to_sector);
            let id = transit_registry.allocate_transit_id();
            transit_registry.squads.push(TransitSquad {
                id,
                from_sector: msg.from_sector,
                to_sector: msg.to_sector,
                target_hub_id: Some(msg.to_hub_id),
                units: pulled,
                remaining_secs: duration,
                total_secs: duration,
            });
        }
    }

    // 4. Handle Tactical RTS Orders (MoveTo, AttackMove, FocusTarget, HoldPosition, EscortFlagship)
    for msg in msgs.order.read() {
        let mut matched: Vec<(Entity, usize, u64, Vec2)> = fleet_q
            .iter()
            .filter(|(_, u, _, hp, _)| {
                !is_destroyed(hp.current)
                    && !removed_ids.contains(&u.id)
                    && if msg.unit_ids.is_empty() {
                        u.assignment == FleetAssignment::FlagshipWing
                    } else {
                        msg.unit_ids.contains(&u.id)
                    }
            })
            .map(|(e, u, pos, _, _)| (e, u.slot_index, u.id, pos.0))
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
                    if let Ok((_, mut unit, _, _, _)) = fleet_q.get_mut(*entity) {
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
                    if let Ok((_, mut unit, _, _, _)) = fleet_q.get_mut(*entity) {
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
                    if let Ok((_, mut unit, _, _, _)) = fleet_q.get_mut(*entity) {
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
                    if let Ok((_, mut unit, _, _, _)) = fleet_q.get_mut(*entity) {
                        unit.order = FleetOrder::HoldPosition(*pos);
                    }
                }
                (centroid / (unit_count as f32), false)
            }
            FleetOrderCommand::EscortFlagship => {
                for (entity, _, _, _) in &matched {
                    if let Ok((_, mut unit, _, _, _)) = fleet_q.get_mut(*entity) {
                        unit.order = FleetOrder::EscortFlagship;
                    }
                }
                (flagship_pos, false)
            }
        };

        msgs.order_issued.write(FleetOrderIssuedMessage {
            target_pos: marker_pos,
            is_attack,
            unit_count,
        });
    }
}

struct FleetAiSnapshot {
    entity: Entity,
    id: u64,
    kind: FleetUnitKind,
    pos: Vec2,
    heading: f32,
    order: FleetOrder,
    assignment: FleetAssignment,
    slot_index: usize,
    sweep_patrol_index: usize,
    fire_cd: f32,
    had_tether: bool,
}

#[derive(SystemParam)]
pub struct SectorSweepCommandMessages<'w, 's> {
    launch: MessageReader<'w, 's, LaunchSectorSweepMessage>,
    assign: MessageReader<'w, 's, AssignUnitsToSweepMessage>,
    toggle_auto: MessageReader<'w, 's, ToggleSectorAutoReinforceMessage>,
    cancel: MessageReader<'w, 's, CancelSectorSweepMessage>,
}

fn sector_sweep_staging_anchor(sector: SectorId, hub_pos: Option<Vec2>) -> Vec2 {
    if let Some(pos) = hub_pos {
        return pos;
    }
    let def = sector_definition(sector);
    if let Some(gate) = def.jump_gates.first() {
        return to_bevy_vec2(gate.position);
    }
    Vec2::new(
        (def.world_bounds.min_x + def.world_bounds.max_x) * 0.5,
        (def.world_bounds.min_y + def.world_bounds.max_y) * 0.5,
    )
}

/// Processes [`LaunchSectorSweepMessage`], [`AssignUnitsToSweepMessage`],
/// [`ToggleSectorAutoReinforceMessage`], and [`CancelSectorSweepMessage`] in `Update`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn process_sector_sweep_commands_system(
    mut commands: Commands,
    active_sector: Res<ActiveSector>,
    mut fleet_state: ResMut<FleetCommandState>,
    mut sector_registry: ResMut<SectorRegistry>,
    mut reserve_state: ResMut<EmpireReserveState>,
    mut msgs: SectorSweepCommandMessages,
    hubs_q: Query<(&MiningHub, &Position2D, &Health), Without<FleetUnit>>,
    mut fleet_q: Query<(Entity, &mut FleetUnit, &Position2D, &Health), Without<MiningHub>>,
) {
    let active = active_sector.current;
    let active_hub_pos = hubs_q
        .iter()
        .find(|(_, _, hp)| !is_destroyed(hp.current))
        .map(|(_, p, _)| p.0);

    let mut active_sector_fleet_count: usize = fleet_q
        .iter()
        .filter(|(_, _, _, hp)| !is_destroyed(hp.current))
        .count();

    // 1. Launch Sector Sweep from Empire Reserves
    for msg in msgs.launch.read() {
        if !sector_supports_outposts(msg.sector)
            || (msg.vanguards == 0 && msg.aegis_drones == 0 && msg.frigates == 0)
        {
            continue;
        }
        if msg.sector == active {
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
            let deployed = (v as usize) + (a as usize) + (f as usize);
            if deployed == 0 {
                continue;
            }
            let anchor = sector_sweep_staging_anchor(active, active_hub_pos);
            let bounds = sector_definition(active).world_bounds;
            let mut spawn_idx = 0usize;
            for (kind, count) in [
                (FleetUnitKind::VanguardInterceptor, v),
                (FleetUnitKind::AegisSupportDrone, a),
                (FleetUnitKind::SiegeFrigate, f),
            ] {
                for _ in 0..count {
                    let angle = (spawn_idx as f32 / deployed.max(1) as f32) * TAU;
                    let radius = 150.0 + ((spawn_idx % 5) as f32) * 26.0;
                    let raw_pos =
                        calculate_garrison_patrol_position(from_bevy_vec2(anchor), angle, radius);
                    let clamped = to_bevy_vec2(clamp_to_world_bounds(raw_pos, bounds));
                    spawn_fleet_unit(
                        &mut commands,
                        &mut fleet_state,
                        kind,
                        clamped,
                        angle,
                        active_sector_fleet_count,
                        FleetOrder::EscortFlagship,
                        FleetAssignment::SectorSweep { sector: active },
                        None,
                        None,
                    );
                    active_sector_fleet_count += 1;
                    spawn_idx += 1;
                }
            }

            let (mut live_v, mut live_a, mut live_f) = (v, a, f);
            for (_, unit, _, hp) in &fleet_q {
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
            let entry = sector_registry.sectors.entry(active).or_default();
            entry.sweep_order = SectorSweepOrder {
                enabled: true,
                target_vanguards: live_v,
                target_aegis: live_a,
                target_frigates: live_f,
                auto_reinforce: msg.auto_reinforce,
                reinforce_threshold_ratio: 0.5,
            };
        } else {
            let entry = sector_registry.sectors.entry(msg.sector).or_default();
            let used = entry.garrison_units.len() + entry.sweep_units.len();
            let headroom = MAX_SECTOR_FLEET_UNITS.saturating_sub(used);
            if headroom == 0 {
                continue;
            }
            let (v, a, f) = reserve_state.pool.take_mixed(
                msg.vanguards,
                msg.aegis_drones,
                msg.frigates,
                headroom,
            );
            if v == 0 && a == 0 && f == 0 {
                continue;
            }
            for (kind, count) in [
                (FleetUnitKind::VanguardInterceptor, v),
                (FleetUnitKind::AegisSupportDrone, a),
                (FleetUnitKind::SiegeFrigate, f),
            ] {
                let ustats = fleet_unit_stats(kind);
                for _ in 0..count {
                    entry.sweep_units.push(SavedFleetUnit {
                        kind,
                        hp: ustats.hp,
                        shield: ustats.shield,
                    });
                }
            }
            let (mut total_v, mut total_a, mut total_f) = (0u32, 0u32, 0u32);
            for u in &entry.sweep_units {
                if u.hp > 0.0 {
                    match u.kind {
                        FleetUnitKind::VanguardInterceptor => total_v += 1,
                        FleetUnitKind::AegisSupportDrone => total_a += 1,
                        FleetUnitKind::SiegeFrigate => total_f += 1,
                    }
                }
            }
            entry.sweep_order = SectorSweepOrder {
                enabled: true,
                target_vanguards: total_v,
                target_aegis: total_a,
                target_frigates: total_f,
                auto_reinforce: msg.auto_reinforce,
                reinforce_threshold_ratio: 0.5,
            };
        }
    }

    // 2. Assign Selected Live Units in Active Sector directly to SectorSweep
    for msg in msgs.assign.read() {
        if !sector_supports_outposts(active) || msg.unit_ids.is_empty() {
            continue;
        }
        let mut assigned_any = false;
        for (_, mut unit, _, hp) in &mut fleet_q {
            if !is_destroyed(hp.current) && msg.unit_ids.contains(&unit.id) {
                unit.assignment = FleetAssignment::SectorSweep { sector: active };
                unit.order = FleetOrder::EscortFlagship;
                assigned_any = true;
            }
        }
        if assigned_any {
            let (mut live_v, mut live_a, mut live_f) = (0u32, 0u32, 0u32);
            for (_, unit, _, hp) in &fleet_q {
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
            let entry = sector_registry.sectors.entry(active).or_default();
            entry.sweep_order = SectorSweepOrder {
                enabled: true,
                target_vanguards: live_v,
                target_aegis: live_a,
                target_frigates: live_f,
                auto_reinforce: msg.auto_reinforce,
                reinforce_threshold_ratio: 0.5,
            };
        }
    }

    // 3. Toggle 50% Auto-Reinforce
    for msg in msgs.toggle_auto.read() {
        if !sector_supports_outposts(msg.sector) {
            continue;
        }
        let entry = sector_registry.sectors.entry(msg.sector).or_default();
        entry.sweep_order.auto_reinforce = msg.auto_reinforce;
    }

    // 4. Cancel Sector Sweep (optionally recalling sweepers back to Reserves)
    let mut despawned: Vec<Entity> = Vec::new();
    for msg in msgs.cancel.read() {
        if !sector_supports_outposts(msg.sector) {
            continue;
        }
        if let Some(entry) = sector_registry.sectors.get_mut(&msg.sector) {
            entry.sweep_order.enabled = false;
            entry.sweep_order.auto_reinforce = false;
            entry.sweep_order.target_vanguards = 0;
            entry.sweep_order.target_aegis = 0;
            entry.sweep_order.target_frigates = 0;
            if msg.sector != active && msg.recall_to_reserve {
                for u in entry.sweep_units.drain(..) {
                    if u.hp > 0.0 {
                        reserve_state.pool.add(u.kind, 1);
                    }
                }
            }
        }
        if msg.sector == active {
            for (entity, mut unit, pos, hp) in &mut fleet_q {
                if is_destroyed(hp.current) || despawned.contains(&entity) {
                    continue;
                }
                if matches!(unit.assignment, FleetAssignment::SectorSweep { .. }) {
                    if msg.recall_to_reserve {
                        reserve_state.pool.add(unit.kind, 1);
                        commands.entity(entity).despawn();
                        despawned.push(entity);
                    } else {
                        unit.order = FleetOrder::HoldPosition(pos.0);
                    }
                }
            }
        }
    }
}

/// Auto-Reinforcement Director ticked every `2.0s` in `SimSet::Ai`: monitors all open sectors with
/// active `SectorSweepOrder`s and automatically deploys replacements from [`EmpireReserveState`]
/// when task-force strength drops to or below 50%.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sector_sweep_reinforce_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    active_sector: Res<ActiveSector>,
    mut fleet_state: ResMut<FleetCommandState>,
    mut sector_registry: ResMut<SectorRegistry>,
    mut reserve_state: ResMut<EmpireReserveState>,
    mut alert_msgs: MessageWriter<EmpireAlertMessage>,
    hubs_q: Query<(&MiningHub, &Position2D, &Health), Without<FleetUnit>>,
    fleet_q: Query<(&FleetUnit, &Health), Without<MiningHub>>,
) {
    let dt = time.delta_secs();
    for data in sector_registry.sectors.values_mut() {
        data.reinforce_cooldown_secs = (data.reinforce_cooldown_secs - dt).max(0.0);
        data.low_reserve_alert_cooldown = (data.low_reserve_alert_cooldown - dt).max(0.0);
    }

    sector_registry.sweep_reinforce_accumulator += dt;
    if sector_registry.sweep_reinforce_accumulator < SWEEP_REINFORCE_TICK_SECS {
        return;
    }
    sector_registry.sweep_reinforce_accumulator -= SWEEP_REINFORCE_TICK_SECS;

    let active = active_sector.current;
    let active_hub_pos = hubs_q
        .iter()
        .find(|(_, _, hp)| !is_destroyed(hp.current))
        .map(|(_, p, _)| p.0);

    let mut active_total_fleet = 0usize;
    let (mut active_sweep_v, mut active_sweep_a, mut active_sweep_f) = (0u32, 0u32, 0u32);
    for (unit, hp) in &fleet_q {
        if is_destroyed(hp.current) {
            continue;
        }
        active_total_fleet += 1;
        if matches!(unit.assignment, FleetAssignment::SectorSweep { .. }) {
            match unit.kind {
                FleetUnitKind::VanguardInterceptor => active_sweep_v += 1,
                FleetUnitKind::AegisSupportDrone => active_sweep_a += 1,
                FleetUnitKind::SiegeFrigate => active_sweep_f += 1,
            }
        }
    }

    for sec in [
        SectorId::FrontierBay,
        SectorId::AmberBelt,
        SectorId::CrimsonRift,
    ] {
        let Some(data) = sector_registry.sectors.get_mut(&sec) else {
            continue;
        };
        let order = data.sweep_order;
        if !order.enabled {
            continue;
        }

        let (live_v, live_a, live_f, available_slots) = if sec == active {
            (
                active_sweep_v,
                active_sweep_a,
                active_sweep_f,
                MAX_SECTOR_FLEET_UNITS.saturating_sub(active_total_fleet),
            )
        } else {
            let (mut sv, mut sa, mut sf) = (0u32, 0u32, 0u32);
            for u in &data.sweep_units {
                if u.hp > 0.0 {
                    match u.kind {
                        FleetUnitKind::VanguardInterceptor => sv += 1,
                        FleetUnitKind::AegisSupportDrone => sa += 1,
                        FleetUnitKind::SiegeFrigate => sf += 1,
                    }
                }
            }
            let used = data.garrison_units.len() + data.sweep_units.len();
            (sv, sa, sf, MAX_SECTOR_FLEET_UNITS.saturating_sub(used))
        };

        let live_sweep_count = live_v + live_a + live_f;
        if live_sweep_count == 0 && !order.auto_reinforce {
            data.sweep_order.enabled = false;
            data.sweep_order.target_vanguards = 0;
            data.sweep_order.target_aegis = 0;
            data.sweep_order.target_frigates = 0;
            if sec != active {
                data.sweep_units.clear();
            }
            continue;
        }
        if !order.auto_reinforce || data.reinforce_cooldown_secs > 0.0 {
            continue;
        }

        let sec_name = sector_definition(sec).name;
        match evaluate_sweep_reinforcement(
            &order,
            live_v,
            live_a,
            live_f,
            &reserve_state.pool,
            available_slots,
        ) {
            ReinforcementDecision::NotNeeded => {}
            ReinforcementDecision::Deploy {
                vanguards,
                aegis_drones,
                frigates,
            } => {
                let (v, a, f) = reserve_state.pool.take_mixed(
                    vanguards,
                    aegis_drones,
                    frigates,
                    available_slots,
                );
                let deployed = (v as usize) + (a as usize) + (f as usize);
                if deployed == 0 {
                    continue;
                }
                if sec == active {
                    let anchor = sector_sweep_staging_anchor(active, active_hub_pos);
                    let bounds = sector_definition(active).world_bounds;
                    let mut spawn_idx = 0usize;
                    for (kind, count) in [
                        (FleetUnitKind::VanguardInterceptor, v),
                        (FleetUnitKind::AegisSupportDrone, a),
                        (FleetUnitKind::SiegeFrigate, f),
                    ] {
                        for _ in 0..count {
                            let angle = (spawn_idx as f32 / deployed.max(1) as f32) * TAU;
                            let radius = 150.0 + ((spawn_idx % 5) as f32) * 26.0;
                            let raw_pos = calculate_garrison_patrol_position(
                                from_bevy_vec2(anchor),
                                angle,
                                radius,
                            );
                            let clamped = to_bevy_vec2(clamp_to_world_bounds(raw_pos, bounds));
                            spawn_fleet_unit(
                                &mut commands,
                                &mut fleet_state,
                                kind,
                                clamped,
                                angle,
                                active_total_fleet,
                                FleetOrder::EscortFlagship,
                                FleetAssignment::SectorSweep { sector: active },
                                None,
                                None,
                            );
                            active_total_fleet += 1;
                            spawn_idx += 1;
                        }
                    }
                } else {
                    for (kind, count) in [
                        (FleetUnitKind::VanguardInterceptor, v),
                        (FleetUnitKind::AegisSupportDrone, a),
                        (FleetUnitKind::SiegeFrigate, f),
                    ] {
                        let ustats = fleet_unit_stats(kind);
                        for _ in 0..count {
                            data.sweep_units.push(SavedFleetUnit {
                                kind,
                                hp: ustats.hp,
                                shield: ustats.shield,
                            });
                        }
                    }
                }
                data.reinforce_cooldown_secs = SWEEP_REINFORCE_COOLDOWN_SECS;
                alert_msgs.write(EmpireAlertMessage {
                    severity: AlertSeverity::Logistics,
                    sector: sec,
                    hub_id: None,
                    title: "SWEEP AUTO-REINFORCED".to_string(),
                    detail: format!("Deployed +{deployed} ships to {sec_name} from Reserves"),
                });
            }
            ReinforcementDecision::ReserveDepleted => {
                if data.low_reserve_alert_cooldown <= 0.0 {
                    data.low_reserve_alert_cooldown = SWEEP_LOW_RESERVE_ALERT_COOLDOWN_SECS;
                    alert_msgs.write(EmpireAlertMessage {
                        severity: AlertSeverity::Warning,
                        sector: sec,
                        hub_id: None,
                        title: "RESERVE DEPLETED".to_string(),
                        detail: format!("{sec_name} Sweep below 50% — no reserve ships available"),
                    });
                }
            }
        }
    }
}

/// Boid-flocking, order execution, garrison patrol/intercept, weapon firing, and Aegis shield-tether AI
/// for all [`FleetUnit`]s. Reuses [`SpatialIndex`] for `O(1)` local neighbor & hostile queries with
/// neighbor checks strictly bounded to [`MAX_BOID_NEIGHBORS`].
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
        Option<&MiningHub>,
    )>,
) {
    let dt = time.delta_secs();
    let elapsed = time.elapsed_secs();
    let frame_scale = dt * 60.0;
    let bounds = config.world_bounds();

    let (flagship_pos, flagship_angle) = combatants_q
        .iter()
        .find_map(|(_, _, pos, _, _, aim, ..)| aim.map(|a| (pos.0, a.angle)))
        .unwrap_or((Vec2::ZERO, 0.0));

    // Map live MiningHub positions for garrison patrol & intercept, and living enemies for SectorSweep fallback
    let mut live_hubs: HashMap<u64, Vec2> = HashMap::new();
    let mut live_enemies: Vec<(Entity, Vec2)> = Vec::new();
    for (ent, c, pos, hp, _, _, _, _, _, hub) in &combatants_q {
        if is_destroyed(hp.current) {
            continue;
        }
        if let Some(h) = hub {
            live_hubs.insert(h.structure_id, pos.0);
        }
        if c.is_targetable && Faction::Player.is_hostile_to(c.faction) {
            live_enemies.push((ent, pos.0));
        }
    }
    let world_rect = Rect::new(
        bounds.min_x,
        bounds.min_y,
        bounds.max_x - bounds.min_x,
        bounds.max_y - bounds.min_y,
    );

    // Snapshot all living fleet units and normalize wing slot indices cleanly
    let mut snapshots: Vec<FleetAiSnapshot> = combatants_q
        .iter()
        .filter_map(|(entity, _, pos, hp, _, _, unit, cd, tether, _)| {
            let u = unit?;
            if is_destroyed(hp.current) {
                return None;
            }
            Some(FleetAiSnapshot {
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
            })
        })
        .collect();

    if snapshots.is_empty() {
        return;
    }

    snapshots.sort_by_key(|s| (s.slot_index, s.entity.to_bits()));
    let total_wing_units = snapshots
        .iter()
        .filter(|s| s.assignment == FleetAssignment::FlagshipWing)
        .count()
        .max(1);
    let mut wing_slot = 0usize;
    for (idx, snap) in snapshots.iter_mut().enumerate() {
        if snap.assignment == FleetAssignment::FlagshipWing {
            snap.slot_index = wing_slot;
            wing_slot += 1;
        } else {
            snap.slot_index = idx;
        }
    }

    let mut nearby: Vec<Entity> = Vec::with_capacity(32);
    let mut neighbor_positions: Vec<Position> = Vec::with_capacity(MAX_BOID_NEIGHBORS);

    let mut movement_updates: Vec<(Entity, Vec2, f32, FleetOrder, usize, usize, f32)> =
        Vec::with_capacity(snapshots.len());
    let mut projectiles_to_spawn: Vec<(Vec2, LaserProjectile)> = Vec::new();
    let mut heal_ops: Vec<(Entity, f32)> = Vec::new();
    let mut tether_updates: Vec<(Entity, Option<(Entity, Vec2)>)> = Vec::new();

    for snap in &snapshots {
        let stats = fleet_unit_stats(snap.kind);
        let is_support = stats.shield_heal_rate > 0.0;
        let mut next_order = snap.order;
        let mut next_patrol_index = snap.sweep_patrol_index;
        let mut next_cd = (snap.fire_cd - dt).max(0.0);

        // 1. Gather up to MAX_BOID_NEIGHBORS nearby allied positions via SpatialIndex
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
                if neighbor_positions.len() >= MAX_BOID_NEIGHBORS {
                    break;
                }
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

        let goal_pos: Vec2 = if matches!(snap.assignment, FleetAssignment::SectorSweep { .. })
            && !has_explicit_override
        {
            if is_support {
                // Aegis Support Drone: follow nearest allied SectorSweep combat ship
                let nearest_combat_sweeper = snapshots
                    .iter()
                    .filter(|other| {
                        other.entity != snap.entity
                            && matches!(other.assignment, FleetAssignment::SectorSweep { .. })
                            && fleet_unit_stats(other.kind).shield_heal_rate == 0.0
                    })
                    .min_by(|a, b| {
                        a.pos
                            .distance_squared(snap.pos)
                            .total_cmp(&b.pos.distance_squared(snap.pos))
                    });
                if let Some(ally) = nearest_combat_sweeper {
                    let offset_dir = (snap.pos - ally.pos).normalize_or(Vec2::X);
                    ally.pos + offset_dir * 85.0
                } else {
                    let wp = to_bevy_vec2(calculate_sweep_patrol_waypoint(
                        world_rect,
                        next_patrol_index,
                    ));
                    if snap.pos.distance(wp) <= SWEEP_WAYPOINT_ARRIVAL_RADIUS {
                        next_patrol_index = (next_patrol_index + 1) % 6;
                    }
                    wp
                }
            } else {
                // Vanguard & Siege Frigate: hunt nearest enemy via SpatialIndex (950px),
                // fallback to nearest live enemy in sector, else roam 6-point patrol grid.
                let mut sweep_target = nearest_hostile;
                if sweep_target.is_none() {
                    spatial_index.query_radius(snap.pos, SWEEP_SCAN_RADIUS, &mut nearby);
                    for &cand in &nearby {
                        if let Ok((_, cand_c, cand_pos, cand_hp, ..)) = combatants_q.get(cand)
                            && cand_c.is_targetable
                            && !is_destroyed(cand_hp.current)
                            && Faction::Player.is_hostile_to(cand_c.faction)
                        {
                            let dist = snap.pos.distance(cand_pos.0);
                            if dist <= SWEEP_SCAN_RADIUS
                                && sweep_target.is_none_or(|(_, _, best_d)| dist < best_d)
                            {
                                sweep_target = Some((cand, cand_pos.0, dist));
                            }
                        }
                    }
                }
                if sweep_target.is_none() {
                    for &(e_ent, e_pos) in &live_enemies {
                        let dist = snap.pos.distance(e_pos);
                        if sweep_target.is_none_or(|(_, _, best_d)| dist < best_d) {
                            sweep_target = Some((e_ent, e_pos, dist));
                        }
                    }
                }

                if let Some((h_ent, h_pos, h_dist)) = sweep_target {
                    if h_dist <= stats.range {
                        combat_target = Some((h_ent, h_pos, h_dist));
                    }
                    let approach_dir = (snap.pos - h_pos).normalize_or_zero();
                    h_pos + approach_dir * (stats.range * 0.78)
                } else {
                    let wp = to_bevy_vec2(calculate_sweep_patrol_waypoint(
                        world_rect,
                        next_patrol_index,
                    ));
                    if snap.pos.distance(wp) <= SWEEP_WAYPOINT_ARRIVAL_RADIUS {
                        next_patrol_index = (next_patrol_index + 1) % 6;
                    }
                    wp
                }
            }
        } else if let FleetAssignment::Garrison { hub_id, .. } = snap.assignment
            && !has_explicit_override
        {
            if let Some(&hub_pos) = live_hubs.get(&hub_id) {
                // Orbit parent MiningHub (radius 180..280px) & auto-intercept hostiles within 560px of hub
                let orbit_radius = 180.0 + ((snap.id % 5) as f32) * 25.0;
                let orbit_angle = elapsed * 0.35 + (snap.id as f32) * 1.15;
                let patrol_pos = to_bevy_vec2(calculate_garrison_patrol_position(
                    from_bevy_vec2(hub_pos),
                    orbit_angle,
                    orbit_radius,
                ));

                // Check for hostiles within GARRISON_INTERCEPT_RADIUS (560px) of the parent hub
                let mut hub_threat: Option<(Entity, Vec2, f32)> = None;
                if !is_support {
                    if let Some((h_ent, h_pos, h_dist)) = nearest_hostile
                        && h_pos.distance(hub_pos) <= GARRISON_INTERCEPT_RADIUS
                    {
                        hub_threat = Some((h_ent, h_pos, h_dist));
                    } else {
                        spatial_index.query_radius(hub_pos, GARRISON_INTERCEPT_RADIUS, &mut nearby);
                        for &cand in &nearby {
                            if let Ok((_, cand_c, cand_pos, cand_hp, ..)) = combatants_q.get(cand)
                                && cand_c.is_targetable
                                && !is_destroyed(cand_hp.current)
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
                        combat_target = Some((h_ent, h_pos, h_dist));
                    }
                    let approach_dir = (snap.pos - h_pos).normalize_or_zero();
                    h_pos + approach_dir * (stats.range * 0.78)
                } else {
                    patrol_pos
                }
            } else {
                // Parent hub destroyed: hold position around last patrol point & defend in weapon range
                if let Some((h_ent, h_pos, h_dist)) = nearest_hostile
                    && h_dist <= stats.range
                {
                    combat_target = Some((h_ent, h_pos, h_dist));
                }
                match snap.order {
                    FleetOrder::HoldPosition(anchor) => anchor,
                    _ => snap.pos,
                }
            }
        } else {
            match snap.order {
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
                    } else if matches!(
                        snap.assignment,
                        FleetAssignment::Garrison { .. } | FleetAssignment::SectorSweep { .. }
                    ) {
                        next_order = FleetOrder::EscortFlagship;
                        snap.pos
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
            next_patrol_index,
            next_cd,
        ));
    }

    // Apply movement, heading, order, slot_index, sweep_patrol_index, and fire cooldown updates
    for (entity, next_pos, next_heading, next_order, slot_index, sweep_patrol_index, next_cd) in
        movement_updates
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

/// Ticks all active cross-sector troop transit squads in `SimSet::Ai`, deploying arrived units
/// into the active sector or destination sector's persisted garrison and emitting [`TransitSquadArrivedMessage`].
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn fleet_transit_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    active_sector: Res<ActiveSector>,
    mut fleet_state: ResMut<FleetCommandState>,
    mut sector_registry: ResMut<SectorRegistry>,
    mut transit_registry: ResMut<FleetTransitRegistry>,
    mut arrived_msgs: MessageWriter<TransitSquadArrivedMessage>,
    mut alert_msgs: MessageWriter<EmpireAlertMessage>,
    fleet_q: Query<&Health, With<FleetUnit>>,
    hubs_q: Query<(&MiningHub, &Position2D, &Health), Without<FleetUnit>>,
) {
    if transit_registry.squads.is_empty() {
        return;
    }

    let dt = time.delta_secs();
    let mut arrived: Vec<TransitSquad> = Vec::new();
    let mut remaining: Vec<TransitSquad> = Vec::with_capacity(transit_registry.squads.len());

    for mut squad in transit_registry.squads.drain(..) {
        squad.remaining_secs -= dt;
        if squad.remaining_secs <= 0.0 {
            arrived.push(squad);
        } else {
            remaining.push(squad);
        }
    }
    transit_registry.squads = remaining;

    if arrived.is_empty() {
        return;
    }

    let mut active_fleet_count = fleet_q
        .iter()
        .filter(|hp| !is_destroyed(hp.current))
        .count();

    for squad in arrived {
        let target_hub_id = squad.target_hub_id.unwrap_or(0);
        let mut deployed_count = 0usize;

        if squad.to_sector == active_sector.current {
            let bounds = sector_definition(squad.to_sector).world_bounds;
            let anchor = hubs_q
                .iter()
                .find(|(h, _, hp)| h.structure_id == target_hub_id && !is_destroyed(hp.current))
                .map(|(_, p, _)| p.0)
                .unwrap_or_else(|| {
                    Vec2::new(
                        (bounds.min_x + bounds.max_x) * 0.5,
                        (bounds.min_y + bounds.max_y) * 0.5,
                    )
                });
            let unit_total = squad.units.len().max(1);
            for (idx, u) in squad.units.into_iter().enumerate() {
                if active_fleet_count >= MAX_SECTOR_FLEET_UNITS {
                    break;
                }
                let angle = (idx as f32 / unit_total as f32) * TAU;
                let radius = 190.0 + ((idx % 4) as f32) * 24.0;
                let raw_pos =
                    calculate_garrison_patrol_position(from_bevy_vec2(anchor), angle, radius);
                let clamped = to_bevy_vec2(clamp_to_world_bounds(raw_pos, bounds));
                spawn_fleet_unit(
                    &mut commands,
                    &mut fleet_state,
                    u.kind,
                    clamped,
                    angle,
                    active_fleet_count,
                    FleetOrder::EscortFlagship,
                    FleetAssignment::Garrison {
                        sector: squad.to_sector,
                        hub_id: target_hub_id,
                    },
                    Some(u.hp),
                    Some(u.shield),
                );
                active_fleet_count += 1;
                deployed_count += 1;
            }
        } else {
            let entry = sector_registry.sectors.entry(squad.to_sector).or_default();
            for u in squad.units {
                if entry.garrison_units.len() >= MAX_SECTOR_FLEET_UNITS {
                    break;
                }
                entry.garrison_units.push(SavedGarrisonUnit {
                    kind: u.kind,
                    hp: u.hp,
                    shield: u.shield,
                    hub_id: target_hub_id,
                });
                deployed_count += 1;
            }
        }

        if deployed_count > 0 {
            arrived_msgs.write(TransitSquadArrivedMessage {
                to_sector: squad.to_sector,
                hub_id: squad.target_hub_id,
                unit_count: deployed_count,
            });
            let def = sector_definition(squad.to_sector);
            let noun = if deployed_count == 1 { "ship" } else { "ships" };
            alert_msgs.write(EmpireAlertMessage {
                severity: AlertSeverity::Logistics,
                sector: squad.to_sector,
                hub_id: squad.target_hub_id,
                title: "REINFORCEMENTS ARRIVED".to_string(),
                detail: format!("{deployed_count} {noun} arrived in {}", def.name),
            });
        }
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
