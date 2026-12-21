//! Headless Save / Load snapshot extraction, state restoration, and full progress reset.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::config::{BASE_SAFE_ZONE, PLAYER_SPAWN_POSITION, reactor_core_catalog};
use domain::equipment::trim_loadout_for_hull;
use domain::fleet::{
    EmpireReservePool, FleetAssignment, FleetStance, TransitSquad, calculate_escort_slot_position,
    fleet_unit_stats, hull_command_capacity,
};
use domain::industry::{SavedOffscreenRaid, SavedSectorRaidState, SavedSectorState, StructureKind};
use domain::models::LaserAmmoType;
use domain::movement::clamp_to_world_bounds;
use domain::progression::ShipHullId;
use domain::save::{SaveData, SavedFleetUnit};
use domain::sector::{SectorId, sector_definition};

use crate::components::{
    AbilityCooldowns, AimState, Alien, Combatant, DashState, DefenseTurret, FireCooldown,
    FleetUnit, Health, LastHitTime, MiningHub, OutpostFactory, Player, Position2D, RaiderTarget,
    SectorScoped, Shield,
};
use crate::messages::{
    LoadSaveDataMessage, ResetProgressMessage, SectorChangedMessage, ShipHullChangedMessage,
};
use crate::resources::{
    ActiveSector, AmmoStock, ConquestState, DefenseWaveState, EmpireOverviewCache,
    EmpireReserveState, FleetCommandState, FleetTransitRegistry, NextAlienId, NextSquadId,
    PendingAlienRespawns, PendingBonusBoxRespawns, PendingQuestToasts, PlayerInput, PlayerLoadout,
    PlayerProgression, QuestState, SectorRaidState, SectorRegistry, SimClockTimers, SimRng,
    SimTickCounter, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::fleet::{FleetSpawnParams, default_order_for_stance, spawn_fleet_unit};
use super::industry::{
    collect_offscreen_raids_for_save, collect_sector_outposts_for_save,
    promote_offscreen_raid_to_live,
};
use super::quests::{RetroactiveQuestSnapshot, sync_retroactive_quests};
use super::sectors::{SectorPopulateCtx, despawn_sector_scoped, populate_sector_entities};

/// Grouped snapshot inputs for [`extract_save_data`].
pub struct SaveSnapshotInput<'a> {
    pub active_sector: &'a ActiveSector,
    pub player_pos: Vec2,
    pub player_hp: &'a Health,
    pub player_shield: &'a Shield,
    pub progression: &'a PlayerProgression,
    pub loadout: &'a PlayerLoadout,
    pub ammo: &'a AmmoStock,
    pub fleet_units: Vec<SavedFleetUnit>,
    pub highest_defense_wave: u32,
    pub defense_gate_clears: u32,
    pub sector_outposts: Vec<SavedSectorState>,
    pub raid_states: Vec<SavedSectorRaidState>,
    pub transit_squads: Vec<TransitSquad>,
    pub reserve_pool: EmpireReservePool,
    pub shipyards_globally_paused: bool,
    pub default_stance: FleetStance,
    pub selected_ammo: LaserAmmoType,
    pub offscreen_raids: Vec<SavedOffscreenRaid>,
    pub liberated_sectors: Vec<SectorId>,
}

