//! Sector Sweep task-force command handling and periodic auto-reinforcement director.

use std::f32::consts::TAU;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::empire::AlertSeverity;
use domain::fleet::{
    FleetAssignment, FleetUnitKind, MAX_SECTOR_FLEET_UNITS, ReinforcementDecision,
    SavedGarrisonUnit, SectorSweepOrder, calculate_garrison_patrol_position,
    evaluate_sweep_reinforcement, fleet_unit_stats,
};
use domain::industry::{StructureKind, sector_supports_outposts};
use domain::movement::clamp_to_world_bounds;
use domain::save::SavedFleetUnit;
use domain::sector::{SectorId, sector_definition};

use crate::components::{FleetOrder, FleetUnit, Health, MiningHub, Position2D};
use crate::messages::{
    AssignUnitsToSweepMessage, CancelSectorSweepMessage, EmpireAlertMessage,
    LaunchSectorSweepMessage, ToggleSectorAutoReinforceMessage,
};
use crate::resources::{
    ActiveSector, EmpireReserveState, FleetCommandState, SectorRegistry, SimClockTimers,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::{FleetSpawnParams, spawn_fleet_unit};

const SWEEP_REINFORCE_TICK_SECS: f32 = 2.0;
const SWEEP_REINFORCE_COOLDOWN_SECS: f32 = 8.0;
const SWEEP_LOW_RESERVE_ALERT_COOLDOWN_SECS: f32 = 90.0;

#[derive(SystemParam)]
pub struct SectorSweepCommandMessages<'w, 's> {
    launch: MessageReader<'w, 's, LaunchSectorSweepMessage>,
    assign: MessageReader<'w, 's, AssignUnitsToSweepMessage>,
    toggle_auto: MessageReader<'w, 's, ToggleSectorAutoReinforceMessage>,
    cancel: MessageReader<'w, 's, CancelSectorSweepMessage>,
}

#[derive(SystemParam)]
pub struct SweepResources<'w> {
    active_sector: Res<'w, ActiveSector>,
    fleet_state: ResMut<'w, FleetCommandState>,
    sector_registry: ResMut<'w, SectorRegistry>,
    reserve_state: ResMut<'w, EmpireReserveState>,
}

type SweepHubQuery<'w, 's> =
    Query<'w, 's, (&'static MiningHub, &'static Position2D, &'static Health), Without<FleetUnit>>;
type SweepFleetMutQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut FleetUnit,
        &'static Position2D,
        &'static Health,
    ),
    Without<MiningHub>,
>;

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

fn spawn_active_sweep_wave(
    commands: &mut Commands,
    fleet_state: &mut FleetCommandState,
    active: SectorId,
    active_hub_pos: Option<Vec2>,
    counts: (u32, u32, u32),
    active_sector_fleet_count: &mut usize,
) {
    let (v, a, f) = counts;
    let deployed = (v as usize) + (a as usize) + (f as usize);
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
            let raw_pos = calculate_garrison_patrol_position(from_bevy_vec2(anchor), angle, radius);
            let clamped = to_bevy_vec2(clamp_to_world_bounds(raw_pos, bounds));
            spawn_fleet_unit(
                commands,
                fleet_state,
                FleetSpawnParams {
                    kind,
                    pos: clamped,
                    heading: angle,
                    slot_index: *active_sector_fleet_count,
                    order: FleetOrder::EscortFlagship,
                    assignment: FleetAssignment::SectorSweep { sector: active },
                    hp_override: None,
                    shield_override: None,
                },
            );
            *active_sector_fleet_count += 1;
            spawn_idx += 1;
        }
    }
}

