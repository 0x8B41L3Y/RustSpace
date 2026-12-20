//! Outpost construction, selling, upgrades, recipe switching, and single-structure repair commands.
//! Reserve deploy/recall, factory toggles, and full-outpost repair live in `logistics.rs`.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::fleet::FleetAssignment;
use domain::industry::{
    FactoryKind, ForgeRecipe, MAX_MINING_HUB_TIER, MINING_HUB_TETHER_RADIUS, SavedSectorStructure,
    ShipyardOutputMode, ShipyardRecipe, StructureKind, can_place_outpost_structure_with_stronghold,
    mining_hub_tier_stats, mining_hub_upgrade_cost, sector_asteroid_nodes,
    sector_supports_outposts, structure_max_pools_with_mastery, structure_sell_refund_full,
    structure_stats,
};
use domain::models::Position;
use domain::sector::SectorId;

use crate::components::{
    DefenseTurret, FleetUnit, Health, MiningBot, MiningHub, OutpostFactory, Position2D, Shield,
    StrongholdCore,
};
use crate::messages::{
    DeployFromReserveMessage, EmpireAlertMessage, OutpostStructurePlacedMessage,
    PlaceOutpostStructureMessage, RecallToReserveMessage, RepairOutpostAllMessage,
    RepairStructureMessage, SellOutpostStructureMessage, SetFactoryPausedMessage,
    SetFactoryRecipeMessage, SetGlobalShipyardPauseMessage, SetShipyardOutputModeMessage,
    UpgradeMiningHubMessage,
};
use crate::resources::{
    ActiveSector, DefenseWaveState, EmpireOverviewCache, EmpireReserveState, FleetCommandState,
    PlayerProgression, SectorRaidState, SectorRegistry, SimClockTimers,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::logistics::{
    handle_deploy_from_reserve, handle_factory_toggles, handle_recall_to_reserve,
    handle_repair_outpost_all, handle_repair_single_structure,
};
use super::spawns::{
    FactorySpawnParams, spawn_mining_bot, spawn_mining_hub, spawn_outpost_factory,
    spawn_outpost_turret,
};
use super::{rebind_offscreen_orphaned_factories, sync_active_registry_orphaned_garrisons};

#[derive(SystemParam)]
pub struct OutpostCommandMessages<'w, 's> {
    place: MessageReader<'w, 's, PlaceOutpostStructureMessage>,
    sell: MessageReader<'w, 's, SellOutpostStructureMessage>,
    upgrade: MessageReader<'w, 's, UpgradeMiningHubMessage>,
    set_recipe: MessageReader<'w, 's, SetFactoryRecipeMessage>,
    set_paused: MessageReader<'w, 's, SetFactoryPausedMessage>,
    set_output_mode: MessageReader<'w, 's, SetShipyardOutputModeMessage>,
    set_global_pause: MessageReader<'w, 's, SetGlobalShipyardPauseMessage>,
    deploy_reserve: MessageReader<'w, 's, DeployFromReserveMessage>,
    recall_reserve: MessageReader<'w, 's, RecallToReserveMessage>,
    repair_structure: MessageReader<'w, 's, RepairStructureMessage>,
    repair_outpost: MessageReader<'w, 's, RepairOutpostAllMessage>,
    placed_writer: MessageWriter<'w, OutpostStructurePlacedMessage>,
    alert_writer: MessageWriter<'w, EmpireAlertMessage>,
}

#[derive(SystemParam)]
pub struct OutpostCommandResources<'w> {
    pub(super) active_sector: Res<'w, ActiveSector>,
    pub(super) defense_state: Res<'w, DefenseWaveState>,
    pub(super) raid_state: Res<'w, SectorRaidState>,
    pub(super) progression: ResMut<'w, PlayerProgression>,
    pub(super) registry: ResMut<'w, SectorRegistry>,
    pub(super) reserve_state: ResMut<'w, EmpireReserveState>,
    pub(super) fleet_state: ResMut<'w, FleetCommandState>,
    pub(super) empire_cache: ResMut<'w, EmpireOverviewCache>,
    pub(super) clock_timers: ResMut<'w, SimClockTimers>,
}