/// Captures a complete, serializable [`SaveData`] snapshot from live simulation resources and player state.
///
/// Safe `DefenseGate` save policy: if the player is currently inside `SectorId::DefenseGate`,
/// saves a clean return state at `SectorId::FrontierBay`'s Base Safe Zone while preserving all
/// earned progression, loadout, ammo, fleet, outposts, and `highest_defense_wave`.
///
/// # Quest state caveat
/// [`SaveSnapshotInput`] does not carry quest progression, so this function always leaves
/// [`SaveData::quest_state`] empty. Callers saving a live world must use
/// [`extract_save_data_from_world`] (which copies [`QuestState::data`](crate::QuestState)) or
/// assign [`SaveData::quest_state`] themselves before persisting.
#[must_use]
pub fn extract_save_data(input: SaveSnapshotInput<'_>) -> SaveData {
    let (saved_sector, saved_pos) = if input.active_sector.current == SectorId::DefenseGate {
        (SectorId::FrontierBay, BASE_SAFE_ZONE.center())
    } else {
        (
            input.active_sector.current,
            from_bevy_vec2(input.player_pos),
        )
    };

    SaveData {
        sector: saved_sector,
        player_pos: saved_pos,
        player_hp: input.player_hp.current.max(1.0),
        player_shield: input.player_shield.current.max(0.0),
        xp: input.progression.xp,
        credits: input.progression.credits,
        scrap: input.progression.scrap,
        aliens_defeated: input.progression.aliens_defeated,
        active_hull: input.loadout.active_hull,
        owned_hulls: input.loadout.owned_hulls.clone(),
        inventory: input.loadout.inventory.clone(),
        equipped_lasers: input.loadout.equipped_lasers.clone(),
        equipped_generators: input.loadout.equipped_generators.clone(),
        purchased_reactors: input.loadout.purchased_reactors.clone(),
        active_weapon_emitter: input.loadout.active_weapon_emitter,
        unlocked_weapon_emitters: input.loadout.unlocked_weapon_emitters.clone(),
        active_shield_modulator: input.loadout.active_shield_modulator,
        unlocked_shield_modulators: input.loadout.unlocked_shield_modulators.clone(),
        auto_rocket_cpu_unlocked: input.loadout.auto_rocket_cpu_unlocked,
        auto_rocket_cpu_enabled: input.loadout.auto_rocket_cpu_enabled,
        system_upgrades: input.loadout.system_upgrades,
        ammo_plasma: input.ammo.plasma,
        ammo_cryo: input.ammo.cryo,
        ammo_acid: input.ammo.acid,
        ammo_arc: input.ammo.arc,
        ammo_sab: input.ammo.sab,
        ammo_rockets: input.ammo.rockets,
        fleet_units: input.fleet_units,
        highest_defense_wave: input.highest_defense_wave,
        defense_gate_clears: input.defense_gate_clears,
        ore: input.progression.ore,
        sector_outposts: input.sector_outposts,
        raid_states: input.raid_states,
        transit_squads: input.transit_squads,
        reserve_pool: input.reserve_pool,
        shipyards_globally_paused: input.shipyards_globally_paused,
        default_stance: input.default_stance,
        selected_ammo: input.selected_ammo,
        offscreen_raids: input.offscreen_raids,
        liberated_sectors: input.liberated_sectors,
        quest_state: Default::default(),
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
    let live_raiders: Vec<(Alien, RaiderTarget, Health)> = {
        let mut q = world.query::<(&Alien, &RaiderTarget, &Health)>();
        q.iter(world).map(|(a, r, hp)| (*a, *r, *hp)).collect()
    };
    let active_sector = world.resource::<ActiveSector>();
    let progression = world.resource::<PlayerProgression>();
    let loadout = world.resource::<PlayerLoadout>();
    let ammo = world.resource::<AmmoStock>();
    let defense_state = world.resource::<DefenseWaveState>();
    let sector_registry = world.resource::<SectorRegistry>();
    let clock_timers = world.resource::<SimClockTimers>();
    let raid_state = world.resource::<SectorRaidState>();
    let transit_registry = world.resource::<FleetTransitRegistry>();
    let reserve_state = world.resource::<EmpireReserveState>();
    let fleet_state = world.resource::<FleetCommandState>();
    let conquest_state = world.resource::<ConquestState>();
    let player_input = world.resource::<PlayerInput>();
    let quest_state = world.resource::<QuestState>();
    let sector_outposts = collect_sector_outposts_for_save(
        active_sector.current,
        clock_timers.sim_elapsed_secs,
        sector_registry,
        live_hubs.iter().map(|(h, p, hp, sh)| (h, p, hp, sh)),
        live_turrets.iter().map(|(t, p, hp, sh)| (t, p, hp, sh)),
        live_factories.iter().map(|(f, p, hp, sh)| (f, p, hp, sh)),
        live_fleet.iter().map(|(u, hp, sh)| (u, hp, sh)),
    );
    let raid_states = raid_state.to_saved_raid_states();
    let offscreen_raids = collect_offscreen_raids_for_save(
        active_sector.current,
        raid_state,
        conquest_state,
        live_hubs.iter().map(|(h, p, hp, _)| (h, p, hp)),
        live_raiders.iter().map(|(a, r, hp)| (a, r, hp)),
    );
    let transit_squads = transit_registry.squads.clone();
    let mut save = extract_save_data(SaveSnapshotInput {
        active_sector,
        player_pos,
        player_hp: &player_hp,
        player_shield: &player_shield,
        progression,
        loadout,
        ammo,
        fleet_units,
        highest_defense_wave: defense_state.highest_wave_cleared,
        defense_gate_clears: defense_state.defense_gate_clears,
        sector_outposts,
        raid_states,
        transit_squads,
        reserve_pool: reserve_state.pool,
        shipyards_globally_paused: reserve_state.shipyards_globally_paused,
        default_stance: fleet_state.default_stance,
        selected_ammo: player_input.selected_ammo,
        offscreen_raids,
        liberated_sectors: conquest_state.liberated_sectors.clone(),
    });
    save.quest_state = quest_state.data.clone();
    Some(save)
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
    next_squad_id: ResMut<'w, NextSquadId>,
    sim_tick_counter: ResMut<'w, SimTickCounter>,
    alien_respawns: ResMut<'w, PendingAlienRespawns>,
    box_respawns: ResMut<'w, PendingBonusBoxRespawns>,
    sector_registry: ResMut<'w, SectorRegistry>,
    clock_timers: ResMut<'w, SimClockTimers>,
    raid_state: ResMut<'w, SectorRaidState>,
    transit_registry: ResMut<'w, FleetTransitRegistry>,
    reserve_state: ResMut<'w, EmpireReserveState>,
    empire_cache: ResMut<'w, EmpireOverviewCache>,
    conquest_state: ResMut<'w, ConquestState>,
    quest_state: ResMut<'w, QuestState>,
    quest_toasts: ResMut<'w, PendingQuestToasts>,
}

type PlayerRestoreQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Position2D,
        &'static mut Transform,
        &'static mut AimState,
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

type WorldResetEntityFilter = Or<(With<SectorScoped>, With<FleetUnit>)>;

#[derive(SystemParam)]
pub struct SaveLoadPlayerResources<'w> {
    player_input: ResMut<'w, PlayerInput>,
    progression: ResMut<'w, PlayerProgression>,
    loadout: ResMut<'w, PlayerLoadout>,
    ammo: ResMut<'w, AmmoStock>,
    fleet_state: ResMut<'w, FleetCommandState>,
    defense_state: ResMut<'w, DefenseWaveState>,
}

