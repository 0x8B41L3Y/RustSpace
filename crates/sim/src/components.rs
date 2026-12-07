//! Reflected ECS components for the headless Spacegame simulation.

use bevy::prelude::*;
use domain::models::{AlienBehavior, AlienType, LaserAmmoType};
use domain::status_effects::ActiveStatusEffect;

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
    /// Facing angle in radians (`0.0` = `+X`), synced to `Transform::rotation`.
    pub heading: f32,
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

/// Player secondary ability cooldowns (homing rocket salvo & EMP shockwave).
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct AbilityCooldowns {
    pub rocket_remaining: f32,
    pub emp_remaining: f32,
}

/// Remaining primary weapon fire cooldown in seconds.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct FireCooldown(pub f32);

/// Active laser or mortar projectile traveling through world space.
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
    /// When `true`, detonates on impact or max range for AoE splash damage (`Mortar`).
    pub is_mortar: bool,
    pub splash_radius: f32,
}

/// Active homing rocket projectile launched by the player.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct HomingRocket {
    pub angle: f32,
    pub speed: f32,
    pub turn_rate: f32,
    pub damage: f32,
    pub remaining_lifetime: f32,
    pub impact_radius: f32,
}

/// Elemental status effects attached to an alien entity.
#[derive(Component, Debug, Default, Clone, PartialEq, Reflect)]
#[reflect(Component)]
pub struct StatusEffects {
    #[reflect(ignore)]
    pub active: Vec<ActiveStatusEffect>,
    /// Accumulator (seconds) for periodic 1.0s Acid corrosion ticks.
    pub corrosion_tick_timer: f32,
}

/// Active charge/telegraph state on a `Sniper` alien before firing its high-damage shot.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct SniperTelegraph {
    pub target_pos: Vec2,
    pub timer: f32,
}

/// Simple wandering state for idle aliens.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct AlienWander {
    pub heading: f32,
    pub retarget_timer: f32,
}
