//! Periodic 0.5s Empire Overview snapshot refresh (`snapshot_live_sector` + `snapshot_saved_sector`),
//! economy telemetry calculation, and Ore bottleneck alerts.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::defense::{TurretKind, turret_stats};
use domain::empire::{
    AlertSeverity, EconomyFactoryInput, EconomyHubInput, EconomyTelemetryInput, OutpostSnapshot,
    SectorSweepSnapshot, calculate_defender_power, calculate_economy_telemetry,
    calculate_outpost_defense_rating, count_outpost_defenders, factory_belongs_to_hub,
    turret_belongs_to_hub,
};
use domain::fleet::{FleetAssignment, FleetUnitKind};
use domain::industry::{
    FactoryKind, ForgeRecipe, MINING_HUB_TETHER_RADIUS, ShipyardRecipe, StructureKind,
    best_asteroid_grade_near, factory_has_power, factory_stats, mining_hub_tier_stats,
    sector_asteroid_nodes, sector_supports_outposts,
};
use domain::models::Position;
use domain::sector::SectorId;

use crate::components::{
    Alien, DefenseTurret, FleetUnit, Health, MiningHub, OutpostFactory, Position2D, RaiderTarget,
    Shield,
};
use crate::from_bevy_vec2;
use crate::messages::EmpireAlertMessage;
use crate::resources::{
    ActiveSector, ConquestState, DefenseWaveState, EmpireOverviewCache, EmpireReserveState,
    FleetTransitRegistry, PersistentSectorData, SectorRaidState, SectorRegistry, SimClockTimers,
};

use super::structure_repair_cost;

const EMPIRE_CACHE_REFRESH_SECS: f32 = 0.5;
const BOTTLENECK_ALERT_COOLDOWN_SECS: f32 = 90.0;

#[derive(SystemParam)]
pub struct OverviewResources<'w> {
    active_sector: Res<'w, ActiveSector>,
    conquest_state: Res<'w, ConquestState>,
    defense_state: Res<'w, DefenseWaveState>,
    registry: Res<'w, SectorRegistry>,
    transit_registry: Res<'w, FleetTransitRegistry>,
    reserve_state: Res<'w, EmpireReserveState>,
    raid_state: Res<'w, SectorRaidState>,
    clock_timers: ResMut<'w, SimClockTimers>,
    cache: ResMut<'w, EmpireOverviewCache>,
}

type OverviewHubsQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static MiningHub,
        &'static Position2D,
        &'static Health,
        &'static Shield,
    ),
>;
type OverviewTurretsQuery<'w, 's> = Query<
    'w,
    's,
    (&'static DefenseTurret, &'static Position2D, &'static Health),
    (Without<MiningHub>, Without<OutpostFactory>),
>;
type OverviewFactoriesQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static OutpostFactory,
        &'static Position2D,
        &'static Health,
    ),
    (Without<MiningHub>, Without<DefenseTurret>),
>;
type OverviewFleetQuery<'w, 's> = Query<
    'w,
    's,
    (&'static FleetUnit, &'static Health),
    (Without<MiningHub>, Without<OutpostFactory>),
>;

#[derive(SystemParam)]
pub struct OverviewQueries<'w, 's> {
    hubs: OverviewHubsQuery<'w, 's>,
    turrets: OverviewTurretsQuery<'w, 's>,
    factories: OverviewFactoriesQuery<'w, 's>,
    fleet: OverviewFleetQuery<'w, 's>,
    raiders: Query<'w, 's, &'static RaiderTarget, With<Alien>>,
}

struct OverviewAccumulator {
    outposts: Vec<OutpostSnapshot>,
    econ_hubs: Vec<EconomyHubInput>,
    econ_factories: Vec<EconomyFactoryInput>,
    total_turrets: usize,
    total_fleet_ships: usize,
}