/// Handles [`LoadSaveDataMessage`] and [`ResetProgressMessage`] in `Update` (even while paused).
pub fn save_load_system(
    mut commands: Commands,
    player_res: SaveLoadPlayerResources,
    mut sector_res: SectorWorldResources,
    mut msgs: SaveLoadMessages,
    mut player_q: PlayerRestoreQuery,
    old_entities_q: Query<Entity, WorldResetEntityFilter>,
) {
    let SaveLoadPlayerResources {
        mut player_input,
        mut progression,
        mut loadout,
        mut ammo,
        mut fleet_state,
        mut defense_state,
    } = player_res;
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
        *player_input = PlayerInput::default();

        despawn_sector_scoped(&mut commands, old_entities_q.iter());
        sector_res.alien_respawns.timers.clear();
        sector_res.box_respawns.timers.clear();
        *sector_res.rng = SimRng::default();
        *sector_res.next_alien_id = NextAlienId::default();
        *sector_res.next_squad_id = NextSquadId::default();
        *sector_res.sim_tick_counter = SimTickCounter::default();
        *sector_res.sector_registry = SectorRegistry::default();
        *sector_res.clock_timers = SimClockTimers::default();
        *sector_res.raid_state = SectorRaidState::default();
        *sector_res.transit_registry = FleetTransitRegistry::default();
        *sector_res.reserve_state = EmpireReserveState::default();
        *sector_res.empire_cache = EmpireOverviewCache::default();
        *sector_res.conquest_state = ConquestState::default();
        *sector_res.quest_state = QuestState::default();
        sector_res.quest_toasts.queue.clear();

        let prev_sector = sector_res.active_sector.current;
        sector_res.active_sector.current = SectorId::FrontierBay;

        populate_sector_entities(
            &mut commands,
            SectorPopulateCtx {
                sector_id: SectorId::FrontierBay,
                config: &mut sector_res.config,
                rng: &mut sector_res.rng,
                next_alien_id: &mut sector_res.next_alien_id,
                next_squad_id: &mut sector_res.next_squad_id,
                registry: &sector_res.sector_registry,
                fleet_state: &mut fleet_state,
                reserve_state: &mut sector_res.reserve_state,
                live_wing_count: 0,
                has_mastery: false,
                conquest: &sector_res.conquest_state,
            },
        );

        let spawn_pos = to_bevy_vec2(PLAYER_SPAWN_POSITION);
        let max_hp = loadout.effective_max_hp();
        let max_shield = loadout.effective_max_shield();

        if let Ok((
            mut pos,
            mut transform,
            mut aim,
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
            *aim = AimState {
                angle: 0.0,
                facing_left: false,
                target_world: spawn_pos + Vec2::X * 100.0,
            };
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
    sector_res.quest_state.data = data.quest_state;
    sector_res.quest_toasts.queue.clear();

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
    loadout.active_weapon_emitter = data.active_weapon_emitter;
    loadout.unlocked_weapon_emitters = data.unlocked_weapon_emitters;
    loadout.active_shield_modulator = data.active_shield_modulator;
    loadout.unlocked_shield_modulators = data.unlocked_shield_modulators;
    loadout.auto_rocket_cpu_unlocked = data.auto_rocket_cpu_unlocked;
    loadout.auto_rocket_cpu_enabled = data.auto_rocket_cpu_unlocked && data.auto_rocket_cpu_enabled;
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
    *player_input = PlayerInput {
        selected_ammo: data.selected_ammo,
        ..Default::default()
    };

    // 3. Restore ammo capacities and clamped reserves
    ammo.sync_capacities(&loadout.system_upgrades);
    ammo.plasma = data.ammo_plasma.min(ammo.plasma_capacity);
    ammo.cryo = data.ammo_cryo.min(ammo.cryo_capacity);
    ammo.acid = data.ammo_acid.min(ammo.acid_capacity);
    ammo.arc = data.ammo_arc.min(ammo.arc_capacity);
    ammo.sab = data.ammo_sab.min(ammo.sab_capacity);
    ammo.rockets = data.ammo_rockets.min(ammo.rockets_capacity);

    // 4. Transition and cleanly repopulate target sector
    despawn_sector_scoped(&mut commands, old_entities_q.iter());
    sector_res.alien_respawns.timers.clear();
    sector_res.box_respawns.timers.clear();
    let restored_elapsed = sector_res
        .sector_registry
        .load_from_saved_states(data.sector_outposts);
    *sector_res.clock_timers = SimClockTimers {
        sim_elapsed_secs: restored_elapsed,
        ..Default::default()
    };
    sector_res
        .raid_state
        .load_from_saved_states(data.raid_states, data.offscreen_raids);
    sector_res
        .transit_registry
        .load_from_saved(data.transit_squads);
    sector_res.reserve_state.pool = data.reserve_pool;
    sector_res.reserve_state.shipyards_globally_paused = data.shipyards_globally_paused;
    *sector_res.empire_cache = EmpireOverviewCache::default();

    // Reset fleet command state before populate_sector_entities so restored garrisons
    // and FlagshipWing units allocate distinct monotonic unit IDs, preserving saved default_stance.
    *fleet_state = FleetCommandState {
        default_stance: data.default_stance,
        next_unit_id: 0,
    };

    let prev_sector = sector_res.active_sector.current;
    sector_res.active_sector.current = data.sector;

    // Restore DefenseWaveState BEFORE populate_sector_entities so restored open-sector turrets
    // receive their Galaxy Gate Mastery (+15% max shield) when defense_gate_clears >= 1.
    *defense_state = DefenseWaveState {
        highest_wave_cleared: data.highest_defense_wave,
        defense_gate_clears: data.defense_gate_clears,
        ..Default::default()
    };
    *sector_res.conquest_state = ConquestState {
        liberated_sectors: data.liberated_sectors,
        ..Default::default()
    };

    let max_cmd = hull_command_capacity(loadout.active_hull);
    let mut expected_wing_count = 0usize;
    let mut expected_wing_cmd = 0u32;
    for saved in &data.fleet_units {
        if saved.hp <= 0.0 {
            continue;
        }
        let cost = fleet_unit_stats(saved.kind).command_cost;
        if expected_wing_cmd.saturating_add(cost) <= max_cmd {
            expected_wing_cmd = expected_wing_cmd.saturating_add(cost);
            expected_wing_count += 1;
        }
    }

    *sector_res.next_squad_id = NextSquadId::default();
    populate_sector_entities(
        &mut commands,
        SectorPopulateCtx {
            sector_id: data.sector,
            config: &mut sector_res.config,
            rng: &mut sector_res.rng,
            next_alien_id: &mut sector_res.next_alien_id,
            next_squad_id: &mut sector_res.next_squad_id,
            registry: &sector_res.sector_registry,
            fleet_state: &mut fleet_state,
            reserve_state: &mut sector_res.reserve_state,
            live_wing_count: expected_wing_count,
            has_mastery: defense_state.has_mastery(),
            conquest: &sector_res.conquest_state,
        },
    );

    // 5. Place player at clamped position with clamped HP/Shield, and promote any persisted
    // raid in the loaded sector into live raiders.
    let sector_def = sector_definition(data.sector);
    let clamped_pos = clamp_to_world_bounds(data.player_pos, sector_def.world_bounds);
    let arrival_pos = to_bevy_vec2(clamped_pos);
    promote_offscreen_raid_to_live(
        &mut commands,
        data.sector,
        arrival_pos,
        &mut sector_res.raid_state,
        &sector_res.sector_registry,
        &mut sector_res.next_alien_id,
        &mut sector_res.rng,
    );
    let new_max_hp = loadout.effective_max_hp();
    let new_max_shield = loadout.effective_max_shield();

    if let Ok((
        mut pos,
        mut transform,
        mut aim,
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
        *aim = AimState {
            angle: 0.0,
            facing_left: false,
            target_world: arrival_pos + Vec2::X * 100.0,
        };
        hp.max = new_max_hp;
        hp.current = data.player_hp.clamp(1.0, new_max_hp);
        shield.max = new_max_shield;
        shield.current = data.player_shield.clamp(0.0, new_max_shield);
        combatant.hit_radius = loadout.hit_radius();
        *dash = DashState::default();
        last_hit.0 = -100.0;
        fire_cd.0 = 0.0;
        *ability_cd = AbilityCooldowns::default();
    }

    // 6. Respawn saved FlagshipWing Personal Fleet units around arrival_pos (enforcing hull command capacity)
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
            sector_res.reserve_state.pool.add(saved.kind, 1);
            continue;
        }
        used_cmd = used_cmd.saturating_add(stats.command_cost);
        let raw_slot =
            calculate_escort_slot_position(from_bevy_vec2(arrival_pos), 0.0, slot, total_saved);
        let clamped_slot = to_bevy_vec2(clamp_to_world_bounds(raw_slot, sector_def.world_bounds));
        let restored_order = default_order_for_stance(data.default_stance, clamped_slot);
        spawn_fleet_unit(
            &mut commands,
            &mut fleet_state,
            FleetSpawnParams {
                kind: saved.kind,
                pos: clamped_slot,
                heading: 0.0,
                slot_index: slot,
                order: restored_order,
                assignment: FleetAssignment::FlagshipWing,
                hp_override: Some(saved.hp),
                shield_override: Some(saved.shield),
            },
        );
        slot += 1;
    }

    let has_live_fleet = slot > 0;
    let (has_live_hub, has_live_factory) = sector_res
        .sector_registry
        .sectors
        .get(&data.sector)
        .map_or((false, false), |s| {
            (
                s.structures
                    .iter()
                    .any(|st| matches!(st.kind, StructureKind::MiningHub)),
                s.structures
                    .iter()
                    .any(|st| matches!(st.kind, StructureKind::Factory(_))),
            )
        });
    sync_retroactive_quests(
        &mut sector_res.quest_state,
        None,
        RetroactiveQuestSnapshot {
            active_sector: data.sector,
            loadout: &loadout,
            defense_state: &defense_state,
            conquest_state: &sector_res.conquest_state,
            sector_registry: &sector_res.sector_registry,
            reserve_state: &sector_res.reserve_state,
            has_live_fleet,
            has_live_hub,
            has_live_factory,
        },
    );

    msgs.sector_changed.write(SectorChangedMessage {
        from: prev_sector,
        to: data.sector,
        arrival_pos,
    });
    msgs.hull_changed.write(ShipHullChangedMessage {
        hull: data.active_hull,
    });
}
