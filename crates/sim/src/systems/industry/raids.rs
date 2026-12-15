//! Contested-sector base raid threat accumulation, live raider wave spawning,
//! gradual off-screen raid resolution, and seamless live-join promotion on warp.

use std::ops::Range;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::{distribute_damage, is_destroyed};
use domain::config::SHIELD_DAMAGE_RATIO;
use domain::empire::{
    AlertSeverity, calculate_defender_power, calculate_offscreen_raid_step,
    calculate_raider_squad_power, count_outpost_defenders, turret_belongs_to_hub,
};
use domain::industry::{
    SavedOffscreenRaid, StructureKind, calculate_raid_plan, mining_hub_tier_stats,
    sector_raid_threat_rate,
};
use domain::models::AlienType;
use domain::movement::clamp_to_world_bounds;
use domain::sector::{SectorId, sector_definition};

use crate::components::{Alien, Health, MiningHub, OutpostFactory, Position2D, RaiderTarget};
use crate::messages::{
    EmpireAlertMessage, OutpostRaidStartedMessage, OutpostStructureDestroyedMessage,
};
use crate::resources::{
    ActiveOffscreenRaid, ActiveSector, ConquestState, DefenseWaveState, NextAlienId,
    SectorRaidState, SectorRegistry, SimClockTimers, SimRng, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::super::spawn_alien_entity;
use super::rebind_offscreen_orphaned_factories;

const OFFSCREEN_RAID_STEP_SECS: f32 = 2.0;

/// Reusable scratch buffers eliminating 60 Hz heap allocations in [`sector_base_raid_system`].
#[derive(Default)]
pub struct RaidTickScratch {
    live_hubs: Vec<(u64, Vec2)>,
    offscreen_hub_ids: Vec<u64>,
    offscreen_sectors: Vec<(SectorId, Range<usize>, usize)>,
    surviving_raids: Vec<ActiveOffscreenRaid>,
}

#[derive(SystemParam)]
pub struct RaidSystemResources<'w> {
    active_sector: Res<'w, ActiveSector>,
    conquest_state: Res<'w, ConquestState>,
    defense_state: Res<'w, DefenseWaveState>,
    config: Res<'w, WorldConfig>,
    rng: ResMut<'w, SimRng>,
    next_alien_id: ResMut<'w, NextAlienId>,
    registry: ResMut<'w, SectorRegistry>,
    raid_state: ResMut<'w, SectorRaidState>,
    clock_timers: ResMut<'w, SimClockTimers>,
}

#[derive(SystemParam)]
pub struct RaidMessages<'w> {
    raid_started: MessageWriter<'w, OutpostRaidStartedMessage>,
    structure_destroyed: MessageWriter<'w, OutpostStructureDestroyedMessage>,
    alerts: MessageWriter<'w, EmpireAlertMessage>,
}

type RaidHubsQuery<'w, 's> = Query<
    'w,
    's,
    (&'static MiningHub, &'static Position2D, &'static Health),
    Without<OutpostFactory>,
>;
type RaidFactoriesQuery<'w, 's> =
    Query<'w, 's, &'static Health, (With<OutpostFactory>, Without<MiningHub>)>;
type LiveRaidersQuery<'w, 's> = Query<
    'w,
    's,
    &'static Health,
    (
        With<Alien>,
        With<RaiderTarget>,
        Without<MiningHub>,
        Without<OutpostFactory>,
    ),
>;

/// Builds raid threat in contested open sectors (`AmberBelt`, `CrimsonRift`) both on-screen
/// and off-screen, spawning live raiders in the active sector and resolving off-screen raids
/// gradually every `2.0s` while emitting [`EmpireAlertMessage`]s.
#[allow(clippy::too_many_arguments)]
pub fn sector_base_raid_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut res: RaidSystemResources,
    mut msgs: RaidMessages,
    hubs_q: RaidHubsQuery,
    factories_q: RaidFactoriesQuery,
    raiders_q: LiveRaidersQuery,
    mut scratch: Local<RaidTickScratch>,
) {
    let dt = time.delta_secs();
    let sector = res.active_sector.current;
    let scratch = &mut *scratch;

    let live_raider_count = raiders_q
        .iter()
        .filter(|hp| !is_destroyed(hp.current))
        .count();
    if res.raid_state.active_raid_sector == Some(sector) {
        if live_raider_count == 0 {
            res.raid_state.active_raid_sector = None;
        }
    } else if res.raid_state.active_raid_sector.is_some() {
        res.raid_state.active_raid_sector = None;
    }

    let raid_already_active =
        res.raid_state.active_raid_sector == Some(sector) || live_raider_count > 0;
    if res.conquest_state.can_experience_raids(sector) && !raid_already_active {
        tick_onscreen_raid(
            &mut commands,
            dt,
            sector,
            &mut res,
            &mut msgs,
            &hubs_q,
            &factories_q,
            scratch,
        );
    }

    tick_offscreen_raid_threat(dt, sector, &mut res, &mut msgs.alerts, scratch);
    step_active_offscreen_raids(dt, sector, &mut res, &mut msgs, scratch);
}

