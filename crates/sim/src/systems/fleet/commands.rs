//! Fleet command processing (stances, recruitment, dismissal, garrison assignment/recall,
//! cross-sector transit dispatch, RTS tactical orders) and destruction handling.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::fleet::{
    FleetAssignment, FleetUnitKind, MAX_SECTOR_FLEET_UNITS, SavedGarrisonUnit, TransitSquad,
    calculate_escort_slot_position, calculate_grid_formation_offsets, calculate_transit_duration,
    dismiss_credit_refund, fleet_unit_stats, hull_command_capacity,
};
use domain::industry::{StructureKind, sector_supports_outposts};
use domain::models::Position;
use domain::movement::clamp_to_world_bounds;
use domain::quests::QuestId;
use domain::save::SavedFleetUnit;

use crate::components::{
    AimState, FleetOrder, FleetStance, FleetUnit, Health, MiningHub, Player, Position2D, Shield,
};
use crate::messages::{
    AssignFleetToGarrisonMessage, DismissFleetUnitMessage, DispatchCrossSectorTransitMessage,
    FleetOrderCommand, FleetOrderIssuedMessage, FleetUnitDestroyedMessage, IssueFleetOrderMessage,
    IssueStanceOrderMessage, RecallGarrisonToWingMessage, RecruitFleetUnitMessage,
    SetFleetStanceMessage,
};
use crate::resources::{
    ActiveSector, ConquestState, EmpireReserveState, FleetCommandState, FleetTransitRegistry,
    PendingQuestToasts, PlayerLoadout, PlayerProgression, QuestState, SectorRegistry, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::super::industry::count_total_empire_supply_and_cap;
use super::super::quests::{complete_quest_and_notify, mark_sub_step_and_notify};
use super::{
    FLEET_FORMATION_SPACING, FleetSpawnParams, default_order_for_stance, spawn_fleet_unit,
};

#[derive(SystemParam)]
pub struct FleetCommandMessages<'w, 's> {
    recruit: MessageReader<'w, 's, RecruitFleetUnitMessage>,
    dismiss: MessageReader<'w, 's, DismissFleetUnitMessage>,
    stance: MessageReader<'w, 's, SetFleetStanceMessage>,
    order: MessageReader<'w, 's, IssueFleetOrderMessage>,
    stance_order: MessageReader<'w, 's, IssueStanceOrderMessage>,
    assign_garrison: MessageReader<'w, 's, AssignFleetToGarrisonMessage>,
    recall_garrison: MessageReader<'w, 's, RecallGarrisonToWingMessage>,
    dispatch_transit: MessageReader<'w, 's, DispatchCrossSectorTransitMessage>,
    order_issued: MessageWriter<'w, FleetOrderIssuedMessage>,
}

#[derive(SystemParam)]
pub struct FleetCommandResources<'w> {
    active_sector: Res<'w, ActiveSector>,
    conquest_state: Res<'w, ConquestState>,
    config: Res<'w, WorldConfig>,
    loadout: Res<'w, PlayerLoadout>,
    reserve_state: Res<'w, EmpireReserveState>,
    progression: ResMut<'w, PlayerProgression>,
    fleet_state: ResMut<'w, FleetCommandState>,
    sector_registry: ResMut<'w, SectorRegistry>,
    transit_registry: ResMut<'w, FleetTransitRegistry>,
    quest_state: ResMut<'w, QuestState>,
    quest_toasts: ResMut<'w, PendingQuestToasts>,
}

type HubHealthQuery<'w, 's> =
    Query<'w, 's, (&'static MiningHub, &'static Health), (Without<Player>, Without<FleetUnit>)>;
type TargetPosQuery<'w, 's> =
    Query<'w, 's, &'static Position2D, (Without<Player>, Without<FleetUnit>)>;
type FleetCommandQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut FleetUnit,
        &'static Position2D,
        &'static Health,
        &'static Shield,
    ),
    Without<Player>,
>;

