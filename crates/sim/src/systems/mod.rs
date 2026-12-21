//! Headless gameplay systems for `SimPlugin`, organized by domain responsibility.

pub mod ai;
pub mod boss;
pub mod combat;
pub mod defense;
pub mod economy;
pub mod fleet;
pub mod industry;
pub mod npc_roles;
pub mod player;
pub mod projectiles;
pub mod quests;
pub mod save_load;
pub mod sectors;
pub mod stronghold;
pub mod weapons;

pub use ai::{alien_ai_system, alien_respawn_system, tick_status_effects_system};
pub use boss::{boss_ai_and_phase_system, boss_and_pylon_destruction_system, spawn_boss_entity};
pub use combat::{
    alien_destruction_system, entity_shield_and_fleet_repair_system,
    player_death_and_respawn_system,
};
pub use defense::{
    defense_turret_destruction_system, defense_turret_system, defense_wave_director_system,
    process_defense_commands_system,
};
pub use economy::process_economy_and_loadout_system;
pub use fleet::{
    fleet_ai_system, fleet_destruction_system, fleet_transit_system, process_fleet_commands_system,
    process_sector_sweep_commands_system, sector_sweep_reinforce_system,
};
pub use industry::{
    background_sector_production_system, collect_offscreen_raids_for_save,
    collect_sector_outposts_for_save, mining_bot_destruction_system, mining_hub_and_bots_system,
    outpost_destruction_system, outpost_factory_production_system, process_outpost_commands_system,
    refresh_empire_overview_system, sector_base_raid_system, tick_sector_registry_clock_system,
};
pub use npc_roles::{
    aegis_weaver_support_system, ambient_ships_system, hive_carrier_spawn_system,
    sapper_mine_system,
};
pub use player::{
    player_aiming_system, player_auto_repair_system, player_movement_and_dash_system,
};
pub use projectiles::{step_homing_rockets_system, step_projectiles_system};
pub use quests::process_quest_commands_system;
pub use save_load::{
    SaveSnapshotInput, extract_save_data, extract_save_data_from_world, save_load_system,
};
pub use sectors::{jump_gate_system, step_loot_and_tractor_system};
pub use stronghold::{
    alien_defense_turret_system, process_conquest_commands_system, spawn_sector_stronghold,
    stronghold_destruction_and_liberation_system, stronghold_director_system,
};
pub use weapons::player_weapons_and_abilities_system;

use std::f32::consts::TAU;

use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::config::{
    PLAYER_MAX_HP, PLAYER_MAX_SHIELD, PLAYER_SPAWN_POSITION, alien_hit_radius, alien_stats,
};
use domain::models::{AlienBehavior, AlienType, Faction};
use domain::spawn::{generate_random_position, validate_spawn_position};

use crate::components::{
    AbilityCooldowns, AimState, Alien, AlienDefenseTurret, AlienWander, AmbientShip, Boss,
    CarrierSpawner, CombatDamageTimer, Combatant, DashState, DefenseTurret, FireCooldown,
    FleetUnit, Health, JuggernautBarrage, LastHitTime, MineLayerCooldown, MiningBot, Player,
    Position2D, SectorScoped, Shield, StatusEffects,
};
use crate::resources::{
    ActiveSector, ConquestState, EmpireReserveState, FleetCommandState, NextAlienId, NextSquadId,
    PlayerLoadout, SectorRegistry, SimPaused, SimRng, SimTickCounter, SpatialIndex, WorldConfig,
};
use crate::to_bevy_vec2;

/// Explicit `Update` system set containing `SimPlugin`'s ordered command & save/load chain.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SimUpdateSet;

/// Ordered simulation phases executed inside `FixedUpdate` (60 Hz).
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimSet {
    Input,
    Movement,
    Aiming,
    Weapons,
    Projectiles,
    Ai,
    Combat,
    Repair,
    Cleanup,
}

/// Run condition: returns `true` when the simulation is not paused by a modal.
#[must_use]
pub fn sim_is_playing(paused: Res<SimPaused>) -> bool {
    !paused.0
}

/// Increments the fixed-step simulation tick counter.
pub fn increment_sim_tick(mut counter: ResMut<SimTickCounter>) {
    counter.ticks += 1;
}