/// Refreshes [`EmpireOverviewCache`] every `0.5s` across both the active sector and all persisted
/// off-screen sectors in [`SectorRegistry`], emitting periodic Ore bottleneck warnings.
/// Mutates `EmpireOverviewCache` (and increments `revision`) strictly when the snapshot refreshes.
pub fn refresh_empire_overview_system(
    time: Res<Time<Fixed>>,
    mut res: OverviewResources,
    mut alert_msgs: MessageWriter<EmpireAlertMessage>,
    q: OverviewQueries,
) {
    let dt = time.delta_secs();
    res.clock_timers.bottleneck_alert_cooldown =
        (res.clock_timers.bottleneck_alert_cooldown - dt).max(0.0);

    res.clock_timers.overview_refresh_timer -= dt;
    if res.clock_timers.overview_refresh_timer > 0.0 {
        return;
    }
    res.clock_timers.overview_refresh_timer = EMPIRE_CACHE_REFRESH_SECS;

    let active = res.active_sector.current;
    let has_mastery = res.defense_state.has_mastery();
    let mut acc = OverviewAccumulator {
        outposts: Vec::new(),
        econ_hubs: Vec::new(),
        econ_factories: Vec::new(),
        total_turrets: 0,
        total_fleet_ships: 0,
    };

    snapshot_live_sector(
        active,
        res.reserve_state.shipyards_globally_paused,
        has_mastery,
        res.conquest_state.is_liberated(active),
        res.conquest_state.mining_bonus_mult(active),
        &q,
        &mut acc,
    );

    for (&sec, data) in &res.registry.sectors {
        if sec == active || !sector_supports_outposts(sec) {
            continue;
        }
        snapshot_saved_sector(
            SavedSectorSnapshotCtx {
                sec,
                shipyards_globally_paused: res.reserve_state.shipyards_globally_paused,
                has_mastery,
                is_liberated: res.conquest_state.is_liberated(sec),
                ore_bonus_mult: res.conquest_state.mining_bonus_mult(sec),
            },
            data,
            &res.raid_state,
            &mut acc,
        );
    }

    acc.outposts
        .sort_by_key(|o| (!o.under_attack, o.sector.number(), o.hub_id));
    let ships_in_transit: usize = res
        .transit_registry
        .squads
        .iter()
        .map(|s| s.units.len())
        .sum();
    acc.total_fleet_ships += ships_in_transit;

    let economy = calculate_economy_telemetry(&EconomyTelemetryInput {
        hubs: &acc.econ_hubs,
        factories: &acc.econ_factories,
        total_turrets: acc.total_turrets,
        total_fleet_ships: acc.total_fleet_ships,
        ships_in_transit,
        reserve_pool: res.reserve_state.pool,
        conquered_strongholds: res.conquest_state.liberated_count(),
        shipyards_globally_paused: res.reserve_state.shipyards_globally_paused,
    });

    if economy.has_ore_bottleneck && res.clock_timers.bottleneck_alert_cooldown <= 0.0 {
        res.clock_timers.bottleneck_alert_cooldown = BOTTLENECK_ALERT_COOLDOWN_SECS;
        alert_msgs.write(EmpireAlertMessage {
            severity: AlertSeverity::Warning,
            sector: active,
            hub_id: acc.outposts.first().map(|o| o.hub_id),
            title: "ORE BOTTLENECK".to_string(),
            detail: format!(
                "Ore demand ({:.0}/m) exceeds production ({:.0}/m)",
                economy.ore_consumed_per_min, economy.ore_produced_per_min
            ),
        });
    }

    let sweep_snapshots = build_sweep_snapshots(active, &res.registry, &q.fleet);

    res.cache.outposts = acc.outposts;
    res.cache.economy = economy;
    res.cache.sweep_snapshots = sweep_snapshots;
    res.cache.revision = res.cache.revision.wrapping_add(1);
}

