//! Pure Rust domain data models for Spacegame.
//!
//! Coordinate convention: Bevy 2D Cartesian space (`+X` right, `+Y` up,
//! angles counter-clockwise in radians from `+X`, `0.0` facing right).

use serde::{Deserialize, Serialize};

/// 2D vector / point in `f32` precision.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Vec2D {
    pub x: f32,
    pub y: f32,
}

/// Backward-compatible alias for [`Vec2D`].
pub type Vec2d = Vec2D;

/// 2D world position.
pub type Position = Vec2D;

/// 2D velocity vector.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Velocity {
    pub dx: f32,
    pub dy: f32,
}

impl Vec2D {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    #[must_use]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[must_use]
    pub fn length_sq(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    #[must_use]
    pub fn length(self) -> f32 {
        self.length_sq().sqrt()
    }
}

impl Velocity {
    pub const ZERO: Self = Self { dx: 0.0, dy: 0.0 };

    #[must_use]
    pub const fn new(dx: f32, dy: f32) -> Self {
        Self { dx, dy }
    }

    #[must_use]
    pub fn speed(self) -> f32 {
        (self.dx * self.dx + self.dy * self.dy).sqrt()
    }
}

/// Axis-aligned rectangle with bottom-left origin `(x, y)` in Bevy 2D space (`+Y` up).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    #[must_use]
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[must_use]
    pub fn contains(&self, pos: Position) -> bool {
        pos.x >= self.x
            && pos.x <= self.x + self.width
            && pos.y >= self.y
            && pos.y <= self.y + self.height
    }

    #[must_use]
    pub fn center(&self) -> Position {
        Position::new(self.x + self.width * 0.5, self.y + self.height * 0.5)
    }
}

/// Axis-aligned world boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WorldBounds {
    pub min_x: f32,
    pub max_x: f32,
    pub min_y: f32,
    pub max_y: f32,
}

impl WorldBounds {
    #[must_use]
    pub const fn new(min_x: f32, max_x: f32, min_y: f32, max_y: f32) -> Self {
        Self {
            min_x,
            max_x,
            min_y,
            max_y,
        }
    }

    #[must_use]
    pub fn contains(&self, pos: Position) -> bool {
        pos.x >= self.min_x && pos.x <= self.max_x && pos.y >= self.min_y && pos.y <= self.max_y
    }
}

/// Laser ammunition types (X1–X5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum LaserAmmoType {
    /// X1 — Standard red plasma laser (1x damage).
    #[default]
    Plasma,
    /// X2 — Cryo blue laser (2x damage, applies Chill slow).
    Cryo,
    /// X3 — Acid green laser (3x damage, applies Corrode DoT).
    Acid,
    /// X4 — Arc white laser (4x damage, Chain Lightning bounce).
    Arc,
    /// X5 — SAB purple laser (2x damage, drains enemy shield to player).
    Sab,
}

impl LaserAmmoType {
    /// Returns `true` when `self` is the default (`Plasma`) ammo type.
    #[must_use]
    pub const fn is_default(&self) -> bool {
        matches!(self, Self::Plasma)
    }
}

/// Static properties for a [`LaserAmmoType`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaserAmmoStats {
    pub code: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub color: u32,
    pub damage_multiplier: f32,
    pub shield_drain: bool,
}

/// Equipment category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ItemType {
    Laser,
    ShieldGenerator,
    SpeedGenerator,
}

/// Unlockable primary Weapon Emitter identifier (decoupled from Laser hardware).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum WeaponEmitterId {
    #[default]
    Pulse,
    Flak,
    Mortar,
    Railgun,
}

impl WeaponEmitterId {
    /// Returns all 4 weapon emitters in progression order.
    #[must_use]
    pub const fn all() -> [Self; 4] {
        [Self::Pulse, Self::Flak, Self::Mortar, Self::Railgun]
    }
}

/// Static balance definition for a [`WeaponEmitterId`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponEmitterDef {
    pub id: WeaponEmitterId,
    pub name: &'static str,
    pub price: u32,
    pub cooldown_mult: f32,
    pub damage_mult: f32,
    pub range_mult: f32,
    pub extra_range_px: f32,
    pub speed_mult: f32,
    pub bolt_count: usize,
    pub spread_deg: f32,
    pub splash_radius: f32,
    pub recoil_px: f32,
    pub is_piercing_beam: bool,
    pub description: &'static str,
}

/// Unlockable Shield Modulator identifier (decoupled from Shield Generator hardware).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ShieldModulatorId {
    #[default]
    Deflector,
    Reactive,
    Bulwark,
}

impl ShieldModulatorId {
    /// Returns all 3 shield modulators in progression order.
    #[must_use]
    pub const fn all() -> [Self; 3] {
        [Self::Deflector, Self::Reactive, Self::Bulwark]
    }
}

/// Static balance definition for a [`ShieldModulatorId`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShieldModulatorDef {
    pub id: ShieldModulatorId,
    pub name: &'static str,
    pub price: u32,
    pub regen_delay_ms: f32,
    pub shield_damage_ratio: f32,
    pub thorns_ratio: f32,
    pub max_shield_mult: f32,
    pub description: &'static str,
}

/// Per-item pure hardware stat block.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct ItemStats {
    pub damage: Option<f32>,
    pub shield: Option<f32>,
    /// Percentage speed increase (e.g., `0.05` = +5%).
    pub speed_bonus: Option<f32>,
    /// Reactor power draw in MW.
    pub power_draw: f32,
}

