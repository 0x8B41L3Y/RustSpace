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
    StructureKind, calculate_raid_plan, mining_hub_tier_stats, sector_raid_threat_rate,
};
use domain::sector::{SectorId, sector_definition};

use crate::components::{Alien, Health, MiningHub, OutpostFactory, Position2D, RaiderTarget};
use crate::messages::{
    EmpireAlertMessage, OutpostRaidStartedMessage, OutpostStructureDestroyedMessage,
};
use crate::resources::{
    ActiveOffscreenRaid, ActiveSector, ConquestState, DefenseWaveState, EmpireReserveState,
    NextAlienId, SectorRaidState, SectorRegistry, SimClockTimers, SimRng, WorldConfig,
};
use crate::to_bevy_vec2;

use super::raid_transitions::spawn_raiders_at_nearest_edge;
use super::{rebind_offscreen_orphaned_factories, rebind_or_dock_offscreen_orphaned_garrisons};

const RAID_THREAT_STEP_SECS: f32 = 0.5;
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
    reserve_state: ResMut<'w, EmpireReserveState>,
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

#[derive(SystemParam)]
pub struct RaidSectorQueries<'w, 's> {
    hubs: RaidHubsQuery<'w, 's>,
    factories: RaidFactoriesQuery<'w, 's>,
    raiders: LiveRaidersQuery<'w, 's>,
}

/// Builds raid threat in contested open sectors (`AmberBelt`, `CrimsonRift`) both on-screen
/// and off-screen, spawning live raiders in the active sector and resolving off-screen raids
/// gradually every `2.0s` while emitting [`EmpireAlertMessage`]s.
pub fn sector_base_raid_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut res: RaidSystemResources,
    mut msgs: RaidMessages,
    q: RaidSectorQueries,
    mut scratch: Local<RaidTickScratch>,
) {
    let dt = time.delta_secs();
    let sector = res.active_sector.current;
    let scratch = &mut *scratch;

    let live_raider_count = q
        .raiders
        .iter()
        .filter(|hp| !is_destroyed(hp.current))
        .count();
    if let Some(active_raid_sec) = res.raid_state.active_raid_sector
        && (active_raid_sec != sector || live_raider_count == 0)
    {
        res.raid_state.active_raid_sector = None;
    }

    res.clock_timers.raid_threat_accumulator += dt;
    let any_ready_raid = res.raid_state.sectors.values().any(|e| e.threat >= 100.0);
    if res.clock_timers.raid_threat_accumulator >= RAID_THREAT_STEP_SECS || any_ready_raid {
        let threat_dt = res.clock_timers.raid_threat_accumulator;
        res.clock_timers.raid_threat_accumulator = 0.0;
        let raid_already_active =
            res.raid_state.active_raid_sector == Some(sector) || live_raider_count > 0;
        if res.conquest_state.can_experience_raids(sector) && !raid_already_active {
            tick_onscreen_raid(
                &mut commands,
                threat_dt,
                sector,
                &mut res,
                &mut msgs,
                &q,
                scratch,
            );
        }
        tick_offscreen_raid_threat(threat_dt, sector, &mut res, &mut msgs.alerts, scratch);
    }

    step_active_offscreen_raids(dt, sector, &mut res, &mut msgs, scratch);
}

fn tick_onscreen_raid(
    commands: &mut Commands,
    dt: f32,
    sector: SectorId,
    res: &mut RaidSystemResources,
    msgs: &mut RaidMessages,
    q: &RaidSectorQueries,
    scratch: &mut RaidTickScratch,
) {
    let hubs_q = &q.hubs;
    let factories_q = &q.factories;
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
    let raider_count = plan.enemies.len();
    spawn_raiders_at_nearest_edge(
        commands,
        plan.enemies,
        target_pos,
        bounds,
        &mut res.next_alien_id,
        &mut res.rng,
    );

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

        let live_hub_count = sector_data
            .structures
            .iter()
            .filter(|s| s.kind == StructureKind::MiningHub && s.hp > 0.0)
            .count();

        let (vanguards, aegis, frigates) = count_outpost_defenders(
            raid.target_hub_id,
            live_hub_count,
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
                if u.hp > 0.0
                    && (u.hub_id == raid.target_hub_id || (live_hub_count == 1 && u.hub_id == 0))
                {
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
            rebind_or_dock_offscreen_orphaned_garrisons(
                &sector_data.structures,
                &mut sector_data.garrison_units,
                raid.target_hub_id,
                Some(hub_pos),
                &mut res.reserve_state.pool,
            );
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
