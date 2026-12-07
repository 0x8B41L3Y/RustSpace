//! Headless gameplay systems for `SimPlugin`, organized by domain responsibility.

pub mod ai;
pub mod combat;
pub mod economy;
pub mod player;
pub mod projectiles;
pub mod weapons;

pub use ai::{alien_ai_system, alien_respawn_system, tick_status_effects_system};
pub use combat::{alien_destruction_system, player_death_and_respawn_system};
pub use economy::process_economy_and_loadout_system;
pub use player::{
    player_aiming_system, player_auto_repair_system, player_movement_and_dash_system,
};
pub use projectiles::{step_homing_rockets_system, step_projectiles_system};
pub use weapons::player_weapons_and_abilities_system;

use std::f32::consts::TAU;

use bevy::prelude::*;
use domain::config::{PLAYER_MAX_HP, PLAYER_MAX_SHIELD, PLAYER_SPAWN_POSITION, alien_stats};
use domain::models::{AlienBehavior, AlienType};
use domain::spawn::{
    determine_alien_type, generate_random_position, is_advanced_alien, validate_spawn_position,
};

use crate::components::{
    AbilityCooldowns, AimState, Alien, AlienWander, BaseSafeZone, DashState, FireCooldown, Health,
    LastHitTime, Player, Position2D, Shield, StatusEffects,
};
use crate::resources::{NextAlienId, SimPaused, SimRng, SimTickCounter, WorldConfig};
use crate::to_bevy_vec2;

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

/// Spawns the Base Safe Zone, Player ship, and initial wave of aliens at `Startup`.
pub fn spawn_initial_world(
    mut commands: Commands,
    config: Res<WorldConfig>,
    mut rng: ResMut<SimRng>,
    mut next_alien_id: ResMut<NextAlienId>,
) {
    let safe_zone = config.safe_zone_rect();
    let safe_center = to_bevy_vec2(safe_zone.center());

    commands.spawn((
        BaseSafeZone,
        Position2D(safe_center),
        Transform::from_xyz(safe_center.x, safe_center.y, -10.0),
    ));

    let spawn_pos = to_bevy_vec2(PLAYER_SPAWN_POSITION);
    commands.spawn((
        Player,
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

    let mut juggernaut_count = 0usize;
    for _ in 0..config.alien_initial_count {
        let alien_type = determine_alien_type(
            juggernaut_count,
            config.alien_max_juggernauts,
            true,
            rng.next_f32(),
        );
        if is_advanced_alien(alien_type) {
            juggernaut_count += 1;
        }
        let pos = pick_valid_alien_spawn(&config, &mut rng);
        spawn_alien_entity(&mut commands, alien_type, pos, &mut next_alien_id, &mut rng);
    }
}

pub(super) fn pick_valid_alien_spawn(config: &WorldConfig, rng: &mut SimRng) -> Vec2 {
    let bounds = config.world_bounds();
    let excluded = [config.safe_zone_rect()];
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
) {
    let stats = alien_stats(alien_type);
    let id = next_id.allocate();
    let orbit_direction = if rng.next_f32() < 0.5 { 1.0 } else { -1.0 };
    let heading = rng.next_f32() * TAU;

    commands.spawn((
        Alien {
            id,
            alien_type,
            behavior: AlienBehavior::Wandering,
            orbit_direction,
            heading,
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
        FireCooldown(rng.next_f32() * 2.0),
        StatusEffects::default(),
        AlienWander {
            heading,
            retarget_timer: 2.0 + rng.next_f32() * 4.0,
        },
    ));
}

/// Synchronizes authoritative `Position2D` coordinates (and alien heading) to Bevy `Transform`.
pub fn sync_position_to_transform_system(
    mut query: Query<(&Position2D, &mut Transform, Option<&Alien>)>,
) {
    for (pos, mut transform, alien) in &mut query {
        transform.translation.x = pos.0.x;
        transform.translation.y = pos.0.y;
        if let Some(alien) = alien {
            transform.rotation = Quat::from_rotation_z(alien.heading);
        }
    }
}
