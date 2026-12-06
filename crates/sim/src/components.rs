//! Reflected ECS components for the headless Spacegame simulation.

use bevy::prelude::*;
use domain::models::{AlienBehavior, AlienType, LaserAmmoType};

/// Marker component for the player ship entity.
#[derive(Component, Debug, Default, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct Player;

/// Alien enemy identity and AI state.
#[derive(Component, Debug, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct Alien {
    pub id: u64,
    #[reflect(ignore)]
    pub alien_type: AlienType,
    #[reflect(ignore)]
    pub behavior: AlienBehavior,
    /// Strafe orbit direction (`+1.0` CCW, `-1.0` CW) for Skirmisher & Sniper.
    pub orbit_direction: f32,
}

/// Marker component for the Base Safe Zone entity.
#[derive(Component, Debug, Default, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct BaseSafeZone;

/// Authoritative 2D world position in Bevy Cartesian space (`+X` right, `+Y` up).
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct Position2D(pub Vec2);

/// Player aiming state (360° angle + hemisphere flip).
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct AimState {
    pub angle: f32,
    pub facing_left: bool,
    pub target_world: Vec2,
}

/// Entity hull hitpoints.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct Health {
    pub current: f32,
    pub max: f32,
}

/// Entity shield pool.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct Shield {
    pub current: f32,
    pub max: f32,
}

/// Simulation timestamp (seconds) of the last damage taken.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct LastHitTime(pub f64);

/// Micro-Warp Dash cooldown and active travel state.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct DashState {
    /// Elapsed simulation time (seconds) when the last dash started.
    pub last_dash_time: f64,
    /// Remaining active dash travel duration (seconds). `> 0.0` means currently dashing & invulnerable.
    pub active_timer: f32,
    pub start: Vec2,
    pub end: Vec2,
}

impl Default for DashState {
    fn default() -> Self {
        Self {
            // Ready immediately at t = 0.0.
            last_dash_time: -100.0,
            active_timer: 0.0,
            start: Vec2::ZERO,
            end: Vec2::ZERO,
        }
    }
}

impl DashState {
    #[must_use]
    pub fn is_dashing(&self) -> bool {
        self.active_timer > 0.0
    }
}

/// Remaining weapon fire cooldown in seconds.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct FireCooldown(pub f32);

/// Active laser projectile traveling through world space.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct LaserProjectile {
    pub owner_is_player: bool,
    #[reflect(ignore)]
    pub ammo_type: LaserAmmoType,
    pub angle: f32,
    pub speed: f32,
    pub traveled: f32,
    pub max_range: f32,
    pub damage: f32,
}

/// Simple wandering state for idle aliens.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct AlienWander {
    pub heading: f32,
    pub retarget_timer: f32,
}
