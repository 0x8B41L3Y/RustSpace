//! Buffered Bevy 0.20.1 messages (`#[derive(Message)]`) for cross-system communication.

use bevy::prelude::*;
use domain::models::{AlienType, LaserAmmoType};

/// Emitted whenever the player fires a primary laser shot.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct PlayerShotMessage {
    pub origin: Vec2,
    pub angle: f32,
    pub ammo_type: LaserAmmoType,
}

/// Emitted whenever an alien is hit by a player projectile.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct AlienHitMessage {
    pub alien_entity: Entity,
    pub alien_id: u64,
    pub position: Vec2,
    pub damage: f32,
    pub shield_damage: f32,
    pub hp_damage: f32,
    pub ammo_type: LaserAmmoType,
}

/// Emitted whenever an alien is destroyed.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct AlienDestroyedMessage {
    pub alien_entity: Entity,
    pub alien_id: u64,
    pub alien_type: AlienType,
    pub position: Vec2,
}

/// Emitted whenever the player takes damage from an enemy.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct PlayerHitMessage {
    pub position: Vec2,
    pub damage: f32,
    pub shield_damage: f32,
    pub hp_damage: f32,
}

/// Emitted whenever the player triggers a Micro-Warp Dash.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct PlayerDashMessage {
    pub start: Vec2,
    pub end: Vec2,
}