fn snapshot_live_sector(
    active: SectorId,
    shipyards_globally_paused: bool,
    has_mastery: bool,
    is_liberated: bool,
    ore_bonus_mult: f32,
    q: &OverviewQueries,
    acc: &mut OverviewAccumulator,
) {
    let active_asteroids = sector_asteroid_nodes(active);
    let live_hubs: Vec<(u64, u8, Vec2, f32, f32, f32, f32)> = q
        .hubs
        .iter()
        .filter(|(_, _, hp, _)| !is_destroyed(hp.current))
        .map(|(h, p, hp, sh)| {
            (
                h.structure_id,
                h.tier,
                p.0,
                hp.current.max(0.0),
                hp.max.max(1.0),
                sh.current.max(0.0),
                sh.max.max(1.0),
            )
        })
        .collect();
    let live_hub_ids: Vec<u64> = live_hubs.iter().map(|(id, ..)| *id).collect();
    let live_turrets: Vec<(TurretKind, Vec2, f32, f32)> = q
        .turrets
        .iter()
        .filter(|(t, _, hp)| t.structure_id > 0 && !is_destroyed(hp.current))
        .map(|(t, p, hp)| {
            (
                t.kind,
                p.0,
                hp.current.max(0.0),
                turret_stats(t.kind).hp.max(1.0),
            )
        })
        .collect();
    let live_factories: Vec<(
        u64,
        FactoryKind,
        ForgeRecipe,
        ShipyardRecipe,
        bool,
        f32,
        f32,
    )> = q
        .factories
        .iter()
        .filter(|(_, _, hp)| !is_destroyed(hp.current))
        .map(|(f, _, hp)| {
            (
                f.parent_hub_id,
                f.kind,
                f.forge_recipe,
                f.shipyard_recipe,
                f.paused,
                hp.current.max(0.0),
                factory_stats(f.kind).hp.max(1.0),
            )
        })
        .collect();

    acc.total_turrets += live_turrets.len();

    let mut live_garrison: Vec<(u64, FleetUnitKind)> = Vec::new();
    let mut live_sweepers: Vec<FleetUnitKind> = Vec::new();
    for (unit, hp) in &q.fleet {
        if is_destroyed(hp.current) {
            continue;
        }
        acc.total_fleet_ships += 1;
        match unit.assignment {
            FleetAssignment::Garrison { hub_id, .. } => {
                live_garrison.push((hub_id, unit.kind));
            }
            FleetAssignment::SectorSweep { .. } => {
                live_sweepers.push(unit.kind);
            }
            FleetAssignment::FlagshipWing => {}
        }
    }

    let live_raiders: Vec<Vec2> = q.raiders.iter().map(|r| r.0).collect();

    for &(hub_id, tier, hub_pos, hp, max_hp, sh, max_sh) in &live_hubs {
        let best_grade = best_asteroid_grade_near(
            from_bevy_vec2(hub_pos),
            MINING_HUB_TETHER_RADIUS,
            &active_asteroids,
        );
        acc.econ_hubs.push(EconomyHubInput {
            tier,
            best_grade,
            ore_bonus_mult,
        });

        let mut lowest_ratio = (hp / max_hp).clamp(0.0, 1.0);
        let (mut repair_credits, mut repair_scrap) =
            structure_repair_cost(StructureKind::MiningHub, hp, max_hp);
        let mut turret_count = 0usize;
        for &(tkind, tpos, thp, tmax) in &live_turrets {
            if turret_belongs_to_hub(from_bevy_vec2(tpos), from_bevy_vec2(hub_pos)) {
                turret_count += 1;
                lowest_ratio = lowest_ratio.min((thp / tmax).clamp(0.0, 1.0));
                let (c, s) = structure_repair_cost(StructureKind::Turret(tkind), thp, tmax);
                repair_credits = repair_credits.saturating_add(c);
                repair_scrap = repair_scrap.saturating_add(s);
            }
        }

        let mut factory_count = 0usize;
        for &(parent_id, fkind, _, _, _, fhp, fmax) in &live_factories {
            if factory_belongs_to_hub(parent_id, hub_id, live_hubs.len()) {
                factory_count += 1;
                lowest_ratio = lowest_ratio.min((fhp / fmax).clamp(0.0, 1.0));
                let (c, s) = structure_repair_cost(StructureKind::Factory(fkind), fhp, fmax);
                repair_credits = repair_credits.saturating_add(c);
                repair_scrap = repair_scrap.saturating_add(s);
            }
        }

        let (vanguards, aegis_drones, frigates) = count_outpost_defenders(
            hub_id,
            live_hubs.len(),
            live_garrison.iter().copied(),
            live_sweepers.iter().copied(),
        );
        let active_raiders = live_raiders
            .iter()
            .filter(|rpos| rpos.distance(hub_pos) <= 120.0)
            .count();
        let under_attack = active_raiders > 0;
        let def_power =
            calculate_defender_power(vanguards, aegis_drones, frigates, turret_count, has_mastery);
        let defense_rating = calculate_outpost_defense_rating(
            active,
            def_power,
            hp / max_hp,
            under_attack,
            is_liberated,
        );

        acc.outposts.push(OutpostSnapshot {
            sector: active,
            hub_id,
            tier,
            hp,
            max_hp,
            shield: sh,
            max_shield: max_sh,
            lowest_structure_hp_ratio: lowest_ratio,
            turret_count,
            factory_count,
            vanguards,
            aegis_drones,
            frigates,
            defense_rating,
            under_attack,
            active_raiders,
            repair_credits,
            repair_scrap,
        });
    }

    for &(parent_id, kind, forge_recipe, shipyard_recipe, paused, _, _) in &live_factories {
        let powered = factory_has_power(parent_id, &live_hub_ids);
        let is_running = powered
            && !paused
            && !(kind == FactoryKind::FleetShipyard && shipyards_globally_paused);
        acc.econ_factories.push(EconomyFactoryInput {
            kind,
            forge_recipe,
            shipyard_recipe,
            has_power: is_running,
        });
    }
}

