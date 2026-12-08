//! Headless Save / Load snapshot extraction, state restoration, and full progress reset.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::config::{PLAYER_SPAWN_POSITION, reactor_core_catalog};
use domain::equipment::trim_loadout_for_hull;
use domain::fleet::{
    EmpireReservePool, FleetAssignment, TransitSquad, calculate_escort_slot_position,
    fleet_unit_stats, hull_command_capacity,
};
use domain::industry::{SavedSectorRaidState, SavedSectorState};
use domain::movement::clamp_to_world_bounds;
use domain::progression::ShipHullId;
use domain::save::{SaveData, SavedFleetUnit};
use domain::sector::{SectorId, sector_definition};

use crate::components::{
    AbilityCooldowns, Alien, AmbientShip, AsteroidNode, BaseSafeZone, Combatant, DashState,
    DefenseTurret, FireCooldown, FleetOrder, FleetUnit, Health, HomingRocket, JumpGate,
    LaserProjectile, LastHitTime, LootPickup, MiningBot, MiningHub, OutpostFactory, Player,
    Position2D, ProximityMine, Shield, WarpCore,
};
use crate::messages::{
    LoadSaveDataMessage, ResetProgressMessage, SectorChangedMessage, ShipHullChangedMessage,
};
use crate::resources::{
    ActiveSector, AmmoStock, DefenseWaveState, EmpireOverviewCache, EmpireReserveState,
    FleetCommandState, FleetTransitRegistry, NextAlienId, PendingAlienRespawns,
    PendingBonusBoxRespawns, PlayerInput, PlayerLoadout, PlayerProgression, SectorRaidState,
    SectorRegistry, SimRng, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::fleet::spawn_fleet_unit;
use super::industry::collect_sector_outposts_for_save;
use super::sectors::populate_sector_entities;

/// Captures a complete, serializable [`SaveData`] snapshot from live simulation resources and player state.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn extract_save_data(
    active_sector: &ActiveSector,
    player_pos: Vec2,
    player_hp: &Health,
    player_shield: &Shield,
    progression: &PlayerProgression,
    loadout: &PlayerLoadout,
    ammo: &AmmoStock,
    fleet_units: Vec<SavedFleetUnit>,
    highest_defense_wave: u32,
    sector_outposts: Vec<SavedSectorState>,
    raid_states: Vec<SavedSectorRaidState>,
    transit_squads: Vec<TransitSquad>,
    reserve_pool: EmpireReservePool,
    shipyards_globally_paused: bool,
) -> SaveData {
    SaveData {
        sector: active_sector.current,
        player_pos: from_bevy_vec2(player_pos),
        player_hp: player_hp.current.max(0.0),
        player_shield: player_shield.current.max(0.0),
        xp: progression.xp,
        credits: progression.credits,
        scrap: progression.scrap,
        aliens_defeated: progression.aliens_defeated,
        active_hull: loadout.active_hull,
        owned_hulls: loadout.owned_hulls.clone(),
        inventory: loadout.inventory.clone(),
        equipped_lasers: loadout.equipped_lasers.clone(),
        equipped_generators: loadout.equipped_generators.clone(),
        purchased_reactors: loadout.purchased_reactors.clone(),
        system_upgrades: loadout.system_upgrades,
        ammo_plasma: ammo.plasma,
        ammo_cryo: ammo.cryo,
        ammo_acid: ammo.acid,
        ammo_arc: ammo.arc,
        ammo_sab: ammo.sab,
        ammo_rockets: ammo.rockets,
        fleet_units,
        highest_defense_wave,
        ore: progression.ore,
        sector_outposts,
        raid_states,
        transit_squads,
        reserve_pool,
        shipyards_globally_paused,
    }
}