#[allow(clippy::type_complexity)]
#[derive(SystemParam)]
pub struct OutpostCommandQueries<'w, 's> {
    pub(super) hubs: Query<
        'w,
        's,
        (
            Entity,
            &'static mut MiningHub,
            &'static Position2D,
            &'static mut Health,
            &'static mut Shield,
        ),
        (
            Without<DefenseTurret>,
            Without<OutpostFactory>,
            Without<FleetUnit>,
        ),
    >,
    pub(super) turrets: Query<
        'w,
        's,
        (
            Entity,
            &'static DefenseTurret,
            &'static Position2D,
            &'static mut Health,
            &'static Shield,
        ),
        (
            Without<MiningHub>,
            Without<OutpostFactory>,
            Without<FleetUnit>,
        ),
    >,
    pub(super) factories: Query<
        'w,
        's,
        (
            Entity,
            &'static mut OutpostFactory,
            &'static Position2D,
            &'static mut Health,
            &'static Shield,
        ),
        (
            Without<MiningHub>,
            Without<DefenseTurret>,
            Without<FleetUnit>,
        ),
    >,
    pub(super) fleet: Query<
        'w,
        's,
        (
            Entity,
            &'static mut FleetUnit,
            &'static Position2D,
            &'static Health,
        ),
        (
            Without<MiningHub>,
            Without<DefenseTurret>,
            Without<OutpostFactory>,
        ),
    >,
    pub(super) bots: Query<'w, 's, (Entity, &'static MiningBot)>,
    pub(super) strongholds: Query<
        'w,
        's,
        (&'static Position2D, &'static Health),
        (
            With<StrongholdCore>,
            Without<MiningHub>,
            Without<DefenseTurret>,
            Without<OutpostFactory>,
            Without<FleetUnit>,
        ),
    >,
}

/// Processes outpost construction, selling, upgrades, factory pause/routing, reserve deploy/recall,
/// and paid repairs in `Update`.
pub fn process_outpost_commands_system(
    mut commands: Commands,
    mut res: OutpostCommandResources,
    mut msgs: OutpostCommandMessages,
    mut q: OutpostCommandQueries,
) {
    let sector = res.active_sector.current;

    for msg in msgs.set_global_pause.read() {
        res.reserve_state.shipyards_globally_paused = msg.paused;
    }

    handle_deploy_from_reserve(
        &mut commands,
        sector,
        &mut res,
        &mut msgs.deploy_reserve,
        &q,
    );
    handle_recall_to_reserve(
        &mut commands,
        sector,
        &mut res,
        &mut msgs.recall_reserve,
        &q,
    );
    handle_factory_toggles(
        &mut res.registry,
        &mut msgs.set_paused,
        &mut msgs.set_output_mode,
        &mut q,
    );
    handle_repair_outpost_all(
        sector,
        &mut res,
        &mut msgs.repair_outpost,
        &mut msgs.alert_writer,
        &mut q,
    );

    if !sector_supports_outposts(sector) {
        msgs.place.clear();
        msgs.sell.clear();
        msgs.upgrade.clear();
        msgs.set_recipe.clear();
        msgs.repair_structure.clear();
        return;
    }

    let sold_ids = handle_sell_structures(&mut commands, sector, &mut res, &mut msgs.sell, &mut q);
    handle_set_factory_recipes(
        sector,
        &sold_ids,
        &mut res.registry,
        &mut msgs.set_recipe,
        &mut q,
    );
    handle_upgrade_mining_hubs(
        &mut commands,
        sector,
        &sold_ids,
        &mut res,
        &mut msgs.upgrade,
        &mut q,
    );
    handle_repair_single_structure(
        sector,
        &sold_ids,
        &mut res,
        &mut msgs.repair_structure,
        &mut msgs.alert_writer,
        &mut q,
    );
    handle_place_structures(
        &mut commands,
        sector,
        &sold_ids,
        &mut res,
        &mut msgs.place,
        &mut msgs.placed_writer,
        &mut q,
    );
}

fn handle_sell_structures(
    commands: &mut Commands,
    sector: SectorId,
    res: &mut OutpostCommandResources,
    sell_msgs: &mut MessageReader<SellOutpostStructureMessage>,
    q: &mut OutpostCommandQueries,
) -> Vec<u64> {
    let mut sold_ids: Vec<u64> = Vec::new();
    for msg in sell_msgs.read() {
        if msg.structure_id == 0 || sold_ids.contains(&msg.structure_id) {
            continue;
        }
        let sold_kind = q
            .hubs
            .iter()
            .find(|(_, h, _, hp, _)| {
                h.structure_id == msg.structure_id && !is_destroyed(hp.current)
            })
            .map(|(e, _, p, ..)| (e, StructureKind::MiningHub, p.0))
            .or_else(|| {
                q.turrets
                    .iter()
                    .find(|(_, t, _, hp, _)| {
                        t.structure_id == msg.structure_id && !is_destroyed(hp.current)
                    })
                    .map(|(e, t, p, ..)| (e, StructureKind::Turret(t.kind), p.0))
            })
            .or_else(|| {
                q.factories
                    .iter()
                    .find(|(_, f, _, hp, _)| {
                        f.structure_id == msg.structure_id && !is_destroyed(hp.current)
                    })
                    .map(|(e, f, p, ..)| (e, StructureKind::Factory(f.kind), p.0))
            });

        if let Some((entity, kind, sold_pos)) = sold_kind {
            let (c_ref, s_ref, o_ref) = structure_sell_refund_full(kind);
            res.progression.credits = res.progression.credits.saturating_add(c_ref);
            res.progression.scrap = res.progression.scrap.saturating_add(s_ref);
            res.progression.ore = res.progression.ore.saturating_add(o_ref);
            commands.entity(entity).despawn();
            sold_ids.push(msg.structure_id);
            res.registry.remove_structure(sector, msg.structure_id);

            if kind == StructureKind::MiningHub {
                for (bot_e, bot) in &q.bots {
                    if bot.hub_structure_id == msg.structure_id {
                        commands.entity(bot_e).despawn();
                    }
                }
                let surviving_hubs: Vec<(u64, Vec2)> = q
                    .hubs
                    .iter()
                    .filter(|(_, h, _, hp, _)| {
                        !is_destroyed(hp.current) && !sold_ids.contains(&h.structure_id)
                    })
                    .map(|(_, h, p, _, _)| (h.structure_id, p.0))
                    .collect();
                for (_, mut fac, fpos, fhp, _) in &mut q.factories {
                    if is_destroyed(fhp.current)
                        || sold_ids.contains(&fac.structure_id)
                        || fac.parent_hub_id != msg.structure_id
                    {
                        continue;
                    }
                    fac.parent_hub_id = surviving_hubs
                        .iter()
                        .filter(|(_, hpos)| fpos.0.distance(*hpos) <= MINING_HUB_TETHER_RADIUS)
                        .min_by(|(_, a), (_, b)| {
                            a.distance_squared(fpos.0)
                                .total_cmp(&b.distance_squared(fpos.0))
                        })
                        .map_or(0, |(id, _)| *id);
                }
                for (f_ent, mut unit, fpos, fhp) in &mut q.fleet {
                    if is_destroyed(fhp.current) {
                        continue;
                    }
                    let FleetAssignment::Garrison {
                        sector: u_sec,
                        hub_id,
                    } = unit.assignment
                    else {
                        continue;
                    };
                    if u_sec != sector || hub_id != msg.structure_id {
                        continue;
                    }
                    if let Some(&(nearest_id, _)) =
                        surviving_hubs.iter().min_by(|(_, a), (_, b)| {
                            a.distance_squared(fpos.0)
                                .total_cmp(&b.distance_squared(fpos.0))
                        })
                    {
                        unit.assignment = FleetAssignment::Garrison {
                            sector,
                            hub_id: nearest_id,
                        };
                    } else {
                        res.reserve_state.pool.add(unit.kind, 1);
                        commands.entity(f_ent).despawn();
                    }
                }
                if let Some(entry) = res.registry.sectors.get_mut(&sector) {
                    rebind_offscreen_orphaned_factories(&mut entry.structures, msg.structure_id);
                    sync_active_registry_orphaned_garrisons(
                        &entry.structures,
                        &mut entry.garrison_units,
                        msg.structure_id,
                        from_bevy_vec2(sold_pos),
                    );
                }
            }
        }
    }
    sold_ids
}

fn handle_set_factory_recipes(
    sector: SectorId,
    sold_ids: &[u64],
    registry: &mut ResMut<'_, SectorRegistry>,
    recipe_msgs: &mut MessageReader<SetFactoryRecipeMessage>,
    q: &mut OutpostCommandQueries,
) {
    for msg in recipe_msgs.read() {
        if msg.structure_id == 0 || sold_ids.contains(&msg.structure_id) {
            continue;
        }
        for (_, mut factory, _, hp, _) in &mut q.factories {
            if factory.structure_id != msg.structure_id || is_destroyed(hp.current) {
                continue;
            }
            if let Some(forge_rec) = msg.forge_recipe
                && factory.kind == FactoryKind::MunitionsForge
            {
                factory.forge_recipe = forge_rec;
                factory.cycle_progress = 0.0;
            }
            if let Some(ship_rec) = msg.shipyard_recipe
                && factory.kind == FactoryKind::FleetShipyard
            {
                factory.shipyard_recipe = ship_rec;
                factory.cycle_progress = 0.0;
            }
            if let Some(entry) = registry.sectors.get_mut(&sector)
                && let Some(saved) = entry
                    .structures
                    .iter_mut()
                    .find(|s| s.structure_id == factory.structure_id)
            {
                saved.forge_recipe = factory.forge_recipe;
                saved.shipyard_recipe = factory.shipyard_recipe;
                saved.cycle_progress = factory.cycle_progress;
            }
            break;
        }
    }
}

fn handle_upgrade_mining_hubs(
    commands: &mut Commands,
    sector: SectorId,
    sold_ids: &[u64],
    res: &mut OutpostCommandResources,
    upgrade_msgs: &mut MessageReader<UpgradeMiningHubMessage>,
    q: &mut OutpostCommandQueries,
) {
    for msg in upgrade_msgs.read() {
        if msg.structure_id == 0 || sold_ids.contains(&msg.structure_id) {
            continue;
        }
        for (_, mut hub, pos, mut hp, mut sh) in &mut q.hubs {
            if hub.structure_id != msg.structure_id || is_destroyed(hp.current) {
                continue;
            }
            if hub.tier >= MAX_MINING_HUB_TIER {
                break;
            }
            let next_tier = hub.tier + 1;
            let Some(cost) = mining_hub_upgrade_cost(next_tier) else {
                break;
            };
            if res.progression.credits < cost.credits
                || res.progression.scrap < cost.scrap
                || res.progression.ore < cost.ore
            {
                break;
            }

            res.progression.credits -= cost.credits;
            res.progression.scrap -= cost.scrap;
            res.progression.ore -= cost.ore;

            let old_stats = mining_hub_tier_stats(hub.tier);
            let new_stats = mining_hub_tier_stats(next_tier);
            hub.tier = next_tier;

            let hp_gain = (new_stats.max_hp - old_stats.max_hp).max(0.0);
            let sh_gain = (new_stats.max_shield - old_stats.max_shield).max(0.0);
            hp.max = new_stats.max_hp;
            hp.current = (hp.current + hp_gain).min(hp.max);
            sh.max = new_stats.max_shield;
            sh.current = (sh.current + sh_gain).min(sh.max);

            let existing_bot_count = q
                .bots
                .iter()
                .filter(|(_, b)| b.hub_structure_id == hub.structure_id)
                .count();
            for slot in existing_bot_count..new_stats.bot_cap {
                spawn_mining_bot(commands, hub.structure_id, pos.0, slot);
            }

            if let Some(entry) = res.registry.sectors.get_mut(&sector)
                && let Some(saved) = entry
                    .structures
                    .iter_mut()
                    .find(|s| s.structure_id == hub.structure_id)
            {
                saved.tier = next_tier;
                saved.hp = hp.current;
                saved.shield = sh.current;
            }
            break;
        }
    }
}

fn handle_place_structures(
    commands: &mut Commands,
    sector: SectorId,
    sold_ids: &[u64],
    res: &mut OutpostCommandResources,
    place_msgs: &mut MessageReader<PlaceOutpostStructureMessage>,
    placed_writer: &mut MessageWriter<OutpostStructurePlacedMessage>,
    q: &mut OutpostCommandQueries,
) {
    let asteroids = sector_asteroid_nodes(sector);
    let active_stronghold_pos = q
        .strongholds
        .iter()
        .find(|(_, hp)| !is_destroyed(hp.current))
        .map(|(p, _)| from_bevy_vec2(p.0));
    let mut existing_hub_records: Vec<(u64, Position)> = q
        .hubs
        .iter()
        .filter(|(_, hub, _, hp, _)| {
            !is_destroyed(hp.current) && !sold_ids.contains(&hub.structure_id)
        })
        .map(|(_, hub, p, _, _)| (hub.structure_id, from_bevy_vec2(p.0)))
        .collect();
    let mut existing_other: Vec<Position> = q
        .turrets
        .iter()
        .filter(|(_, t, _, hp, _)| !is_destroyed(hp.current) && !sold_ids.contains(&t.structure_id))
        .map(|(_, _, p, _, _)| from_bevy_vec2(p.0))
        .chain(
            q.factories
                .iter()
                .filter(|(_, f, _, hp, _)| {
                    !is_destroyed(hp.current) && !sold_ids.contains(&f.structure_id)
                })
                .map(|(_, _, p, _, _)| from_bevy_vec2(p.0)),
        )
        .collect();

    for msg in place_msgs.read() {
        let stats = structure_stats(msg.kind);
        if res.progression.credits < stats.credit_cost
            || res.progression.scrap < stats.scrap_cost
            || res.progression.ore < stats.ore_cost
        {
            continue;
        }
        let candidate = from_bevy_vec2(msg.position);
        let hub_positions: Vec<Position> = existing_hub_records.iter().map(|(_, p)| *p).collect();
        if can_place_outpost_structure_with_stronghold(
            sector,
            msg.kind,
            candidate,
            &hub_positions,
            &existing_other,
            &asteroids,
            active_stronghold_pos,
        )
        .is_err()
        {
            continue;
        }

        res.progression.credits -= stats.credit_cost;
        res.progression.scrap -= stats.scrap_cost;
        res.progression.ore -= stats.ore_cost;
        let structure_id = res.registry.allocate_structure_id();
        let mut parent_hub_id = 0u64;

        match msg.kind {
            StructureKind::MiningHub => {
                existing_hub_records.push((structure_id, candidate));
                spawn_mining_hub(commands, structure_id, 1, msg.position, None, None, 0.0);
                let mut rebound_ids: Vec<u64> = Vec::new();
                for (_, mut fac, fpos, fhp, _) in &mut q.factories {
                    if !is_destroyed(fhp.current)
                        && !sold_ids.contains(&fac.structure_id)
                        && fac.parent_hub_id == 0
                        && fpos.0.distance(msg.position) <= MINING_HUB_TETHER_RADIUS
                    {
                        fac.parent_hub_id = structure_id;
                        rebound_ids.push(fac.structure_id);
                    }
                }
                if !rebound_ids.is_empty()
                    && let Some(entry) = res.registry.sectors.get_mut(&sector)
                {
                    for saved in &mut entry.structures {
                        if rebound_ids.contains(&saved.structure_id) {
                            saved.parent_hub_id = structure_id;
                        }
                    }
                }
            }
            StructureKind::Turret(turret_kind) => {
                existing_other.push(candidate);
                spawn_outpost_turret(
                    commands,
                    structure_id,
                    turret_kind,
                    msg.position,
                    None,
                    None,
                    res.defense_state.has_mastery(),
                );
            }
            StructureKind::Factory(factory_kind) => {
                parent_hub_id = existing_hub_records
                    .iter()
                    .min_by(|(_, a), (_, b)| {
                        let da = to_bevy_vec2(*a).distance_squared(msg.position);
                        let db = to_bevy_vec2(*b).distance_squared(msg.position);
                        da.total_cmp(&db)
                    })
                    .map_or(0, |(id, _)| *id);
                existing_other.push(candidate);
                spawn_outpost_factory(
                    commands,
                    FactorySpawnParams {
                        structure_id,
                        parent_hub_id,
                        kind: factory_kind,
                        pos: msg.position,
                        forge_recipe: ForgeRecipe::default(),
                        shipyard_recipe: ShipyardRecipe::default(),
                        paused: false,
                        output_mode: ShipyardOutputMode::default(),
                        cycle_progress: 0.0,
                        hp_override: None,
                        shield_override: None,
                    },
                );
            }
        }

        let (_, saved_max_shield) =
            structure_max_pools_with_mastery(msg.kind, 1, res.defense_state.has_mastery());
        let elapsed = res.clock_timers.sim_elapsed_secs;
        let entry = res.registry.sectors.entry(sector).or_default();
        entry.last_sim_elapsed_secs = elapsed;
        entry.structures.push(SavedSectorStructure {
            structure_id,
            kind: msg.kind,
            position: candidate,
            hp: stats.hp,
            shield: saved_max_shield,
            tier: 1,
            parent_hub_id,
            forge_recipe: ForgeRecipe::default(),
            shipyard_recipe: ShipyardRecipe::default(),
            paused: false,
            output_mode: ShipyardOutputMode::default(),
            cycle_progress: 0.0,
            ore_remainder: 0.0,
        });

        placed_writer.write(OutpostStructurePlacedMessage {
            kind: msg.kind,
            position: msg.position,
        });
    }
}
