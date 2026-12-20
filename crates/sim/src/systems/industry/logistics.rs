//! Outpost logistics command handlers: reserve deploy/recall, factory pause/output toggles,
//! and whole-outpost paid repair across active and off-screen sectors.

use std::f32::consts::TAU;

use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::empire::{
    AlertSeverity, factory_belongs_to_hub, structure_belongs_to_outpost, turret_belongs_to_hub,
};
use domain::fleet::{
    FleetAssignment, FleetUnitKind, MAX_SECTOR_FLEET_UNITS, SavedGarrisonUnit,
    calculate_garrison_patrol_position, fleet_unit_stats,
};
use domain::industry::{
    FactoryKind, StructureKind, sector_supports_outposts, structure_max_pools, structure_stats,
};
use domain::movement::clamp_to_world_bounds;
use domain::sector::{SectorId, sector_definition};

use crate::components::FleetOrder;
use crate::messages::{
    DeployFromReserveMessage, EmpireAlertMessage, RecallToReserveMessage, RepairOutpostAllMessage,
    RepairStructureMessage, SetFactoryPausedMessage, SetShipyardOutputModeMessage,
};
use crate::resources::{SectorRaidState, SectorRegistry};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::super::fleet::{FleetSpawnParams, spawn_fleet_unit};
use super::commands::{OutpostCommandQueries, OutpostCommandResources};
use super::structure_repair_cost;

fn sector_under_active_raid(sector: SectorId, raid_state: &SectorRaidState) -> bool {
    raid_state.active_raid_sector == Some(sector)
        || raid_state
            .offscreen_raids
            .iter()
            .any(|r| r.sector == sector)
}

pub(super) fn handle_deploy_from_reserve(
    commands: &mut Commands,
    sector: SectorId,
    res: &mut OutpostCommandResources,
    deploy_msgs: &mut MessageReader<DeployFromReserveMessage>,
    q: &OutpostCommandQueries,
) {
    let mut active_sector_fleet_count: usize = q
        .fleet
        .iter()
        .filter(|(_, _, _, hp)| !is_destroyed(hp.current))
        .count();
    for msg in deploy_msgs.read() {
        if !sector_supports_outposts(msg.sector)
            || sector_under_active_raid(msg.sector, &res.raid_state)
            || (msg.vanguards == 0 && msg.aegis_drones == 0 && msg.frigates == 0)
        {
            continue;
        }
        if msg.sector == sector {
            let Some(hub_pos) = q
                .hubs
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
            let (v, a, f) = res.reserve_state.pool.take_mixed(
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
                        commands,
                        &mut res.fleet_state,
                        FleetSpawnParams {
                            kind,
                            pos: clamped,
                            heading: angle,
                            slot_index: active_sector_fleet_count,
                            order: FleetOrder::EscortFlagship,
                            assignment: FleetAssignment::Garrison {
                                sector,
                                hub_id: msg.hub_id,
                            },
                            hp_override: None,
                            shield_override: None,
                        },
                    );
                    active_sector_fleet_count += 1;
                    spawn_idx += 1;
                }
            }
        } else if let Some(entry) = res.registry.sectors.get_mut(&msg.sector) {
            let hub_exists = entry.structures.iter().any(|s| {
                s.kind == StructureKind::MiningHub && s.structure_id == msg.hub_id && s.hp > 0.0
            });
            if !hub_exists {
                continue;
            }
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
}

pub(super) fn handle_recall_to_reserve(
    commands: &mut Commands,
    sector: SectorId,
    res: &mut OutpostCommandResources,
    recall_msgs: &mut MessageReader<RecallToReserveMessage>,
    q: &OutpostCommandQueries,
) {
    let mut recalled_entities: Vec<Entity> = Vec::new();
    for msg in recall_msgs.read() {
        if !sector_supports_outposts(msg.sector)
            || sector_under_active_raid(msg.sector, &res.raid_state)
        {
            continue;
        }
        if msg.sector == sector {
            for (entity, unit, _, hp) in &q.fleet {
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
                if u_sec != msg.sector || msg.hub_id.is_some_and(|h| u_hub != h) {
                    continue;
                }
                let matched = match msg.unit_ids {
                    Some(ref ids) => ids.contains(&unit.id),
                    None => msg.recall_all_garrison,
                };
                if matched {
                    res.reserve_state.pool.add(unit.kind, 1);
                    commands.entity(entity).despawn();
                    recalled_entities.push(entity);
                }
            }
        } else if msg.recall_all_garrison
            && let Some(entry) = res.registry.sectors.get_mut(&msg.sector)
        {
            let mut kept = Vec::with_capacity(entry.garrison_units.len());
            for u in entry.garrison_units.drain(..) {
                if u.hp > 0.0 && msg.hub_id.is_none_or(|target_hub| u.hub_id == target_hub) {
                    res.reserve_state.pool.add(u.kind, 1);
                } else {
                    kept.push(u);
                }
            }
            entry.garrison_units = kept;
        }
    }
}