/// Convenience helper for headless tests to snapshot [`SaveData`] directly from a [`World`].
#[must_use]
pub fn extract_save_data_from_world(world: &mut World) -> Option<SaveData> {
    let (player_pos, player_hp, player_shield) = {
        let mut q = world.query_filtered::<(&Position2D, &Health, &Shield), With<Player>>();
        let (pos, hp, sh) = q.iter(world).next()?;
        (pos.0, *hp, *sh)
    };
    let live_fleet: Vec<(FleetUnit, Health, Shield)> = {
        let mut q = world.query::<(&FleetUnit, &Health, &Shield)>();
        q.iter(world)
            .filter(|(_, hp, _)| !is_destroyed(hp.current))
            .map(|(u, hp, sh)| (*u, *hp, *sh))
            .collect()
    };
    let fleet_units: Vec<SavedFleetUnit> = {
        let mut items: Vec<(usize, u64, SavedFleetUnit)> = live_fleet
            .iter()
            .filter(|(u, _, _)| u.assignment == FleetAssignment::FlagshipWing)
            .map(|(u, hp, sh)| {
                (
                    u.slot_index,
                    u.id,
                    SavedFleetUnit {
                        kind: u.kind,
                        hp: hp.current.max(0.0),
                        shield: sh.current.max(0.0),
                    },
                )
            })
            .collect();
        items.sort_by_key(|(slot, id, _)| (*slot, *id));
        items.into_iter().map(|(_, _, s)| s).collect()
    };
    let live_hubs: Vec<(MiningHub, Position2D, Health, Shield)> = {
        let mut q = world.query::<(&MiningHub, &Position2D, &Health, &Shield)>();
        q.iter(world)
            .map(|(h, p, hp, sh)| (*h, *p, *hp, *sh))
            .collect()
    };
    let live_turrets: Vec<(DefenseTurret, Position2D, Health, Shield)> = {
        let mut q = world.query::<(&DefenseTurret, &Position2D, &Health, &Shield)>();
        q.iter(world)
            .map(|(t, p, hp, sh)| (*t, *p, *hp, *sh))
            .collect()
    };
    let live_factories: Vec<(OutpostFactory, Position2D, Health, Shield)> = {
        let mut q = world.query::<(&OutpostFactory, &Position2D, &Health, &Shield)>();
        q.iter(world)
            .map(|(f, p, hp, sh)| (*f, *p, *hp, *sh))
            .collect()
    };
    let active_sector = world.resource::<ActiveSector>();
    let progression = world.resource::<PlayerProgression>();
    let loadout = world.resource::<PlayerLoadout>();
    let ammo = world.resource::<AmmoStock>();
    let defense_state = world.resource::<DefenseWaveState>();
    let sector_registry = world.resource::<SectorRegistry>();
    let raid_state = world.resource::<SectorRaidState>();
    let transit_registry = world.resource::<FleetTransitRegistry>();
    let reserve_state = world.resource::<EmpireReserveState>();
    let sector_outposts = collect_sector_outposts_for_save(
        active_sector.current,
        sector_registry,
        live_hubs.iter().map(|(h, p, hp, sh)| (h, p, hp, sh)),
        live_turrets.iter().map(|(t, p, hp, sh)| (t, p, hp, sh)),
        live_factories.iter().map(|(f, p, hp, sh)| (f, p, hp, sh)),
        live_fleet.iter().map(|(u, hp, sh)| (u, hp, sh)),
    );
    let raid_states = raid_state.to_saved_raid_states();
    let transit_squads = transit_registry.squads.clone();
    Some(extract_save_data(
        active_sector,
        player_pos,
        &player_hp,
        &player_shield,
        progression,
        loadout,
        ammo,
        fleet_units,
        defense_state.highest_wave_cleared,
        sector_outposts,
        raid_states,
        transit_squads,
        reserve_state.pool,
        reserve_state.shipyards_globally_paused,
    ))
}