/// Processes [`RecruitFleetUnitMessage`], [`DismissFleetUnitMessage`], [`SetFleetStanceMessage`],
/// [`IssueFleetOrderMessage`], [`AssignFleetToGarrisonMessage`], [`RecallGarrisonToWingMessage`],
/// and [`DispatchCrossSectorTransitMessage`].
/// Runs in `Update` even while [`crate::SimPaused`] is `true` so Shop/Hangar & RTS clicks react immediately.
pub fn process_fleet_commands_system(
    mut commands: Commands,
    mut res: FleetCommandResources,
    mut msgs: FleetCommandMessages,
    player_q: Query<(&Position2D, &AimState), With<Player>>,
    hubs_q: HubHealthQuery,
    target_pos_q: TargetPosQuery,
    mut fleet_q: FleetCommandQuery,
) {
    apply_stance_changes(&mut msgs.stance, &mut res.fleet_state, &mut fleet_q);

    let mut removed_ids = process_dismissals(
        &mut commands,
        &mut msgs.dismiss,
        &mut res.progression,
        &fleet_q,
    );

    process_assign_garrison(
        &mut msgs.assign_garrison,
        res.active_sector.current,
        &hubs_q,
        &removed_ids,
        &mut fleet_q,
    );

    let (mut used_wing_cmd, mut wing_count, mut total_sector_count) =
        count_living_fleet_usage(&fleet_q, &removed_ids);
    let max_cmd = hull_command_capacity(res.loadout.active_hull);

    process_recall_garrison(
        &mut msgs.recall_garrison,
        res.fleet_state.default_stance,
        max_cmd,
        &removed_ids,
        &mut used_wing_cmd,
        &mut wing_count,
        &mut fleet_q,
    );

    let (flagship_pos, flagship_angle) = player_q
        .single()
        .map_or((Vec2::ZERO, 0.0), |(p, aim)| (p.0, aim.angle));
    let bounds = res.config.world_bounds();

    let active_hub_count = hubs_q
        .iter()
        .filter(|(_, hp)| !is_destroyed(hp.current))
        .count();
    let (mut total_empire_ships, global_supply_cap) = count_total_empire_supply_and_cap(
        res.active_sector.current,
        total_sector_count,
        active_hub_count,
        &res.sector_registry,
        &res.transit_registry,
        &res.reserve_state,
        res.conquest_state.liberated_count(),
    );

    for msg in msgs.recruit.read() {
        let stats = fleet_unit_stats(msg.kind);
        if total_sector_count >= MAX_SECTOR_FLEET_UNITS
            || total_empire_ships >= global_supply_cap
            || used_wing_cmd.saturating_add(stats.command_cost) > max_cmd
        {
            continue;
        }
        if res.progression.credits < stats.credit_cost || res.progression.scrap < stats.scrap_cost {
            continue;
        }

        res.progression.credits -= stats.credit_cost;
        res.progression.scrap -= stats.scrap_cost;

        let slot_index = wing_count;
        wing_count += 1;
        total_sector_count += 1;
        total_empire_ships += 1;
        used_wing_cmd = used_wing_cmd.saturating_add(stats.command_cost);

        let raw_slot = calculate_escort_slot_position(
            from_bevy_vec2(flagship_pos),
            flagship_angle,
            slot_index,
            wing_count,
        );
        let spawn_pos = to_bevy_vec2(clamp_to_world_bounds(raw_slot, bounds));
        let order = default_order_for_stance(res.fleet_state.default_stance, spawn_pos);

        spawn_fleet_unit(
            &mut commands,
            &mut res.fleet_state,
            FleetSpawnParams {
                kind: msg.kind,
                pos: spawn_pos,
                heading: flagship_angle,
                slot_index,
                order,
                assignment: FleetAssignment::FlagshipWing,
                hp_override: None,
                shield_override: None,
            },
        );
        complete_quest_and_notify(
            &mut res.quest_state,
            &mut res.quest_toasts,
            QuestId::FirstWingman,
        );
    }

    process_dispatch_transit(
        &mut commands,
        &mut msgs.dispatch_transit,
        &mut res,
        &hubs_q,
        &mut removed_ids,
        &fleet_q,
    );

    if process_tactical_orders(
        &mut msgs.order,
        &mut msgs.order_issued,
        flagship_pos,
        bounds,
        &removed_ids,
        &target_pos_q,
        &mut fleet_q,
    ) {
        mark_sub_step_and_notify(
            &mut res.quest_state,
            &mut res.quest_toasts,
            QuestId::FleetCommand,
            1,
        );
    }

    process_stance_orders(
        &mut msgs.stance_order,
        &mut msgs.order_issued,
        flagship_pos,
        bounds,
        &removed_ids,
        &target_pos_q,
        &mut fleet_q,
    );
}