#[allow(clippy::too_many_arguments)]
fn tick_onscreen_raid(
    commands: &mut Commands,
    dt: f32,
    sector: SectorId,
    res: &mut RaidSystemResources,
    msgs: &mut RaidMessages,
    hubs_q: &RaidHubsQuery,
    factories_q: &RaidFactoriesQuery,
    scratch: &mut RaidTickScratch,
) {
    scratch.live_hubs.clear();
    for (h, p, hp) in hubs_q {
        if !is_destroyed(hp.current) {
            scratch.live_hubs.push((h.structure_id, p.0));
        }
    }
    if scratch.live_hubs.is_empty() {
        return;
    }
    let factory_count = factories_q
        .iter()
        .filter(|hp| !is_destroyed(hp.current))
        .count();
    let rate = sector_raid_threat_rate(sector, scratch.live_hubs.len(), factory_count);

    let (triggered, raid_level) = {
        let entry = res.raid_state.sectors.entry(sector).or_default();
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

    let (target_hub_id, target_pos) =
        scratch.live_hubs[(res.rng.next_u64() as usize) % scratch.live_hubs.len()];
    let plan = calculate_raid_plan(sector, scratch.live_hubs.len() + factory_count, raid_level);
    if plan.enemies.is_empty() {
        return;
    }

    let bounds = res.config.world_bounds();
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
            (res.rng.next_f32() - 0.5) * 220.0,
            (res.rng.next_f32() - 0.5) * 220.0,
        );
        let spawn_pos = to_bevy_vec2(clamp_to_world_bounds(
            from_bevy_vec2(spawn_anchor + jitter),
            bounds,
        ));
        let entity = spawn_alien_entity(
            commands,
            alien_type,
            spawn_pos,
            &mut res.next_alien_id,
            &mut res.rng,
        );
        commands.entity(entity).insert(RaiderTarget(target_pos));
    }

    res.raid_state.active_raid_sector = Some(sector);
    msgs.raid_started.write(OutpostRaidStartedMessage {
        sector,
        target_pos,
        raider_count,
    });
    let def = sector_definition(sector);
    msgs.alerts.write(EmpireAlertMessage {
        severity: AlertSeverity::Critical,
        sector,
        hub_id: Some(target_hub_id),
        title: "OUTPOST UNDER ATTACK".to_string(),
        detail: format!(
            "{} Hub #{} — {} Raiders Incoming!",
            def.name, target_hub_id, raider_count
        ),
    });
}

