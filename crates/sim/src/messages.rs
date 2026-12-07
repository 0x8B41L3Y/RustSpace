//! Buffered Bevy 0.20.1 messages (`#[derive(Message)]`) for cross-system communication.

use bevy::prelude::*;
use domain::models::{AlienType, AmmoPackKind, LaserAmmoType};

/// Emitted whenever the player fires a primary laser shot.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct PlayerShotMessage {
    pub origin: Vec2,
    pub angle: f32,
    pub ammo_type: LaserAmmoType,
}

/// Emitted whenever an alien is hit by a player projectile or ability.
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

/// Emitted whenever the player's hull reaches 0 and they are respawned at the Base Safe Zone.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct PlayerDestroyedMessage {
    pub position: Vec2,
}

/// Emitted whenever the player triggers a Micro-Warp Dash.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct PlayerDashMessage {
    pub start: Vec2,
    pub end: Vec2,
}

/// Emitted when a homing rocket detonates on impact or lifetime expiry.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct RocketExplodedMessage {
    pub pos: Vec2,
}

/// Emitted when the player activates the EMP shockwave.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct EmpBurstMessage {
    pub pos: Vec2,
    pub radius: f32,
}

/// Emitted when the player fires an instant piercing Railgun beam.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct RailgunFiredMessage {
    pub start: Vec2,
    pub end: Vec2,
}

/// Emitted when a Mortar plasma orb detonates for AoE splash damage.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct MortarExplodedMessage {
    pub pos: Vec2,
    pub radius: f32,
}

/// Emitted for each Arc (`X4`) Chain Lightning jump between aliens.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct ChainLightningMessage {
    pub from: Vec2,
    pub to: Vec2,
}

/// Emitted when SAB (`X5`) drains shield from an alien to the player.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct ShieldDrainMessage {
    pub from: Vec2,
    pub to: Vec2,
    pub amount: f32,
}

/// Emitted when Reactive shields retaliate with a thorns arc against a nearby attacker.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct ThornsArcMessage {
    pub from: Vec2,
    pub to: Vec2,
}

/// Request to purchase an equipment item from the Station Shop catalog (auto-equips if valid).
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct PurchaseItemMessage {
    pub item_id: String,
}

/// Request to purchase a Reactor Core upgrade to permanently expand `max_power_capacity`.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct PurchaseReactorMessage {
    pub reactor_id: String,
}

/// Request to purchase a repeatable Ammo or Homing Rocket supply pack.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PurchaseAmmoPackMessage {
    pub pack: AmmoPackKind,
}

/// Request to equip or unequip an owned item in the Ship Hangar.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct ToggleEquipMessage {
    pub item_id: String,
}

/// Request to upgrade an owned item by +15% using Scrap + Credits (up to Tier 5).
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct UpgradeItemMessage {
    pub item_id: String,
}

/// Developer debug commands triggered from the collapsible Dev Bar or tests.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevCommandMessage {
    AddResources { credits: u32, scrap: u32 },
    RefillAllAmmo,
    FullHeal,
    SpawnJuggernautNearPlayer,
}