fn apply_stance_changes(
    stance_msgs: &mut MessageReader<SetFleetStanceMessage>,
    fleet_state: &mut ResMut<'_, FleetCommandState>,
    fleet_q: &mut FleetCommandQuery,
) {
    let mut latest_stance: Option<FleetStance> = None;
    for msg in stance_msgs.read() {
        latest_stance = Some(msg.stance);
    }
    if let Some(stance) = latest_stance {
        fleet_state.default_stance = stance;
        for (_, mut unit, pos, hp, _) in fleet_q {
            if !is_destroyed(hp.current) && unit.assignment == FleetAssignment::FlagshipWing {
                unit.order = default_order_for_stance(stance, pos.0);
            }
        }
    }
}

fn process_dismissals(
    commands: &mut Commands,
    dismiss_msgs: &mut MessageReader<DismissFleetUnitMessage>,
    progression: &mut ResMut<'_, PlayerProgression>,
    fleet_q: &FleetCommandQuery,
) -> Vec<u64> {
    let mut removed_ids: Vec<u64> = Vec::new();
    for msg in dismiss_msgs.read() {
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
    removed_ids
}

fn process_assign_garrison(
    assign_msgs: &mut MessageReader<AssignFleetToGarrisonMessage>,
    active_sector: domain::sector::SectorId,
    hubs_q: &HubHealthQuery,
    removed_ids: &[u64],
    fleet_q: &mut FleetCommandQuery,
) {
    if !sector_supports_outposts(active_sector) {
        assign_msgs.clear();
        return;
    }
    for msg in assign_msgs.read() {
        if msg.unit_ids.is_empty() || msg.hub_id == 0 {
            continue;
        }
        let target_hub_alive = hubs_q
            .iter()
            .any(|(h, hp)| h.structure_id == msg.hub_id && !is_destroyed(hp.current));
        if !target_hub_alive {
            continue;
        }
        for (_, mut unit, _, hp, _) in fleet_q.iter_mut() {
            if !is_destroyed(hp.current)
                && !removed_ids.contains(&unit.id)
                && msg.unit_ids.contains(&unit.id)
            {
                unit.assignment = FleetAssignment::Garrison {
                    sector: active_sector,
                    hub_id: msg.hub_id,
                };
                unit.order = FleetOrder::EscortFlagship;
            }
        }
    }
}

fn count_living_fleet_usage(
    fleet_q: &FleetCommandQuery,
    removed_ids: &[u64],
) -> (u32, usize, usize) {
    let mut used_wing_cmd: u32 = 0;
    let mut wing_count: usize = 0;
    let mut total_sector_count: usize = 0;
    for (_, unit, _, hp, _) in fleet_q {
        if is_destroyed(hp.current) || removed_ids.contains(&unit.id) {
            continue;
        }
        total_sector_count += 1;
        if unit.assignment == FleetAssignment::FlagshipWing {
            used_wing_cmd = used_wing_cmd.saturating_add(fleet_unit_stats(unit.kind).command_cost);
            wing_count += 1;
        }
    }
    (used_wing_cmd, wing_count, total_sector_count)
}

fn process_recall_garrison(
    recall_msgs: &mut MessageReader<RecallGarrisonToWingMessage>,
    default_stance: FleetStance,
    max_cmd: u32,
    removed_ids: &[u64],
    used_wing_cmd: &mut u32,
    wing_count: &mut usize,
    fleet_q: &mut FleetCommandQuery,
) {
    for msg in recall_msgs.read() {
        if msg.unit_ids.is_empty() {
            continue;
        }
        for (_, mut unit, pos, hp, _) in fleet_q.iter_mut() {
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
            unit.order = default_order_for_stance(default_stance, pos.0);
            *used_wing_cmd = used_wing_cmd.saturating_add(cost);
            *wing_count += 1;
        }
    }
}

fn process_dispatch_transit(
    commands: &mut Commands,
    dispatch_msgs: &mut MessageReader<DispatchCrossSectorTransitMessage>,
    res: &mut FleetCommandResources,
    hubs_q: &HubHealthQuery,
    removed_ids: &mut Vec<u64>,
    fleet_q: &FleetCommandQuery,
) {
    let active_sector = res.active_sector.current;
    for msg in dispatch_msgs.read() {
        if !sector_supports_outposts(msg.to_sector) || msg.to_hub_id == 0 {
            continue;
        }
        let dest_hub_alive = if msg.to_sector == active_sector {
            hubs_q
                .iter()
                .any(|(h, hp)| h.structure_id == msg.to_hub_id && !is_destroyed(hp.current))
        } else {
            res.sector_registry
                .sectors
                .get(&msg.to_sector)
                .is_some_and(|d| {
                    d.structures.iter().any(|s| {
                        s.kind == StructureKind::MiningHub
                            && s.structure_id == msg.to_hub_id
                            && s.hp > 0.0
                    })
                })
        };
        if !dest_hub_alive {
            continue;
        }
        let mut need_v = msg.vanguards;
        let mut need_a = msg.aegis_drones;
        let mut need_f = msg.frigates;
        if need_v == 0 && need_a == 0 && need_f == 0 {
            continue;
        }

        let mut pulled: Vec<SavedFleetUnit> = Vec::new();

        if msg.from_sector == active_sector {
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
        } else if let Some(sector_data) = res.sector_registry.sectors.get_mut(&msg.from_sector) {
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
            let id = res.transit_registry.allocate_transit_id();
            res.transit_registry.squads.push(TransitSquad {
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
}

fn collect_matching_units(
    unit_ids: &[u64],
    removed_ids: &[u64],
    fleet_q: &FleetCommandQuery,
) -> Vec<(Entity, usize, u64, Vec2)> {
    fleet_q
        .iter()
        .filter(|(_, u, _, hp, _)| {
            !is_destroyed(hp.current)
                && !removed_ids.contains(&u.id)
                && if unit_ids.is_empty() {
                    u.assignment == FleetAssignment::FlagshipWing
                } else {
                    unit_ids.contains(&u.id)
                }
        })
        .map(|(e, u, pos, _, _)| (e, u.slot_index, u.id, pos.0))
        .collect()
}

fn apply_order_to_matched(
    order_kind: FleetOrderCommand,
    mut matched: Vec<(Entity, usize, u64, Vec2)>,
    flagship_pos: Vec2,
    bounds: domain::models::WorldBounds,
    target_pos_q: &TargetPosQuery,
    order_issued: &mut MessageWriter<FleetOrderIssuedMessage>,
    fleet_q: &mut FleetCommandQuery,
) {
    matched.sort_by_key(|(_, slot, id, _)| (*slot, *id));

    let offsets = calculate_grid_formation_offsets(matched.len(), FLEET_FORMATION_SPACING);
    let unit_count = matched.len();

    let (marker_pos, is_attack) = match order_kind {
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

    order_issued.write(FleetOrderIssuedMessage {
        target_pos: marker_pos,
        is_attack,
        unit_count,
    });
}

fn process_tactical_orders(
    order_msgs: &mut MessageReader<IssueFleetOrderMessage>,
    order_issued: &mut MessageWriter<FleetOrderIssuedMessage>,
    flagship_pos: Vec2,
    bounds: domain::models::WorldBounds,
    removed_ids: &[u64],
    target_pos_q: &TargetPosQuery,
    fleet_q: &mut FleetCommandQuery,
) -> bool {
    let mut issued_rts_order = false;
    for msg in order_msgs.read() {
        let matched = collect_matching_units(&msg.unit_ids, removed_ids, fleet_q);
        if matched.is_empty() {
            continue;
        }
        apply_order_to_matched(
            msg.order_kind,
            matched,
            flagship_pos,
            bounds,
            target_pos_q,
            order_issued,
            fleet_q,
        );
        if matches!(
            msg.order_kind,
            FleetOrderCommand::MoveTo(_)
                | FleetOrderCommand::AttackMove(_)
                | FleetOrderCommand::FocusTarget(_)
        ) {
            issued_rts_order = true;
        }
    }
    issued_rts_order
}

fn process_stance_orders(
    stance_order_msgs: &mut MessageReader<IssueStanceOrderMessage>,
    order_issued: &mut MessageWriter<FleetOrderIssuedMessage>,
    flagship_pos: Vec2,
    bounds: domain::models::WorldBounds,
    removed_ids: &[u64],
    target_pos_q: &TargetPosQuery,
    fleet_q: &mut FleetCommandQuery,
) {
    for msg in stance_order_msgs.read() {
        let matched = collect_matching_units(&[], removed_ids, fleet_q);
        if matched.is_empty() {
            continue;
        }
        apply_order_to_matched(
            msg.order_kind,
            matched,
            flagship_pos,
            bounds,
            target_pos_q,
            order_issued,
            fleet_q,
        );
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