fn tick_offscreen_raid_threat(
    dt: f32,
    active_sector: SectorId,
    res: &mut RaidSystemResources,
    alert_msgs: &mut MessageWriter<EmpireAlertMessage>,
    scratch: &mut RaidTickScratch,
) {
    scratch.offscreen_hub_ids.clear();
    scratch.offscreen_sectors.clear();

    for (&sec, data) in &res.registry.sectors {
        if sec == active_sector
            || !res.conquest_state.can_experience_raids(sec)
            || res
                .raid_state
                .offscreen_raids
                .iter()
                .any(|r| r.sector == sec)
        {
            continue;
        }
        let start = scratch.offscreen_hub_ids.len();
        let mut fac_count = 0usize;
        for st in &data.structures {
            if st.hp <= 0.0 {
                continue;
            }
            match st.kind {
                StructureKind::MiningHub => scratch.offscreen_hub_ids.push(st.structure_id),
                StructureKind::Factory(_) => fac_count += 1,
                StructureKind::Turret(_) => {}
            }
        }
        let end = scratch.offscreen_hub_ids.len();
        if end > start {
            scratch.offscreen_sectors.push((sec, start..end, fac_count));
        }
    }

    if scratch.offscreen_sectors.is_empty() {
        return;
    }

    for i in 0..scratch.offscreen_sectors.len() {
        let (sec, range, fac_count) = {
            let (s, ref r, f) = scratch.offscreen_sectors[i];
            (s, r.clone(), f)
        };
        let hub_ids = &scratch.offscreen_hub_ids[range];
        let rate = sector_raid_threat_rate(sec, hub_ids.len(), fac_count) * 0.65;
        let (triggered, raid_level) = {
            let entry = res.raid_state.sectors.entry(sec).or_default();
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
            continue;
        }
        let target_hub_id = hub_ids[(res.rng.next_u64() as usize) % hub_ids.len()];
        let plan = calculate_raid_plan(sec, hub_ids.len() + fac_count, raid_level);
        if !plan.enemies.is_empty() {
            let power = calculate_raider_squad_power(&plan.enemies).max(10.0);
            let count = plan.enemies.len();
            res.raid_state.offscreen_raids.push(ActiveOffscreenRaid {
                sector: sec,
                target_hub_id,
                raider_power: power,
                initial_raider_power: power,
                remaining_raiders: count,
                alert_cooldown: 10.0,
                low_hp_alerted: false,
            });
            let def = sector_definition(sec);
            alert_msgs.write(EmpireAlertMessage {
                severity: AlertSeverity::Critical,
                sector: sec,
                hub_id: Some(target_hub_id),
                title: "OUTPOST UNDER ATTACK".to_string(),
                detail: format!(
                    "{} Hub #{} — {} Raiders Incoming!",
                    def.name, target_hub_id, count
                ),
            });
        }
    }
}