#[derive(Clone, Copy)]
struct SavedSectorSnapshotCtx {
    sec: SectorId,
    shipyards_globally_paused: bool,
    has_mastery: bool,
    is_liberated: bool,
    ore_bonus_mult: f32,
}

fn snapshot_saved_sector(
    ctx: SavedSectorSnapshotCtx,
    data: &PersistentSectorData,
    raid_state: &SectorRaidState,
    acc: &mut OverviewAccumulator,
) {
    let SavedSectorSnapshotCtx {
        sec,
        shipyards_globally_paused,
        has_mastery,
        is_liberated,
        ore_bonus_mult,
    } = ctx;
    let sec_asteroids = sector_asteroid_nodes(sec);
    let sec_hub_ids: Vec<u64> = data
        .structures
        .iter()
        .filter(|s| s.kind == StructureKind::MiningHub && s.hp > 0.0)
        .map(|s| s.structure_id)
        .collect();

    let sec_turrets: Vec<(TurretKind, Position, f32, f32)> = data
        .structures
        .iter()
        .filter_map(|s| {
            if let StructureKind::Turret(tk) = s.kind
                && s.hp > 0.0
            {
                Some((tk, s.position, s.hp, turret_stats(tk).hp.max(1.0)))
            } else {
                None
            }
        })
        .collect();
    acc.total_turrets += sec_turrets.len();

    for u in &data.garrison_units {
        if u.hp > 0.0 {
            acc.total_fleet_ships += 1;
        }
    }
    for u in &data.sweep_units {
        if u.hp > 0.0 {
            acc.total_fleet_ships += 1;
        }
    }

    for st in &data.structures {
        if st.hp <= 0.0 {
            continue;
        }
        match st.kind {
            StructureKind::MiningHub => {
                let best_grade =
                    best_asteroid_grade_near(st.position, MINING_HUB_TETHER_RADIUS, &sec_asteroids);
                acc.econ_hubs.push(EconomyHubInput {
                    tier: st.tier,
                    best_grade,
                    ore_bonus_mult,
                });

                let tier_stats = mining_hub_tier_stats(st.tier);
                let max_hp = tier_stats.max_hp.max(1.0);
                let max_sh = tier_stats.max_shield.max(1.0);
                let mut lowest_ratio = (st.hp / max_hp).clamp(0.0, 1.0);
                let (mut repair_credits, mut repair_scrap) =
                    structure_repair_cost(StructureKind::MiningHub, st.hp, max_hp);

                let mut turret_count = 0usize;
                for &(tkind, tpos, thp, tmax) in &sec_turrets {
                    if turret_belongs_to_hub(tpos, st.position) {
                        turret_count += 1;
                        lowest_ratio = lowest_ratio.min((thp / tmax).clamp(0.0, 1.0));
                        let (c, s) = structure_repair_cost(StructureKind::Turret(tkind), thp, tmax);
                        repair_credits = repair_credits.saturating_add(c);
                        repair_scrap = repair_scrap.saturating_add(s);
                    }
                }

                let mut factory_count = 0usize;
                for fst in &data.structures {
                    if let StructureKind::Factory(fk) = fst.kind
                        && fst.hp > 0.0
                        && factory_belongs_to_hub(
                            fst.parent_hub_id,
                            st.structure_id,
                            sec_hub_ids.len(),
                        )
                    {
                        factory_count += 1;
                        let fmax = factory_stats(fk).hp.max(1.0);
                        lowest_ratio = lowest_ratio.min((fst.hp / fmax).clamp(0.0, 1.0));
                        let (c, s) =
                            structure_repair_cost(StructureKind::Factory(fk), fst.hp, fmax);
                        repair_credits = repair_credits.saturating_add(c);
                        repair_scrap = repair_scrap.saturating_add(s);
                    }
                }

                let (vanguards, aegis_drones, frigates) = count_outpost_defenders(
                    st.structure_id,
                    sec_hub_ids.len(),
                    data.garrison_units
                        .iter()
                        .filter(|u| u.hp > 0.0)
                        .map(|u| (u.hub_id, u.kind)),
                    data.sweep_units
                        .iter()
                        .filter(|u| u.hp > 0.0)
                        .map(|u| u.kind),
                );

                let active_raid = raid_state
                    .offscreen_raids
                    .iter()
                    .find(|r| r.sector == sec && r.target_hub_id == st.structure_id);
                let under_attack = active_raid.is_some();
                let active_raiders = active_raid.map_or(0, |r| r.remaining_raiders);

                let def_power = calculate_defender_power(
                    vanguards,
                    aegis_drones,
                    frigates,
                    turret_count,
                    has_mastery,
                );
                let defense_rating = calculate_outpost_defense_rating(
                    sec,
                    def_power,
                    st.hp / max_hp,
                    under_attack,
                    is_liberated,
                );

                acc.outposts.push(OutpostSnapshot {
                    sector: sec,
                    hub_id: st.structure_id,
                    tier: st.tier,
                    hp: st.hp,
                    max_hp,
                    shield: st.shield,
                    max_shield: max_sh,
                    lowest_structure_hp_ratio: lowest_ratio,
                    turret_count,
                    factory_count,
                    vanguards,
                    aegis_drones,
                    frigates,
                    defense_rating,
                    under_attack,
                    active_raiders,
                    repair_credits,
                    repair_scrap,
                });
            }
            StructureKind::Factory(fkind) => {
                let powered = factory_has_power(st.parent_hub_id, &sec_hub_ids);
                let is_running = powered
                    && !st.paused
                    && !(fkind == FactoryKind::FleetShipyard && shipyards_globally_paused);
                acc.econ_factories.push(EconomyFactoryInput {
                    kind: fkind,
                    forge_recipe: st.forge_recipe,
                    shipyard_recipe: st.shipyard_recipe,
                    has_power: is_running,
                });
            }
            StructureKind::Turret(_) => {}
        }
    }
}