/// Shop catalog item definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShopItem {
    pub id: String,
    pub name: String,
    pub item_type: ItemType,
    pub tier: u8,
    pub price: u32,
    pub description: String,
    pub stats: ItemStats,
}

/// Player-owned item in inventory (may be upgraded up to Tier 5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InventoryItem {
    pub id: String,
    pub name: String,
    pub item_type: ItemType,
    pub tier: u8,
    pub price: u32,
    pub description: String,
    pub stats: ItemStats,
    pub equipped: bool,
}

impl From<ShopItem> for InventoryItem {
    fn from(shop: ShopItem) -> Self {
        Self {
            id: shop.id,
            name: shop.name,
            item_type: shop.item_type,
            tier: shop.tier,
            price: shop.price,
            description: shop.description,
            stats: shop.stats,
            equipped: false,
        }
    }
}

/// Aggregated pure hardware stats derived from equipped items + reactor budget.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct CalculatedStats {
    pub total_damage_bonus: f32,
    pub total_shield_bonus: f32,
    pub total_speed_multiplier: f32,
    pub ammo_consumption: u32,
    pub total_power_draw: f32,
    pub max_power_capacity: f32,
}

/// Purchasable Reactor Core upgrade that permanently expands max reactor capacity (MW).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReactorCore {
    pub id: String,
    pub name: String,
    pub tier: u8,
    pub bonus_mw: f32,
    pub price: u32,
    pub description: String,
}

/// Repeatable ammunition / rocket supply pack identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AmmoPackKind {
    #[default]
    Plasma,
    Cryo,
    Acid,
    Arc,
    Sab,
    Rockets,
}

/// Repeatable shop supply pack definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AmmoPack {
    pub kind: AmmoPackKind,
    pub name: &'static str,
    pub amount: u32,
    pub price: u32,
}

/// Alien enemy classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AlienType {
    /// Fast basic enemy (legacy Basic, 3000 HP / 3000 Shield).
    #[default]
    Swarmer,
    /// Mid-tier agile orbiter (legacy Medium, 5000 HP / 5000 Shield).
    Skirmisher,
    /// Boss-tier heavy tank (legacy Advanced, 25000 HP / 20000 Shield).
    Juggernaut,
    /// Long-range kiting marksman.
    Sniper,
    /// Support drone that orbits near injured allies and restores their shields via tether.
    AegisWeaver,
    /// Heavy mothership that periodically deploys fast `Mite` swarm drones.
    HiveCarrier,
    /// Tiny carrier-spawned swarm drone (0 shield, fast chase, excluded from sector respawn cap).
    Mite,
    /// Kiting mine-layer that deploys armed proximity mines in its wake.
    Sapper,
}

/// Static balance stats and kill rewards for an [`AlienType`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlienStats {
    pub hp: f32,
    pub shield: f32,
    pub chase_speed: f32,
    pub preferred_range: f32,
    pub experience_reward: u32,
    pub credits_reward: u32,
    pub scrap_reward: u32,
}

/// World bounds and faction affiliation for unified multi-faction combat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Faction {
    Player,
    Enemy,
    #[default]
    Neutral,
}

impl Faction {
    /// Returns `true` when `self` and `other` are actively hostile (`Player` <-> `Enemy`).
    /// `Neutral` is never hostile to any faction.
    #[must_use]
    pub const fn is_hostile_to(self, other: Faction) -> bool {
        matches!(
            (self, other),
            (Faction::Player, Faction::Enemy) | (Faction::Enemy, Faction::Player)
        )
    }

    /// Returns `true` when `self` and `other` belong to the same non-neutral faction.
    #[must_use]
    pub const fn is_allied_with(self, other: Faction) -> bool {
        !matches!(self, Faction::Neutral)
            && matches!(
                (self, other),
                (Faction::Player, Faction::Player) | (Faction::Enemy, Faction::Enemy)
            )
    }
}

/// Alien AI high-level state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AlienBehavior {
    Chasing,
    #[default]
    Wandering,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faction_hostility_and_alliance_rules() {
        assert!(Faction::Player.is_hostile_to(Faction::Enemy));
        assert!(Faction::Enemy.is_hostile_to(Faction::Player));
        assert!(!Faction::Player.is_hostile_to(Faction::Player));
        assert!(!Faction::Enemy.is_hostile_to(Faction::Enemy));
        assert!(!Faction::Neutral.is_hostile_to(Faction::Player));
        assert!(!Faction::Neutral.is_hostile_to(Faction::Enemy));
        assert!(!Faction::Neutral.is_hostile_to(Faction::Neutral));
        assert!(!Faction::Player.is_hostile_to(Faction::Neutral));
        assert!(!Faction::Enemy.is_hostile_to(Faction::Neutral));

        assert!(Faction::Player.is_allied_with(Faction::Player));
        assert!(Faction::Enemy.is_allied_with(Faction::Enemy));
        assert!(!Faction::Player.is_allied_with(Faction::Enemy));
        assert!(!Faction::Enemy.is_allied_with(Faction::Player));
        assert!(!Faction::Neutral.is_allied_with(Faction::Neutral));
        assert!(!Faction::Neutral.is_allied_with(Faction::Player));
        assert!(!Faction::Player.is_allied_with(Faction::Neutral));
    }
}