fn step_active_offscreen_raids(
    dt: f32,
    active_sector: SectorId,
    res: &mut RaidSystemResources,
    msgs: &mut RaidMessages,
    scratch: &mut RaidTickScratch,
) {
    if res.raid_state.offscreen_raids.is_empty() {
        res.clock_timers.offscreen_raid_step_accumulator = 0.0;
        return;
    }

    res.clock_timers.offscreen_raid_step_accumulator += dt;
    if res.clock_timers.offscreen_raid_step_accumulator < OFFSCREEN_RAID_STEP_SECS {
        return;
    }
    res.clock_timers.offscreen_raid_step_accumulator -= OFFSCREEN_RAID_STEP_SECS;

    scratch.surviving_raids.clear();
    for mut raid in res.raid_state.offscreen_raids.drain(..) {
        if raid.sector == active_sector || !res.conquest_state.can_experience_raids(raid.sector) {
            continue;
        }
        let Some(sector_data) = res.registry.sectors.get_mut(&raid.sector) else {
            continue;
        };
        let Some(hub_pos) = sector_data
            .structures
            .iter()
            .find(|s| {
                s.kind == StructureKind::MiningHub
                    && s.structure_id == raid.target_hub_id
                    && s.hp > 0.0
            })
            .map(|s| s.position)
        else {
            continue;
        };

        let turret_count = sector_data
            .structures
            .iter()
            .filter(|s| {
                matches!(s.kind, StructureKind::Turret(_))
                    && s.hp > 0.0
                    && turret_belongs_to_hub(s.position, hub_pos)
            })
            .count();

        let (vanguards, aegis, frigates) = count_outpost_defenders(
            raid.target_hub_id,
            sector_data
                .garrison_units
                .iter()
                .filter(|u| u.hp > 0.0)
                .map(|u| (u.hub_id, u.kind)),
            sector_data
                .sweep_units
                .iter()
                .filter(|u| u.hp > 0.0)
                .map(|u| u.kind),
        );

        let defender_power = calculate_defender_power(
            vanguards,
            aegis,
            frigates,
            turret_count,
            res.defense_state.has_mastery(),
        );
        let step = calculate_offscreen_raid_step(
            raid.raider_power,
            defender_power,
            OFFSCREEN_RAID_STEP_SECS,
        );

        let prev_power = raid.raider_power.max(1.0);
        raid.raider_power = (raid.raider_power - step.raider_power_lost).max(0.0);
        if raid.raider_power <= 0.0 {
            raid.remaining_raiders = 0;
        } else {
            let ratio = (raid.raider_power / prev_power).clamp(0.0, 1.0);
            raid.remaining_raiders =
                ((raid.remaining_raiders as f32) * ratio).ceil().max(1.0) as usize;
        }

        if step.garrison_attrition_damage > 0.0 {
            let mut remaining_attrition = step.garrison_attrition_damage;
            for u in &mut sector_data.garrison_units {
                if remaining_attrition <= 0.0 {
                    break;
                }
                if u.hp > 0.0 && (u.hub_id == raid.target_hub_id || u.hub_id == 0) {
                    let hit = remaining_attrition.min(u.hp + u.shield);
                    let dmg = distribute_damage(hit, u.shield, u.hp, SHIELD_DAMAGE_RATIO);
                    u.shield = dmg.remaining_shield;
                    u.hp = dmg.remaining_hp;
                    remaining_attrition -= hit;
                }
            }
            for u in &mut sector_data.sweep_units {
                if remaining_attrition <= 0.0 {
                    break;
                }
                if u.hp > 0.0 {
                    let hit = remaining_attrition.min(u.hp + u.shield);
                    let dmg = distribute_damage(hit, u.shield, u.hp, SHIELD_DAMAGE_RATIO);
                    u.shield = dmg.remaining_shield;
                    u.hp = dmg.remaining_hp;
                    remaining_attrition -= hit;
                }
            }
            sector_data.garrison_units.retain(|u| u.hp > 0.0);
            sector_data.sweep_units.retain(|u| u.hp > 0.0);
        }

        let def = sector_definition(raid.sector);
        let mut hub_destroyed = false;
        if let Some(hub) = sector_data
            .structures
            .iter_mut()
            .find(|s| s.structure_id == raid.target_hub_id)
        {
            let dmg = distribute_damage(
                step.structure_damage,
                hub.shield,
                hub.hp,
                SHIELD_DAMAGE_RATIO,
            );
            hub.shield = dmg.remaining_shield;
            hub.hp = dmg.remaining_hp;
            let max_hp = mining_hub_tier_stats(hub.tier).max_hp.max(1.0);
            if hub.hp <= 0.0 {
                hub_destroyed = true;
            } else if !raid.low_hp_alerted && (hub.hp / max_hp) < 0.50 {
                raid.low_hp_alerted = true;
                msgs.alerts.write(EmpireAlertMessage {
                    severity: AlertSeverity::Critical,
                    sector: raid.sector,
                    hub_id: Some(raid.target_hub_id),
                    title: "HUB HULL CRITICAL".to_string(),
                    detail: format!("{} Hub #{} below 50% HP!", def.name, raid.target_hub_id),
                });
            }
        }

        if hub_destroyed {
            sector_data
                .structures
                .retain(|s| s.structure_id != raid.target_hub_id);
            rebind_offscreen_orphaned_factories(&mut sector_data.structures, raid.target_hub_id);
            msgs.structure_destroyed
                .write(OutpostStructureDestroyedMessage {
                    kind: StructureKind::MiningHub,
                    position: to_bevy_vec2(hub_pos),
                });
            msgs.alerts.write(EmpireAlertMessage {
                severity: AlertSeverity::Warning,
                sector: raid.sector,
                hub_id: Some(raid.target_hub_id),
                title: "OUTPOST DESTROYED".to_string(),
                detail: format!(
                    "{} Hub #{} fell to alien raiders!",
                    def.name, raid.target_hub_id
                ),
            });
            continue;
        }

        if raid.raider_power <= 0.0 {
            msgs.alerts.write(EmpireAlertMessage {
                severity: AlertSeverity::Logistics,
                sector: raid.sector,
                hub_id: Some(raid.target_hub_id),
                title: "RAID REPELLED".to_string(),
                detail: format!(
                    "{} Hub #{} garrison repelled the raid!",
                    def.name, raid.target_hub_id
                ),
            });
            continue;
        }

        raid.alert_cooldown = (raid.alert_cooldown - OFFSCREEN_RAID_STEP_SECS).max(0.0);
        scratch.surviving_raids.push(raid);
    }
    res.raid_state
        .offscreen_raids
        .append(&mut scratch.surviving_raids);
}