fn build_sweep_snapshots(
    active: SectorId,
    registry: &SectorRegistry,
    fleet_q: &OverviewFleetQuery,
) -> Vec<SectorSweepSnapshot> {
    let mut sweep_snapshots: Vec<SectorSweepSnapshot> = Vec::with_capacity(3);
    for sec in [
        SectorId::FrontierBay,
        SectorId::AmberBelt,
        SectorId::CrimsonRift,
    ] {
        let order = registry
            .sectors
            .get(&sec)
            .map_or_else(Default::default, |d| d.sweep_order);
        let (mut live_v, mut live_a, mut live_f) = (0u32, 0u32, 0u32);
        if sec == active {
            for (unit, hp) in fleet_q {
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
        } else if let Some(data) = registry.sectors.get(&sec) {
            for u in &data.sweep_units {
                if u.hp > 0.0 {
                    match u.kind {
                        FleetUnitKind::VanguardInterceptor => live_v += 1,
                        FleetUnitKind::AegisSupportDrone => live_a += 1,
                        FleetUnitKind::SiegeFrigate => live_f += 1,
                    }
                }
            }
        }
        sweep_snapshots.push(SectorSweepSnapshot {
            sector: sec,
            order,
            live_vanguards: live_v,
            live_aegis: live_a,
            live_frigates: live_f,
        });
    }
    sweep_snapshots
}