#[derive(SystemParam)]
pub struct SaveLoadMessages<'w, 's> {
    load_msgs: MessageReader<'w, 's, LoadSaveDataMessage>,
    reset_msgs: MessageReader<'w, 's, ResetProgressMessage>,
    sector_changed: MessageWriter<'w, SectorChangedMessage>,
    hull_changed: MessageWriter<'w, ShipHullChangedMessage>,
}

#[derive(SystemParam)]
pub struct SectorWorldResources<'w> {
    active_sector: ResMut<'w, ActiveSector>,
    config: ResMut<'w, WorldConfig>,
    rng: ResMut<'w, SimRng>,
    next_alien_id: ResMut<'w, NextAlienId>,
    alien_respawns: ResMut<'w, PendingAlienRespawns>,
    box_respawns: ResMut<'w, PendingBonusBoxRespawns>,
    sector_registry: ResMut<'w, SectorRegistry>,
    raid_state: ResMut<'w, SectorRaidState>,
    transit_registry: ResMut<'w, FleetTransitRegistry>,
    reserve_state: ResMut<'w, EmpireReserveState>,
    empire_cache: ResMut<'w, EmpireOverviewCache>,
}

type PlayerRestoreQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Position2D,
        &'static mut Transform,
        &'static mut Health,
        &'static mut Shield,
        &'static mut Combatant,
        &'static mut DashState,
        &'static mut LastHitTime,
        &'static mut FireCooldown,
        &'static mut AbilityCooldowns,
    ),
    With<Player>,
>;

type SectorEntityFilter = Or<(
    With<Alien>,
    With<WarpCore>,
    With<DefenseTurret>,
    With<MiningHub>,
    With<OutpostFactory>,
    With<MiningBot>,
    With<AsteroidNode>,
    With<FleetUnit>,
    With<LaserProjectile>,
    With<HomingRocket>,
    With<JumpGate>,
    With<LootPickup>,
    With<BaseSafeZone>,
    With<ProximityMine>,
    With<AmbientShip>,
)>;