/// Processes [`LaunchSectorSweepMessage`], [`AssignUnitsToSweepMessage`],
/// [`ToggleSectorAutoReinforceMessage`], and [`CancelSectorSweepMessage`] in `Update`.
pub fn process_sector_sweep_commands_system(
    mut commands: Commands,
    mut res: SweepResources,
    mut msgs: SectorSweepCommandMessages,
    hubs_q: SweepHubQuery,
    mut fleet_q: SweepFleetMutQuery,
) {
    let active = res.active_sector.current;
    let active_hub_pos = hubs_q
        .iter()
        .find(|(_, _, hp)| !is_destroyed(hp.current))
        .map(|(_, p, _)| p.0);

    let mut active_sector_fleet_count: usize = fleet_q
        .iter()
        .filter(|(_, _, _, hp)| !is_destroyed(hp.current))
        .count();

    // 1. Launch Sector Sweep from Empire Reserves (deduplicated per sector within the same frame)
    let mut launched_sectors: Vec<SectorId> = Vec::new();
    for msg in msgs.launch.read() {
        if !sector_supports_outposts(msg.sector)
            || launched_sectors.contains(&msg.sector)
            || (msg.vanguards == 0 && msg.aegis_drones == 0 && msg.frigates == 0)
        {
            continue;
        }
        launched_sectors.push(msg.sector);
        if msg.sector == active {
            let headroom = MAX_SECTOR_FLEET_UNITS.saturating_sub(active_sector_fleet_count);
            if headroom == 0 {
                continue;
            }
            let (v, a, f) = res.reserve_state.pool.take_mixed(
                msg.vanguards,
                msg.aegis_drones,
                msg.frigates,
                headroom,
            );
            if v == 0 && a == 0 && f == 0 {
                continue;
            }
            spawn_active_sweep_wave(
                &mut commands,
                &mut res.fleet_state,
                active,
                active_hub_pos,
                (v, a, f),
                &mut active_sector_fleet_count,
            );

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
            let entry = res.sector_registry.sectors.entry(active).or_default();
            entry.sweep_order = SectorSweepOrder {
                enabled: true,
                target_vanguards: live_v,
                target_aegis: live_a,
                target_frigates: live_f,
                auto_reinforce: msg.auto_reinforce,
                reinforce_threshold_ratio: 0.5,
            };
        } else {
            let entry = res.sector_registry.sectors.entry(msg.sector).or_default();
            let used = entry.garrison_units.len() + entry.sweep_units.len();
            let headroom = MAX_SECTOR_FLEET_UNITS.saturating_sub(used);
            if headroom == 0 {
                continue;
            }
            let (v, a, f) = res.reserve_state.pool.take_mixed(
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
            let entry = res.sector_registry.sectors.entry(active).or_default();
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
        let entry = res.sector_registry.sectors.entry(msg.sector).or_default();
        entry.sweep_order.auto_reinforce = msg.auto_reinforce;
    }

    // 4. Cancel Sector Sweep (optionally recalling sweepers back to Reserves, or converting to Garrison)
    let active_live_hubs: Vec<(u64, Vec2)> = hubs_q
        .iter()
        .filter(|(_, _, hp)| !is_destroyed(hp.current))
        .map(|(h, p, _)| (h.structure_id, p.0))
        .collect();
    let mut despawned: Vec<Entity> = Vec::new();
    for msg in msgs.cancel.read() {
        if !sector_supports_outposts(msg.sector) {
            continue;
        }
        if let Some(entry) = res.sector_registry.sectors.get_mut(&msg.sector) {
            entry.sweep_order.enabled = false;
            entry.sweep_order.auto_reinforce = false;
            entry.sweep_order.target_vanguards = 0;
            entry.sweep_order.target_aegis = 0;
            entry.sweep_order.target_frigates = 0;
            if msg.sector != active {
                if msg.recall_to_reserve {
                    for u in entry.sweep_units.drain(..) {
                        if u.hp > 0.0 {
                            res.reserve_state.pool.add(u.kind, 1);
                        }
                    }
                } else {
                    let fallback_hub_id = entry
                        .structures
                        .iter()
                        .find(|s| s.kind == StructureKind::MiningHub && s.hp > 0.0)
                        .map_or(0, |s| s.structure_id);
                    for u in entry.sweep_units.drain(..) {
                        if u.hp <= 0.0 {
                            continue;
                        }
                        if entry.garrison_units.len() < MAX_SECTOR_FLEET_UNITS {
                            entry.garrison_units.push(SavedGarrisonUnit {
                                kind: u.kind,
                                hp: u.hp,
                                shield: u.shield,
                                hub_id: fallback_hub_id,
                            });
                        } else {
                            res.reserve_state.pool.add(u.kind, 1);
                        }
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
                        res.reserve_state.pool.add(unit.kind, 1);
                        commands.entity(entity).despawn();
                        despawned.push(entity);
                    } else {
                        let nearest_hub_id = active_live_hubs
                            .iter()
                            .min_by(|(_, a), (_, b)| {
                                a.distance_squared(pos.0)
                                    .total_cmp(&b.distance_squared(pos.0))
                            })
                            .map_or(0, |(id, _)| *id);
                        unit.assignment = FleetAssignment::Garrison {
                            sector: active,
                            hub_id: nearest_hub_id,
                        };
                        unit.order = if nearest_hub_id > 0 {
                            FleetOrder::EscortFlagship
                        } else {
                            FleetOrder::HoldPosition(pos.0)
                        };
                    }
                }
            }
        }
    }
}

/// Auto-Reinforcement Director ticked every `2.0s` in `SimSet::Ai`: monitors all open sectors with
/// active `SectorSweepOrder`s and automatically deploys replacements from [`EmpireReserveState`]
/// when task-force strength drops to or below 50%.
pub fn sector_sweep_reinforce_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut res: SweepResources,
    mut clock_timers: ResMut<SimClockTimers>,
    mut alert_msgs: MessageWriter<EmpireAlertMessage>,
    hubs_q: SweepHubQuery,
    fleet_q: Query<(&FleetUnit, &Health), Without<MiningHub>>,
) {
    let dt = time.delta_secs();
    clock_timers.sweep_reinforce_accumulator += dt;
    if clock_timers.sweep_reinforce_accumulator < SWEEP_REINFORCE_TICK_SECS {
        return;
    }
    let step_secs = clock_timers.sweep_reinforce_accumulator;
    clock_timers.sweep_reinforce_accumulator = 0.0;

    // Only touch SectorRegistry mutably if any sweep order or cooldown actually exists
    let has_any_sweep_or_cd = res.sector_registry.sectors.values().any(|d| {
        d.sweep_order.enabled
            || d.reinforce_cooldown_secs > 0.0
            || d.low_reserve_alert_cooldown > 0.0
    });
    if !has_any_sweep_or_cd {
        return;
    }

    for data in res.sector_registry.sectors.values_mut() {
        data.reinforce_cooldown_secs = (data.reinforce_cooldown_secs - step_secs).max(0.0);
        data.low_reserve_alert_cooldown = (data.low_reserve_alert_cooldown - step_secs).max(0.0);
    }

    let active = res.active_sector.current;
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
        let Some(data) = res.sector_registry.sectors.get_mut(&sec) else {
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
            &res.reserve_state.pool,
            available_slots,
        ) {
            ReinforcementDecision::NotNeeded => {}
            ReinforcementDecision::Deploy {
                vanguards,
                aegis_drones,
                frigates,
            } => {
                let (v, a, f) = res.reserve_state.pool.take_mixed(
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
                    spawn_active_sweep_wave(
                        &mut commands,
                        &mut res.fleet_state,
                        active,
                        active_hub_pos,
                        (v, a, f),
                        &mut active_total_fleet,
                    );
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