/// Collects all persisted off-screen raids for saving, demoting any surviving live outpost raiders
/// in `active_sector` into a [`SavedOffscreenRaid`] targeting the threatened [`MiningHub`] so
/// active on-screen raids are preserved across save & reload.
#[must_use]
pub fn collect_offscreen_raids_for_save<'a>(
    active_sector: SectorId,
    raid_state: &SectorRaidState,
    conquest_state: &ConquestState,
    live_hubs: impl IntoIterator<Item = (&'a MiningHub, &'a Position2D, &'a Health)>,
    live_raiders: impl IntoIterator<Item = (&'a Alien, &'a RaiderTarget, &'a Health)>,
) -> Vec<SavedOffscreenRaid> {
    let mut raids = raid_state.to_saved_offscreen_raids();
    if !conquest_state.can_experience_raids(active_sector)
        || raids.iter().any(|r| r.sector == active_sector)
    {
        return raids;
    }

    let mut raider_types: Vec<AlienType> = Vec::new();
    let mut first_target_pos: Option<Vec2> = None;
    for (alien, target, hp) in live_raiders {
        if !is_destroyed(hp.current) {
            if first_target_pos.is_none() {
                first_target_pos = Some(target.0);
            }
            raider_types.push(alien.alien_type);
        }
    }

    let Some(target_pos) = first_target_pos else {
        return raids;
    };

    let target_hub_id = live_hubs
        .into_iter()
        .filter(|(h, _, hp)| h.structure_id > 0 && !is_destroyed(hp.current))
        .min_by(|(_, a, _), (_, b, _)| {
            a.0.distance_squared(target_pos)
                .total_cmp(&b.0.distance_squared(target_pos))
        })
        .map(|(h, _, _)| h.structure_id);

    if let Some(hub_id) = target_hub_id {
        let power = calculate_raider_squad_power(&raider_types).max(10.0);
        raids.push(SavedOffscreenRaid {
            sector: active_sector,
            target_hub_id: hub_id,
            raider_power: power,
            initial_raider_power: power,
            remaining_raiders: raider_types.len().max(1),
            low_hp_alerted: false,
        });
        raids.sort_by_key(|r| r.sector.number());
    }

    raids
}

/// Seamless Live Join helper: if `destination` had an active off-screen raid when the player
/// warps in, promotes the remaining raiders into live [`Alien`] + [`RaiderTarget`] entities.
#[allow(clippy::too_many_arguments)]
pub(crate) fn promote_offscreen_raid_to_live(
    commands: &mut Commands,
    destination: SectorId,
    arrival_pos: Vec2,
    bounds: domain::models::WorldBounds,
    raid_state: &mut SectorRaidState,
    registry: &SectorRegistry,
    next_alien_id: &mut NextAlienId,
    rng: &mut SimRng,
) {
    let Some(raid_idx) = raid_state
        .offscreen_raids
        .iter()
        .position(|r| r.sector == destination)
    else {
        return;
    };

    let raid = raid_state.offscreen_raids.remove(raid_idx);
    let target_pos = registry
        .sectors
        .get(&destination)
        .and_then(|d| {
            d.structures
                .iter()
                .find(|s| {
                    s.kind == StructureKind::MiningHub && s.structure_id == raid.target_hub_id
                })
                .map(|s| to_bevy_vec2(s.position))
        })
        .unwrap_or(arrival_pos);

    let raid_level = raid_state
        .sectors
        .get(&destination)
        .map_or(1, |e| e.raid_count.max(1));
    let plan = calculate_raid_plan(destination, 3, raid_level);
    let spawn_count = raid.remaining_raiders.max(1);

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

    for idx in 0..spawn_count {
        let alien_type = if plan.enemies.is_empty() {
            domain::models::AlienType::Skirmisher
        } else {
            plan.enemies[idx % plan.enemies.len()]
        };
        let jitter = Vec2::new(
            (rng.next_f32() - 0.5) * 220.0,
            (rng.next_f32() - 0.5) * 220.0,
        );
        let spawn_pos = to_bevy_vec2(clamp_to_world_bounds(
            from_bevy_vec2(spawn_anchor + jitter),
            bounds,
        ));
        let entity = spawn_alien_entity(commands, alien_type, spawn_pos, next_alien_id, rng);
        commands.entity(entity).insert(RaiderTarget(target_pos));
    }
    raid_state.active_raid_sector = Some(destination);
}