/// Handles [`LoadSaveDataMessage`] and [`ResetProgressMessage`] in `Update` (even while paused).
#[allow(clippy::too_many_arguments)]
pub fn save_load_system(
    mut commands: Commands,
    mut player_input: ResMut<PlayerInput>,
    mut progression: ResMut<PlayerProgression>,
    mut loadout: ResMut<PlayerLoadout>,
    mut ammo: ResMut<AmmoStock>,
    mut fleet_state: ResMut<FleetCommandState>,
    mut defense_state: ResMut<DefenseWaveState>,
    mut sector_res: SectorWorldResources,
    mut msgs: SaveLoadMessages,
    mut player_q: PlayerRestoreQuery,
    old_entities_q: Query<Entity, SectorEntityFilter>,
) {
    let pending_load = msgs.load_msgs.read().last().cloned();
    let mut pending_reset = false;
    for _ in msgs.reset_msgs.read() {
        pending_reset = true;
    }

    // If both arrive in the same frame, reset takes precedence only if no load was sent,
    // or handle reset first then load. Normally only one is emitted per frame.
    if pending_reset && pending_load.is_none() {
        *progression = PlayerProgression::default();
        *loadout = PlayerLoadout::default();
        *ammo = AmmoStock::default();
        *fleet_state = FleetCommandState::default();
        *defense_state = DefenseWaveState::default();
        player_input.weapon_archetype_override = None;

        for entity in &old_entities_q {
            commands.entity(entity).despawn();
        }
        sector_res.alien_respawns.timers.clear();
        sector_res.box_respawns.timers.clear();
        *sector_res.sector_registry = SectorRegistry::default();
        *sector_res.raid_state = SectorRaidState::default();
        *sector_res.transit_registry = FleetTransitRegistry::default();
        *sector_res.reserve_state = EmpireReserveState::default();
        *sector_res.empire_cache = EmpireOverviewCache::default();

        let prev_sector = sector_res.active_sector.current;
        sector_res.active_sector.current = SectorId::FrontierBay;

        populate_sector_entities(
            &mut commands,
            SectorId::FrontierBay,
            &mut sector_res.config,
            &mut sector_res.rng,
            &mut sector_res.next_alien_id,
            &sector_res.sector_registry,
            &mut fleet_state,
        );

        let spawn_pos = to_bevy_vec2(PLAYER_SPAWN_POSITION);
        let max_hp = loadout.effective_max_hp();
        let max_shield = loadout.effective_base_shield() + loadout.stats.total_shield_bonus;

        if let Ok((
            mut pos,
            mut transform,
            mut hp,
            mut shield,
            mut combatant,
            mut dash,
            mut last_hit,
            mut fire_cd,
            mut ability_cd,
        )) = player_q.single_mut()
        {
            pos.0 = spawn_pos;
            transform.translation.x = spawn_pos.x;
            transform.translation.y = spawn_pos.y;
            hp.max = max_hp;
            hp.current = max_hp;
            shield.max = max_shield;
            shield.current = max_shield;
            combatant.hit_radius = loadout.hit_radius();
            *dash = DashState::default();
            last_hit.0 = -100.0;
            fire_cd.0 = 0.0;
            *ability_cd = AbilityCooldowns::default();
        }

        msgs.sector_changed.write(SectorChangedMessage {
            from: prev_sector,
            to: SectorId::FrontierBay,
            arrival_pos: spawn_pos,
        });
        msgs.hull_changed.write(ShipHullChangedMessage {
            hull: ShipHullId::DartMk1,
        });
        return;
    }

    let Some(load_msg) = pending_load else {
        return;
    };
    let data = load_msg.data;

    // 1. Restore progression
    progression.xp = data.xp;
    progression.credits = data.credits;
    progression.scrap = data.scrap;
    progression.ore = data.ore;
    progression.aliens_defeated = data.aliens_defeated;

    // 2. Restore loadout, recalculate reactor bonus MW, trim defensively, recalculate stats
    let reactors = reactor_core_catalog();
    let reactor_bonus_mw: f32 = data
        .purchased_reactors
        .iter()
        .filter_map(|id| reactors.iter().find(|r| r.id == *id))
        .map(|r| r.bonus_mw)
        .sum();

    loadout.active_hull = data.active_hull;
    loadout.owned_hulls = data.owned_hulls;
    loadout.system_upgrades = data.system_upgrades;
    loadout.inventory = data.inventory;
    loadout.equipped_lasers = data.equipped_lasers;
    loadout.equipped_generators = data.equipped_generators;
    loadout.purchased_reactors = data.purchased_reactors;
    loadout.reactor_bonus_mw = reactor_bonus_mw;

    let max_lasers = loadout.max_laser_slots();
    let max_gens = loadout.max_generator_slots();
    let max_mw = loadout.max_power_capacity();
    let l = &mut *loadout;
    trim_loadout_for_hull(
        &l.inventory,
        &mut l.equipped_lasers,
        &mut l.equipped_generators,
        max_lasers,
        max_gens,
        max_mw,
    );
    loadout.recalculate_stats();
    player_input.weapon_archetype_override = None;

    // 3. Restore ammo capacities and clamped reserves
    ammo.sync_capacities(&loadout.system_upgrades);
    ammo.plasma = data.ammo_plasma.min(ammo.plasma_capacity);
    ammo.cryo = data.ammo_cryo.min(ammo.cryo_capacity);
    ammo.acid = data.ammo_acid.min(ammo.acid_capacity);
    ammo.arc = data.ammo_arc.min(ammo.arc_capacity);
    ammo.sab = data.ammo_sab.min(ammo.sab_capacity);
    ammo.rockets = data.ammo_rockets.min(ammo.rockets_capacity);

    // 4. Transition and cleanly repopulate target sector
    for entity in &old_entities_q {
        commands.entity(entity).despawn();
    }
    sector_res.alien_respawns.timers.clear();
    sector_res.box_respawns.timers.clear();
    sector_res
        .sector_registry
        .load_from_saved_states(data.sector_outposts);
    sector_res
        .raid_state
        .load_from_saved_states(data.raid_states);
    sector_res
        .transit_registry
        .load_from_saved(data.transit_squads);
    sector_res.reserve_state.pool = data.reserve_pool;
    sector_res.reserve_state.shipyards_globally_paused = data.shipyards_globally_paused;
    *sector_res.empire_cache = EmpireOverviewCache::default();

    // Reset fleet command state before populate_sector_entities so restored garrisons
    // and FlagshipWing units allocate distinct monotonic unit IDs.
    *fleet_state = FleetCommandState::default();

    let prev_sector = sector_res.active_sector.current;
    sector_res.active_sector.current = data.sector;

    populate_sector_entities(
        &mut commands,
        data.sector,
        &mut sector_res.config,
        &mut sector_res.rng,
        &mut sector_res.next_alien_id,
        &sector_res.sector_registry,
        &mut fleet_state,
    );

    // 5. Place player at clamped position with clamped HP/Shield
    let sector_def = sector_definition(data.sector);
    let clamped_pos = clamp_to_world_bounds(data.player_pos, sector_def.world_bounds);
    let arrival_pos = to_bevy_vec2(clamped_pos);
    let new_max_hp = loadout.effective_max_hp();
    let new_max_shield = loadout.effective_base_shield() + loadout.stats.total_shield_bonus;

    if let Ok((
        mut pos,
        mut transform,
        mut hp,
        mut shield,
        mut combatant,
        mut dash,
        mut last_hit,
        mut fire_cd,
        mut ability_cd,
    )) = player_q.single_mut()
    {
        pos.0 = arrival_pos;
        transform.translation.x = arrival_pos.x;
        transform.translation.y = arrival_pos.y;
        hp.max = new_max_hp;
        hp.current = data.player_hp.clamp(0.0, new_max_hp);
        shield.max = new_max_shield;
        shield.current = data.player_shield.clamp(0.0, new_max_shield);
        combatant.hit_radius = loadout.hit_radius();
        *dash = DashState::default();
        last_hit.0 = -100.0;
        fire_cd.0 = 0.0;
        *ability_cd = AbilityCooldowns::default();
    }

    // 6. Respawn saved FlagshipWing Personal Fleet units around arrival_pos (enforcing hull command capacity)
    *defense_state = DefenseWaveState {
        highest_wave_cleared: data.highest_defense_wave,
        ..Default::default()
    };
    let max_cmd = hull_command_capacity(loadout.active_hull);
    let mut used_cmd = 0u32;
    let total_saved = data.fleet_units.len();
    let mut slot = 0usize;
    for saved in data.fleet_units {
        if saved.hp <= 0.0 {
            continue;
        }
        let stats = fleet_unit_stats(saved.kind);
        if used_cmd.saturating_add(stats.command_cost) > max_cmd {
            continue;
        }
        used_cmd = used_cmd.saturating_add(stats.command_cost);
        let raw_slot =
            calculate_escort_slot_position(from_bevy_vec2(arrival_pos), 0.0, slot, total_saved);
        let clamped_slot = to_bevy_vec2(clamp_to_world_bounds(raw_slot, sector_def.world_bounds));
        spawn_fleet_unit(
            &mut commands,
            &mut fleet_state,
            saved.kind,
            clamped_slot,
            0.0,
            slot,
            FleetOrder::EscortFlagship,
            FleetAssignment::FlagshipWing,
            Some(saved.hp),
            Some(saved.shield),
        );
        slot += 1;
    }

    msgs.sector_changed.write(SectorChangedMessage {
        from: prev_sector,
        to: data.sector,
        arrival_pos,
    });
    msgs.hull_changed.write(ShipHullChangedMessage {
        hull: data.active_hull,
    });
}