/// Rebuilds the 2D uniform [`SpatialIndex`] once per `FixedUpdate` tick with all live,
/// targetable [`Combatant`] entities.
pub fn rebuild_spatial_index_system(
    mut index: ResMut<SpatialIndex>,
    combatants_q: Query<(Entity, &Combatant, &Position2D, &Health)>,
) {
    index.clear();
    for (entity, combatant, pos, health) in &combatants_q {
        if combatant.is_targetable && !is_destroyed(health.current) {
            index.insert(entity, pos.0, combatant.hit_radius);
        }
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct SpawnInitialWorldResources<'w> {
    active_sector: Res<'w, ActiveSector>,
    loadout: Res<'w, PlayerLoadout>,
    config: ResMut<'w, WorldConfig>,
    rng: ResMut<'w, SimRng>,
    next_alien_id: ResMut<'w, NextAlienId>,
    next_squad_id: ResMut<'w, NextSquadId>,
    sector_registry: Res<'w, SectorRegistry>,
    fleet_state: ResMut<'w, FleetCommandState>,
    reserve_state: ResMut<'w, EmpireReserveState>,
    conquest_state: Res<'w, ConquestState>,
}

/// Spawns the Player ship and populates the initial sector (`FrontierBay`) at `Startup`.
pub fn spawn_initial_world(mut commands: Commands, mut res: SpawnInitialWorldResources) {
    let active_sector = &res.active_sector;
    let loadout = &res.loadout;
    let config = &mut res.config;
    let rng = &mut res.rng;
    let next_alien_id = &mut res.next_alien_id;
    let next_squad_id = &mut res.next_squad_id;
    let sector_registry = &res.sector_registry;
    let fleet_state = &mut res.fleet_state;
    let reserve_state = &mut res.reserve_state;
    let conquest_state = &res.conquest_state;
    let spawn_pos = to_bevy_vec2(PLAYER_SPAWN_POSITION);
    commands.spawn((
        Player,
        Combatant {
            faction: Faction::Player,
            hit_radius: loadout.hit_radius(),
            is_targetable: true,
        },
        Position2D(spawn_pos),
        Transform::from_xyz(spawn_pos.x, spawn_pos.y, 10.0),
        AimState {
            angle: 0.0,
            facing_left: false,
            target_world: spawn_pos + Vec2::X * 100.0,
        },
        Health {
            current: PLAYER_MAX_HP,
            max: PLAYER_MAX_HP,
        },
        Shield {
            current: PLAYER_MAX_SHIELD,
            max: PLAYER_MAX_SHIELD,
        },
        LastHitTime(-100.0),
        DashState::default(),
        FireCooldown(0.0),
        AbilityCooldowns::default(),
    ));

    sectors::populate_sector_entities(
        &mut commands,
        sectors::SectorPopulateCtx {
            sector_id: active_sector.current,
            config,
            rng,
            next_alien_id,
            next_squad_id,
            registry: sector_registry,
            fleet_state,
            reserve_state,
            live_wing_count: 0,
            has_mastery: false,
            conquest: conquest_state,
        },
    );
}

pub(super) fn pick_valid_alien_spawn(config: &WorldConfig, rng: &mut SimRng) -> Vec2 {
    let bounds = config.world_bounds();
    let excluded: Vec<_> = config.active_safe_zone().into_iter().collect();
    for _ in 0..64 {
        let candidate = generate_random_position(bounds, rng.next_f32(), rng.next_f32());
        let validated = validate_spawn_position(candidate, bounds, &excluded);
        if validated.is_valid {
            return to_bevy_vec2(validated.pos);
        }
    }
    Vec2::new(bounds.max_x * 0.25, bounds.max_y * 0.5)
}

pub(super) fn spawn_alien_entity(
    commands: &mut Commands,
    alien_type: AlienType,
    pos: Vec2,
    next_id: &mut NextAlienId,
    rng: &mut SimRng,
) -> Entity {
    let stats = alien_stats(alien_type);
    let id = next_id.allocate();
    let orbit_direction = if rng.next_f32() < 0.5 { 1.0 } else { -1.0 };
    let heading = rng.next_f32() * TAU;

    let mut entity_cmd = commands.spawn((
        SectorScoped,
        Alien {
            id,
            alien_type,
            behavior: AlienBehavior::Wandering,
            orbit_direction,
            heading,
        },
        Combatant {
            faction: Faction::Enemy,
            hit_radius: alien_hit_radius(alien_type),
            is_targetable: true,
        },
        Position2D(pos),
        Transform::from_xyz(pos.x, pos.y, 5.0).with_rotation(Quat::from_rotation_z(heading)),
        Health {
            current: stats.hp,
            max: stats.hp,
        },
        Shield {
            current: stats.shield,
            max: stats.shield,
        },
        CombatDamageTimer::default(),
        FireCooldown(rng.next_f32() * 2.0),
        StatusEffects::default(),
        AlienWander {
            heading,
            retarget_timer: 2.0 + rng.next_f32() * 4.0,
        },
    ));

    match alien_type {
        AlienType::HiveCarrier => {
            entity_cmd.insert(CarrierSpawner {
                cooldown: 2.0,
                active_mites: 0,
            });
        }
        AlienType::Sapper => {
            entity_cmd.insert(MineLayerCooldown(1.5));
        }
        AlienType::Juggernaut => {
            entity_cmd.insert(JuggernautBarrage::default());
        }
        _ => {}
    }
    entity_cmd.id()
}

type SyncHeadingTags = (
    Option<&'static Alien>,
    Option<&'static Boss>,
    Option<&'static AmbientShip>,
    Option<&'static FleetUnit>,
    Option<&'static DefenseTurret>,
    Option<&'static AlienDefenseTurret>,
    Option<&'static MiningBot>,
);

/// Synchronizes authoritative `Position2D` coordinates (and alien / boss / ambient / fleet / turret / bot heading) to Bevy `Transform`.
pub fn sync_position_to_transform_system(
    mut query: Query<(&Position2D, &mut Transform, SyncHeadingTags)>,
) {
    for (pos, mut transform, (alien, boss, ambient, fleet_unit, turret, alien_turret, bot)) in
        &mut query
    {
        transform.translation.x = pos.0.x;
        transform.translation.y = pos.0.y;
        if let Some(alien) = alien {
            transform.rotation = Quat::from_rotation_z(alien.heading);
        } else if let Some(b) = boss {
            transform.rotation = Quat::from_rotation_z(b.heading);
        } else if let Some(ship) = ambient {
            transform.rotation = Quat::from_rotation_z(ship.heading);
        } else if let Some(unit) = fleet_unit {
            transform.rotation = Quat::from_rotation_z(unit.heading);
        } else if let Some(t) = turret {
            transform.rotation = Quat::from_rotation_z(t.aim_angle);
        } else if let Some(at) = alien_turret {
            transform.rotation = Quat::from_rotation_z(at.aim_angle);
        } else if let Some(b) = bot {
            transform.rotation = Quat::from_rotation_z(b.heading);
        }
    }
}