pub(super) fn handle_factory_toggles(
    registry: &mut ResMut<'_, SectorRegistry>,
    set_paused: &mut MessageReader<SetFactoryPausedMessage>,
    set_output_mode: &mut MessageReader<SetShipyardOutputModeMessage>,
    q: &mut OutpostCommandQueries,
) {
    for msg in set_paused.read() {
        if msg.structure_id == 0 {
            continue;
        }
        for (_, mut factory, _, hp, _) in &mut q.factories {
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

    for msg in set_output_mode.read() {
        if msg.structure_id == 0 {
            continue;
        }
        for (_, mut factory, _, hp, _) in &mut q.factories {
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
}

pub(super) fn handle_repair_outpost_all(
    sector: SectorId,
    res: &mut OutpostCommandResources,
    repair_msgs: &mut MessageReader<RepairOutpostAllMessage>,
    alert_writer: &mut MessageWriter<EmpireAlertMessage>,
    q: &mut OutpostCommandQueries,
) {
    for msg in repair_msgs.read() {
        if msg.hub_id == 0 || !sector_supports_outposts(msg.sector) {
            continue;
        }
        let (paid_credits, paid_scrap) = if msg.sector == sector {
            let live_hub_count = q
                .hubs
                .iter()
                .filter(|(_, _, _, hp, _)| !is_destroyed(hp.current))
                .count();
            let Some(hub_pos) = q
                .hubs
                .iter()
                .find(|(_, h, _, hp, _)| h.structure_id == msg.hub_id && !is_destroyed(hp.current))
                .map(|(_, _, p, _, _)| p.0)
            else {
                continue;
            };

            let (mut total_credits, mut total_scrap) = (0u32, 0u32);
            for (_, h, _, hp, _) in &q.hubs {
                if h.structure_id == msg.hub_id && !is_destroyed(hp.current) {
                    let (c, s) =
                        structure_repair_cost(StructureKind::MiningHub, hp.current, hp.max);
                    total_credits = total_credits.saturating_add(c);
                    total_scrap = total_scrap.saturating_add(s);
                }
            }
            for (_, f, _, hp, _) in &q.factories {
                if !is_destroyed(hp.current)
                    && factory_belongs_to_hub(f.parent_hub_id, msg.hub_id, live_hub_count)
                {
                    let (c, s) =
                        structure_repair_cost(StructureKind::Factory(f.kind), hp.current, hp.max);
                    total_credits = total_credits.saturating_add(c);
                    total_scrap = total_scrap.saturating_add(s);
                }
            }
            for (_, t, pos, hp, _) in &q.turrets {
                if t.structure_id > 0
                    && !is_destroyed(hp.current)
                    && turret_belongs_to_hub(from_bevy_vec2(pos.0), from_bevy_vec2(hub_pos))
                {
                    let (c, s) =
                        structure_repair_cost(StructureKind::Turret(t.kind), hp.current, hp.max);
                    total_credits = total_credits.saturating_add(c);
                    total_scrap = total_scrap.saturating_add(s);
                }
            }

            if (total_credits == 0 && total_scrap == 0)
                || res.progression.credits < total_credits
                || res.progression.scrap < total_scrap
            {
                continue;
            }

            res.progression.credits -= total_credits;
            res.progression.scrap -= total_scrap;

            let mut repaired_ids: Vec<u64> = Vec::new();
            for (_, h, _, mut hp, _) in &mut q.hubs {
                if h.structure_id == msg.hub_id && !is_destroyed(hp.current) {
                    hp.current = hp.max;
                    repaired_ids.push(h.structure_id);
                }
            }
            for (_, f, _, mut hp, _) in &mut q.factories {
                if !is_destroyed(hp.current)
                    && factory_belongs_to_hub(f.parent_hub_id, msg.hub_id, live_hub_count)
                {
                    hp.current = hp.max;
                    repaired_ids.push(f.structure_id);
                }
            }
            for (_, t, pos, mut hp, _) in &mut q.turrets {
                if t.structure_id > 0
                    && !is_destroyed(hp.current)
                    && turret_belongs_to_hub(from_bevy_vec2(pos.0), from_bevy_vec2(hub_pos))
                {
                    hp.current = hp.max;
                    repaired_ids.push(t.structure_id);
                }
            }

            if let Some(entry) = res.registry.sectors.get_mut(&sector) {
                for saved in &mut entry.structures {
                    if repaired_ids.contains(&saved.structure_id) {
                        let (max_hp, _) = structure_max_pools(saved.kind, saved.tier);
                        saved.hp = max_hp;
                    }
                }
            }
            (total_credits, total_scrap)
        } else {
            let Some(entry) = res.registry.sectors.get_mut(&msg.sector) else {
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

            let (mut total_credits, mut total_scrap) = (0u32, 0u32);
            let mut target_indices: Vec<usize> = Vec::new();
            for (idx, st) in entry.structures.iter().enumerate() {
                if st.hp <= 0.0 {
                    continue;
                }
                if structure_belongs_to_outpost(
                    st.kind,
                    st.structure_id,
                    st.parent_hub_id,
                    st.position,
                    msg.hub_id,
                    hub_pos,
                    live_hub_count,
                ) {
                    let (max_hp, _) = structure_max_pools(st.kind, st.tier);
                    let (c, s) = structure_repair_cost(st.kind, st.hp, max_hp);
                    total_credits = total_credits.saturating_add(c);
                    total_scrap = total_scrap.saturating_add(s);
                    target_indices.push(idx);
                }
            }

            if (total_credits == 0 && total_scrap == 0)
                || res.progression.credits < total_credits
                || res.progression.scrap < total_scrap
            {
                continue;
            }

            res.progression.credits -= total_credits;
            res.progression.scrap -= total_scrap;
            for idx in target_indices {
                let st = &mut entry.structures[idx];
                let (max_hp, _) = structure_max_pools(st.kind, st.tier);
                st.hp = max_hp;
            }
            (total_credits, total_scrap)
        };

        if let Some(outpost) = res
            .empire_cache
            .outposts
            .iter_mut()
            .find(|o| o.sector == msg.sector && o.hub_id == msg.hub_id)
        {
            outpost.hp = outpost.max_hp;
            outpost.lowest_structure_hp_ratio = 1.0;
            outpost.repair_credits = 0;
            outpost.repair_scrap = 0;
            res.empire_cache.revision = res.empire_cache.revision.wrapping_add(1);
        }
        res.clock_timers.overview_refresh_timer = 0.0;

        let def = sector_definition(msg.sector);
        alert_writer.write(EmpireAlertMessage {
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
}

pub(super) fn handle_repair_single_structure(
    sector: SectorId,
    sold_ids: &[u64],
    res: &mut OutpostCommandResources,
    repair_msgs: &mut MessageReader<RepairStructureMessage>,
    alert_writer: &mut MessageWriter<EmpireAlertMessage>,
    q: &mut OutpostCommandQueries,
) {
    for msg in repair_msgs.read() {
        if msg.structure_id == 0 || sold_ids.contains(&msg.structure_id) {
            continue;
        }
        let mut repaired_info: Option<(StructureKind, Option<u64>, u32, u32, f32)> = None;

        for (_, hub, _, mut hp, _) in &mut q.hubs {
            if hub.structure_id == msg.structure_id && !is_destroyed(hp.current) {
                let (c, s) = structure_repair_cost(StructureKind::MiningHub, hp.current, hp.max);
                if (c > 0 || s > 0) && res.progression.credits >= c && res.progression.scrap >= s {
                    res.progression.credits -= c;
                    res.progression.scrap -= s;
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
            for (_, factory, _, mut hp, _) in &mut q.factories {
                if factory.structure_id == msg.structure_id && !is_destroyed(hp.current) {
                    let kind = StructureKind::Factory(factory.kind);
                    let (c, s) = structure_repair_cost(kind, hp.current, hp.max);
                    if (c > 0 || s > 0)
                        && res.progression.credits >= c
                        && res.progression.scrap >= s
                    {
                        res.progression.credits -= c;
                        res.progression.scrap -= s;
                        hp.current = hp.max;
                        let hub_id = (factory.parent_hub_id > 0).then_some(factory.parent_hub_id);
                        repaired_info = Some((kind, hub_id, c, s, hp.max));
                    }
                    break;
                }
            }
        }

        if repaired_info.is_none() {
            for (_, turret, _, mut hp, _) in &mut q.turrets {
                if turret.structure_id == msg.structure_id && !is_destroyed(hp.current) {
                    let kind = StructureKind::Turret(turret.kind);
                    let (c, s) = structure_repair_cost(kind, hp.current, hp.max);
                    if (c > 0 || s > 0)
                        && res.progression.credits >= c
                        && res.progression.scrap >= s
                    {
                        res.progression.credits -= c;
                        res.progression.scrap -= s;
                        hp.current = hp.max;
                        repaired_info = Some((kind, None, c, s, hp.max));
                    }
                    break;
                }
            }
        }

        if let Some((kind, hub_id, credits, scrap, max_hp)) = repaired_info {
            if let Some(entry) = res.registry.sectors.get_mut(&sector)
                && let Some(saved) = entry
                    .structures
                    .iter_mut()
                    .find(|s| s.structure_id == msg.structure_id)
            {
                saved.hp = max_hp;
            }
            if kind == StructureKind::MiningHub
                && let Some(outpost) = res
                    .empire_cache
                    .outposts
                    .iter_mut()
                    .find(|o| o.sector == sector && o.hub_id == msg.structure_id)
            {
                outpost.hp = outpost.max_hp;
                res.empire_cache.revision = res.empire_cache.revision.wrapping_add(1);
            }
            res.clock_timers.overview_refresh_timer = 0.0;
            let stats = structure_stats(kind);
            alert_writer.write(EmpireAlertMessage {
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
}
