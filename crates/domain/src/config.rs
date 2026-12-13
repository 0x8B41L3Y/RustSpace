//! Central game balance configuration and item catalog.
//!
//! Ported from `./legacy/gametests-main/src/game/config/game-config.ts`
//! and extended with reactor power draw, archetypes, status effects, and upgrades.

use crate::models::{
    AlienStats, AlienType, AmmoPack, AmmoPackKind, ItemStats, ItemType, LaserAmmoStats,
    LaserAmmoType, Position, ReactorCore, Rect, ShieldModulatorDef, ShieldModulatorId, ShopItem,
    WeaponEmitterDef, WeaponEmitterId, WorldBounds,
};

// ---------------------------------------------------------------------------
// World & Base Safe Zone
// ---------------------------------------------------------------------------

pub const WORLD_WIDTH: f32 = 8000.0;
pub const WORLD_HEIGHT: f32 = 4000.0;

pub const WORLD_BOUNDS: WorldBounds = WorldBounds::new(0.0, WORLD_WIDTH, 0.0, WORLD_HEIGHT);

pub const BASE_WIDTH: f32 = 800.0;
pub const BASE_HEIGHT: f32 = 600.0;
pub const BASE_MARGIN_RIGHT: f32 = 100.0;
pub const BASE_MARGIN_BOTTOM: f32 = 100.0;

/// Base safe zone in the bottom-right corner of the world (Bevy 2D `+Y` up).
pub const BASE_SAFE_ZONE: Rect = Rect::new(
    WORLD_WIDTH - BASE_MARGIN_RIGHT - BASE_WIDTH,
    BASE_MARGIN_BOTTOM,
    BASE_WIDTH,
    BASE_HEIGHT,
);

/// Default player spawn at the center of the base safe zone.
pub const PLAYER_SPAWN_POSITION: Position = Position::new(
    WORLD_WIDTH - BASE_MARGIN_RIGHT - BASE_WIDTH * 0.5,
    BASE_MARGIN_BOTTOM + BASE_HEIGHT * 0.5,
);

// ---------------------------------------------------------------------------
// Player & Reactor
// ---------------------------------------------------------------------------

pub const PLAYER_MAX_HP: f32 = 10_000.0;
pub const PLAYER_MAX_SHIELD: f32 = 6_000.0;
pub const PLAYER_BASE_MOVEMENT_SPEED: f32 = 5.0;
pub const PLAYER_ROTATION_THRESHOLD: f32 = 50.0;
pub const PLAYER_BASE_REACTOR_POWER_MW: f32 = 100.0;

pub const AUTO_REPAIR_DELAY_MS: f32 = 5_000.0;
pub const AUTO_REPAIR_MIN_DELAY_MS: f32 = 1_500.0;
pub const AUTO_REPAIR_HP_REGEN_RATE: f32 = 100.0;
pub const AUTO_REPAIR_SHIELD_REGEN_RATE: f32 = 0.02;

pub const KILL_REWARD_HP_GAIN: f32 = 2_000.0;
pub const KILL_REWARD_SHIELD_GAIN: f32 = 20.0;

pub const MICRO_WARP_DASH_DISTANCE: f32 = 300.0;
pub const MICRO_WARP_DASH_DURATION_MS: f32 = 120.0;
pub const MICRO_WARP_DASH_COOLDOWN_MS: f32 = 3_000.0;

pub const PLAYER_HIT_RADIUS: f32 = 28.0;
pub const ALIEN_HIT_RADIUS: f32 = 30.0;
pub const LASER_HIT_RADIUS: f32 = 8.0;

// ---------------------------------------------------------------------------
// Combat & Projectiles
// ---------------------------------------------------------------------------

pub const SHOOTING_RANGE: f32 = 500.0;
pub const LASER_SPEED: f32 = 1_000.0;
pub const BASE_PLAYER_DAMAGE: f32 = 1_000.0;
pub const ALIEN_BASE_DAMAGE: f32 = 2_000.0;
pub const SHIELD_DAMAGE_RATIO: f32 = 0.6;
pub const PLAYER_SHOOT_DELAY_MS: f32 = 500.0;
pub const ALIEN_SHOOT_DELAY_MS: f32 = 5_000.0;

pub const ROCKET_DEFAULT_COUNT: u32 = 20;
pub const ROCKET_MAX_CAPACITY: u32 = 50;
pub const ROCKET_DAMAGE: f32 = 2_500.0;
pub const ROCKET_SPEED: f32 = 600.0;
pub const ROCKET_TURN_RATE_RAD_PER_SEC: f32 = 4.0;
pub const ROCKET_COOLDOWN_MS: f32 = 4_000.0;
pub const ROCKET_LIFETIME_SECS: f32 = 2.5;
pub const ROCKET_HIT_RADIUS: f32 = 40.0;

pub const EMP_RADIUS: f32 = 450.0;
pub const EMP_SHIELD_STRIP_RATIO: f32 = 0.35;
pub const EMP_COOLDOWN_MS: f32 = 8_000.0;

// ---------------------------------------------------------------------------
// Status Effects
// ---------------------------------------------------------------------------

pub const CHILL_DURATION_MS: f32 = 4_000.0;
pub const CHILL_SLOW_FACTOR: f32 = 0.45;

pub const CORRODE_DURATION_MS: f32 = 4_000.0;
pub const CORRODE_DPS: f32 = 400.0;

pub const CHAIN_LIGHTNING_MAX_JUMPS: usize = 2;
pub const CHAIN_LIGHTNING_RADIUS: f32 = 300.0;
pub const CHAIN_LIGHTNING_DAMAGE_FALLOFF: f32 = 0.5;

// ---------------------------------------------------------------------------
// Equipment & Economy
// ---------------------------------------------------------------------------

pub const MAX_LASER_SLOTS: usize = 4;
pub const MAX_GENERATOR_SLOTS: usize = 5;
pub const SHIELD_MODULATOR_COMBAT_LOCK_SECS: f32 = 5.0;

pub const SELL_BACK_RATE: f32 = 0.5;
pub const MAX_UPGRADE_TIER: u8 = 5;
pub const UPGRADE_STAT_MULTIPLIER: f32 = 1.15;
pub const UPGRADE_BASE_SCRAP_COST: u32 = 25;
pub const UPGRADE_BASE_CREDIT_COST: u32 = 5_000;
pub const THORNS_RETALIATION_RANGE: f32 = 600.0;

// ---------------------------------------------------------------------------
// Aliens & Spawning
// ---------------------------------------------------------------------------

pub const ALIEN_INITIAL_COUNT: usize = 20;
pub const ALIEN_MAX_JUGGERNAUT_COUNT: usize = 2;
pub const ALIEN_RESPAWN_DELAY_MS: f32 = 5_000.0;
pub const ALIEN_DETECTION_RANGE: f32 = 800.0;
pub const ALIEN_BASE_CHASE_SPEED: f32 = 3.0;

// ---------------------------------------------------------------------------
// Ammo Defaults & Stats
// ---------------------------------------------------------------------------

/// Default starting ammo quantity for each [`LaserAmmoType`].
#[must_use]
pub const fn default_ammo_quantity(ammo: LaserAmmoType) -> u32 {
    match ammo {
        LaserAmmoType::Plasma => 1_000,
        LaserAmmoType::Cryo => 50,
        LaserAmmoType::Acid => 25,
        LaserAmmoType::Arc => 10,
        LaserAmmoType::Sab => 1_000,
    }
}

/// Maximum ammo capacity for each [`LaserAmmoType`].
#[must_use]
pub const fn default_ammo_capacity(ammo: LaserAmmoType) -> u32 {
    match ammo {
        LaserAmmoType::Plasma => 2_000,
        LaserAmmoType::Cryo => 200,
        LaserAmmoType::Acid => 100,
        LaserAmmoType::Arc => 50,
        LaserAmmoType::Sab => 1_500,
    }
}

/// Static stats for each [`LaserAmmoType`].
#[must_use]
pub const fn laser_ammo_stats(ammo: LaserAmmoType) -> LaserAmmoStats {
    match ammo {
        LaserAmmoType::Plasma => LaserAmmoStats {
            code: "X1",
            name: "Plasma",
            description: "Standard plasma laser (1x damage)",
            color: 0xff0000,
            damage_multiplier: 1.0,
            shield_drain: false,
        },
        LaserAmmoType::Cryo => LaserAmmoStats {
            code: "X2",
            name: "Cryo",
            description: "Cryogenic laser (2x damage, applies Chill slow)",
            color: 0x0088ff,
            damage_multiplier: 2.0,
            shield_drain: false,
        },
        LaserAmmoType::Acid => LaserAmmoStats {
            code: "X3",
            name: "Acid",
            description: "Corrosive laser (3x damage, applies Acid DoT)",
            color: 0x00ff00,
            damage_multiplier: 3.0,
            shield_drain: false,
        },
        LaserAmmoType::Arc => LaserAmmoStats {
            code: "X4",
            name: "Arc",
            description: "High-voltage arc laser (4x damage, chains to nearby foes)",
            color: 0xffffff,
            damage_multiplier: 4.0,
            shield_drain: false,
        },
        LaserAmmoType::Sab => LaserAmmoStats {
            code: "X5",
            name: "SAB",
            description: "Shield absorption beam (2x drain, restores player shields)",
            color: 0x9900ff,
            damage_multiplier: 2.0,
            shield_drain: true,
        },
    }
}

/// Static stats and rewards for each [`AlienType`].
#[must_use]
pub const fn alien_stats(alien_type: AlienType) -> AlienStats {
    match alien_type {
        AlienType::Swarmer => AlienStats {
            hp: 3_000.0,
            shield: 3_000.0,
            chase_speed: 3.6,
            preferred_range: 140.0,
            experience_reward: 750,
            credits_reward: 1_500,
            scrap_reward: 10,
        },
        AlienType::Skirmisher => AlienStats {
            hp: 5_000.0,
            shield: 5_000.0,
            chase_speed: 3.0,
            preferred_range: 320.0,
            experience_reward: 1_250,
            credits_reward: 2_500,
            scrap_reward: 20,
        },
        AlienType::Juggernaut => AlienStats {
            hp: 25_000.0,
            shield: 20_000.0,
            chase_speed: 1.8,
            preferred_range: 240.0,
            experience_reward: 10_000,
            credits_reward: 50_000,
            scrap_reward: 100,
        },
        AlienType::Sniper => AlienStats {
            hp: 4_000.0,
            shield: 4_000.0,
            chase_speed: 2.6,
            preferred_range: 460.0,
            experience_reward: 1_500,
            credits_reward: 3_500,
            scrap_reward: 25,
        },
        AlienType::AegisWeaver => AlienStats {
            hp: 4_500.0,
            shield: 9_000.0,
            chase_speed: 2.8,
            preferred_range: 280.0,
            experience_reward: 2_000,
            credits_reward: 4_500,
            scrap_reward: 35,
        },
        AlienType::HiveCarrier => AlienStats {
            hp: 18_000.0,
            shield: 16_000.0,
            chase_speed: 1.5,
            preferred_range: 420.0,
            experience_reward: 8_000,
            credits_reward: 35_000,
            scrap_reward: 80,
        },
        AlienType::Mite => AlienStats {
            hp: 800.0,
            shield: 0.0,
            chase_speed: 4.6,
            preferred_range: 80.0,
            experience_reward: 150,
            credits_reward: 250,
            scrap_reward: 2,
        },
        AlienType::Sapper => AlienStats {
            hp: 4_500.0,
            shield: 4_500.0,
            chase_speed: 3.1,
            preferred_range: 360.0,
            experience_reward: 1_400,
            credits_reward: 3_000,
            scrap_reward: 24,
        },
    }
}

/// Uppercase HUD/nameplate display label for an [`AlienType`].
#[must_use]
pub const fn alien_display_name(alien_type: AlienType) -> &'static str {
    match alien_type {
        AlienType::Swarmer => "SWARMER",
        AlienType::Skirmisher => "SKIRMISHER",
        AlienType::Sniper => "SNIPER",
        AlienType::Juggernaut => "JUGGERNAUT",
        AlienType::AegisWeaver => "AEGIS WEAVER",
        AlienType::HiveCarrier => "HIVE CARRIER",
        AlienType::Mite => "MITE",
        AlienType::Sapper => "SAPPER",
    }
}

/// Collision hit radius in world pixels for an [`AlienType`].
#[must_use]
pub const fn alien_hit_radius(alien_type: AlienType) -> f32 {
    match alien_type {
        AlienType::Mite => 14.0,
        AlienType::Juggernaut | AlienType::HiveCarrier => 44.0,
        AlienType::Swarmer
        | AlienType::Skirmisher
        | AlienType::Sniper
        | AlienType::AegisWeaver
        | AlienType::Sapper => ALIEN_HIT_RADIUS,
    }
}

/// Returns `true` for high-priority elite or boss-class enemies (used for threat coloring).
#[must_use]
pub const fn is_sector_boss_or_elite(alien_type: AlienType) -> bool {
    matches!(
        alien_type,
        AlienType::Sniper | AlienType::AegisWeaver | AlienType::HiveCarrier | AlienType::Juggernaut
    )
}

// ---------------------------------------------------------------------------
// Unlockable Weapon Emitters & Shield Modulators
// ---------------------------------------------------------------------------

/// Static balance definition for each [`WeaponEmitterId`].
#[must_use]
pub const fn weapon_emitter_def(emitter: WeaponEmitterId) -> WeaponEmitterDef {
    match emitter {
        WeaponEmitterId::Pulse => WeaponEmitterDef {
            id: WeaponEmitterId::Pulse,
            name: "Pulse",
            price: 0,
            cooldown_mult: 1.0,
            damage_mult: 1.0,
            range_mult: 1.0,
            extra_range_px: 0.0,
            speed_mult: 1.0,
            bolt_count: 1,
            spread_deg: 0.0,
            splash_radius: 0.0,
            recoil_px: 0.0,
            is_piercing_beam: false,
            description: "Reliable baseline bolt (1.0x CD, 1.0x DMG, 1.0x RNG)",
        },
        WeaponEmitterId::Flak => WeaponEmitterDef {
            id: WeaponEmitterId::Flak,
            name: "Flak",
            price: 20_000,
            cooldown_mult: 1.0,
            damage_mult: 0.45,
            range_mult: 0.65,
            extra_range_px: 0.0,
            speed_mult: 1.0,
            bolt_count: 5,
            spread_deg: 25.0,
            splash_radius: 0.0,
            recoil_px: 0.0,
            is_piercing_beam: false,
            description: "Close-range 5-bolt spread cone (1.0x CD, 0.45x/bolt, 0.65x RNG)",
        },
        WeaponEmitterId::Mortar => WeaponEmitterDef {
            id: WeaponEmitterId::Mortar,
            name: "Mortar",
            price: 60_000,
            cooldown_mult: 1.25,
            damage_mult: 1.0,
            range_mult: 1.0,
            extra_range_px: 0.0,
            speed_mult: 0.75,
            bolt_count: 1,
            spread_deg: 0.0,
            splash_radius: 120.0,
            recoil_px: 0.0,
            is_piercing_beam: false,
            description: "Explosive plasma orb with 120px AoE splash (1.25x CD, 0.75x SPD)",
        },
        WeaponEmitterId::Railgun => WeaponEmitterDef {
            id: WeaponEmitterId::Railgun,
            name: "Railgun",
            price: 150_000,
            cooldown_mult: 1.45,
            damage_mult: 1.5,
            range_mult: 1.0,
            extra_range_px: 80.0,
            speed_mult: 1.0,
            bolt_count: 1,
            spread_deg: 0.0,
            splash_radius: 0.0,
            recoil_px: 12.0,
            is_piercing_beam: true,
            description: "Instant piercing beam (+80px RNG, 1.5x DMG, 1.45x CD, 12px recoil)",
        },
    }
}

/// Returns all 4 unlockable Weapon Emitters in progression order.
#[must_use]
pub const fn weapon_emitter_catalog() -> [WeaponEmitterDef; 4] {
    [
        weapon_emitter_def(WeaponEmitterId::Pulse),
        weapon_emitter_def(WeaponEmitterId::Flak),
        weapon_emitter_def(WeaponEmitterId::Mortar),
        weapon_emitter_def(WeaponEmitterId::Railgun),
    ]
}

/// Static balance definition for each [`ShieldModulatorId`].
#[must_use]
pub const fn shield_modulator_def(modulator: ShieldModulatorId) -> ShieldModulatorDef {
    match modulator {
        ShieldModulatorId::Deflector => ShieldModulatorDef {
            id: ShieldModulatorId::Deflector,
            name: "Deflector",
            price: 0,
            regen_delay_ms: 2_000.0,
            shield_damage_ratio: 0.60,
            thorns_ratio: 0.0,
            max_shield_mult: 1.0,
            description: "Fast recovery: 2.0s regen delay, 60% shield absorption",
        },
        ShieldModulatorId::Reactive => ShieldModulatorDef {
            id: ShieldModulatorId::Reactive,
            name: "Reactive",
            price: 35_000,
            regen_delay_ms: 5_000.0,
            shield_damage_ratio: 0.60,
            thorns_ratio: 0.25,
            max_shield_mult: 1.0,
            description: "Counter-attack: 25% electric thorns arc within 600px, 5.0s regen delay",
        },
        ShieldModulatorId::Bulwark => ShieldModulatorDef {
            id: ShieldModulatorId::Bulwark,
            name: "Bulwark",
            price: 100_000,
            regen_delay_ms: 8_000.0,
            shield_damage_ratio: 0.80,
            thorns_ratio: 0.0,
            max_shield_mult: 1.30,
            description: "Fortress tank: +30% Max Shield, 80% absorption, 8.0s regen delay",
        },
    }
}

/// Returns all 3 unlockable Shield Modulators in progression order.
#[must_use]
pub const fn shield_modulator_catalog() -> [ShieldModulatorDef; 3] {
    [
        shield_modulator_def(ShieldModulatorId::Deflector),
        shield_modulator_def(ShieldModulatorId::Reactive),
        shield_modulator_def(ShieldModulatorId::Bulwark),
    ]
}

// ---------------------------------------------------------------------------
// Compact Shop Item Catalog (12 unique items: 4 Lasers, 4 Shields, 4 Engines)
// ---------------------------------------------------------------------------

/// Builds the complete compact catalog of all 12 unique equipment items.
#[must_use]
pub fn item_catalog() -> Vec<ShopItem> {
    vec![
        // --- LASERS (4 pure Damage + MW tiers) ---
        ShopItem {
            id: "las_1".to_string(),
            name: "Light Laser".to_string(),
            item_type: ItemType::Laser,
            tier: 1,
            price: 10_000,
            description: "Compact early-game laser hardpoint".to_string(),
            stats: ItemStats {
                damage: Some(180.0),
                power_draw: 14.0,
                ..ItemStats::default()
            },
        },
        ShopItem {
            id: "las_2".to_string(),
            name: "Medium Laser".to_string(),
            item_type: ItemType::Laser,
            tier: 1,
            price: 45_000,
            description: "Balanced military-grade laser cannon".to_string(),
            stats: ItemStats {
                damage: Some(350.0),
                power_draw: 22.0,
                ..ItemStats::default()
            },
        },
        ShopItem {
            id: "las_3".to_string(),
            name: "Heavy Laser".to_string(),
            item_type: ItemType::Laser,
            tier: 1,
            price: 160_000,
            description: "High-output cruiser laser battery".to_string(),
            stats: ItemStats {
                damage: Some(600.0),
                power_draw: 32.0,
                ..ItemStats::default()
            },
        },
        ShopItem {
            id: "las_4".to_string(),
            name: "Capital Laser".to_string(),
            item_type: ItemType::Laser,
            tier: 1,
            price: 500_000,
            description: "Endgame dreadnought-class heavy laser array".to_string(),
            stats: ItemStats {
                damage: Some(1_000.0),
                power_draw: 46.0,
                ..ItemStats::default()
            },
        },
        // --- SHIELD GENERATORS (4 pure Capacity + MW tiers) ---
        ShopItem {
            id: "shd_1".to_string(),
            name: "Light Shield Generator".to_string(),
            item_type: ItemType::ShieldGenerator,
            tier: 1,
            price: 12_000,
            description: "Entry-level barrier capacitor".to_string(),
            stats: ItemStats {
                shield: Some(8_000.0),
                power_draw: 12.0,
                ..ItemStats::default()
            },
        },
        ShopItem {
            id: "shd_2".to_string(),
            name: "Medium Shield Generator".to_string(),
            item_type: ItemType::ShieldGenerator,
            tier: 1,
            price: 55_000,
            description: "Reinforced mid-tier shield generator".to_string(),
            stats: ItemStats {
                shield: Some(16_000.0),
                power_draw: 20.0,
                ..ItemStats::default()
            },
        },
        ShopItem {
            id: "shd_3".to_string(),
            name: "Heavy Shield Generator".to_string(),
            item_type: ItemType::ShieldGenerator,
            tier: 1,
            price: 180_000,
            description: "High-capacity cruiser barrier core".to_string(),
            stats: ItemStats {
                shield: Some(28_000.0),
                power_draw: 30.0,
                ..ItemStats::default()
            },
        },
        ShopItem {
            id: "shd_4".to_string(),
            name: "Aegis Shield Generator".to_string(),
            item_type: ItemType::ShieldGenerator,
            tier: 1,
            price: 550_000,
            description: "Capital-grade fortress shield emitter".to_string(),
            stats: ItemStats {
                shield: Some(45_000.0),
                power_draw: 44.0,
                ..ItemStats::default()
            },
        },
        // --- ENGINES / SPEED GENERATORS (4 pure Speed + MW tiers) ---
        ShopItem {
            id: "spd_1".to_string(),
            name: "Light Thruster".to_string(),
            item_type: ItemType::SpeedGenerator,
            tier: 1,
            price: 10_000,
            description: "Lightweight ion thruster (+5% speed)".to_string(),
            stats: ItemStats {
                speed_bonus: Some(0.05),
                power_draw: 10.0,
                ..ItemStats::default()
            },
        },
        ShopItem {
            id: "spd_2".to_string(),
            name: "Afterburner".to_string(),
            item_type: ItemType::SpeedGenerator,
            tier: 1,
            price: 40_000,
            description: "High-thrust plasma afterburner (+8% speed)".to_string(),
            stats: ItemStats {
                speed_bonus: Some(0.08),
                power_draw: 16.0,
                ..ItemStats::default()
            },
        },
        ShopItem {
            id: "spd_3".to_string(),
            name: "Vector Drive".to_string(),
            item_type: ItemType::SpeedGenerator,
            tier: 1,
            price: 140_000,
            description: "Precision vectored propulsion drive (+12% speed)".to_string(),
            stats: ItemStats {
                speed_bonus: Some(0.12),
                power_draw: 24.0,
                ..ItemStats::default()
            },
        },
        ShopItem {
            id: "spd_4".to_string(),
            name: "Warp Thruster".to_string(),
            item_type: ItemType::SpeedGenerator,
            tier: 1,
            price: 420_000,
            description: "Subspace micro-warp propulsion unit (+16% speed)".to_string(),
            stats: ItemStats {
                speed_bonus: Some(0.16),
                power_draw: 34.0,
                ..ItemStats::default()
            },
        },
    ]
}

/// Purchasable Reactor Core upgrades expanding `max_power_capacity` above base `100 MW`.
#[must_use]
pub fn reactor_core_catalog() -> Vec<ReactorCore> {
    vec![
        ReactorCore {
            id: "reactor_1".to_string(),
            name: "Reactor Core Mk-I".to_string(),
            tier: 1,
            bonus_mw: 25.0,
            price: 25_000,
            description: "Auxiliary fusion bus expanding reactor grid by +25 MW".to_string(),
        },
        ReactorCore {
            id: "reactor_2".to_string(),
            name: "Reactor Core Mk-II".to_string(),
            tier: 2,
            bonus_mw: 50.0,
            price: 75_000,
            description: "Dual-chamber plasma core expanding reactor grid by +50 MW".to_string(),
        },
        ReactorCore {
            id: "reactor_3".to_string(),
            name: "Reactor Core Mk-III".to_string(),
            tier: 3,
            bonus_mw: 100.0,
            price: 200_000,
            description: "Antimatter singularity core expanding reactor grid by +100 MW"
                .to_string(),
        },
    ]
}

/// Repeatable ammunition & rocket supply packs available in the Station Shop.
#[must_use]
pub const fn ammo_pack_catalog() -> [AmmoPack; 6] {
    [
        AmmoPack {
            kind: AmmoPackKind::Plasma,
            name: "Plasma X1 Pack",
            amount: 500,
            price: 1_000,
        },
        AmmoPack {
            kind: AmmoPackKind::Cryo,
            name: "Cryo X2 Pack",
            amount: 100,
            price: 2_500,
        },
        AmmoPack {
            kind: AmmoPackKind::Acid,
            name: "Acid X3 Pack",
            amount: 50,
            price: 4_000,
        },
        AmmoPack {
            kind: AmmoPackKind::Arc,
            name: "Arc X4 Pack",
            amount: 25,
            price: 6_000,
        },
        AmmoPack {
            kind: AmmoPackKind::Sab,
            name: "SAB X5 Pack",
            amount: 200,
            price: 3_500,
        },
        AmmoPack {
            kind: AmmoPackKind::Rockets,
            name: "Homing Rockets Pack",
            amount: 25,
            price: 3_000,
        },
    ]
}

/// Returns the [`AmmoPack`] definition for `kind`.
#[must_use]
pub const fn ammo_pack_for(kind: AmmoPackKind) -> AmmoPack {
    let packs = ammo_pack_catalog();
    match kind {
        AmmoPackKind::Plasma => packs[0],
        AmmoPackKind::Cryo => packs[1],
        AmmoPackKind::Acid => packs[2],
        AmmoPackKind::Arc => packs[3],
        AmmoPackKind::Sab => packs[4],
        AmmoPackKind::Rockets => packs[5],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_contains_all_12_items_with_unique_ids() {
        let catalog = item_catalog();
        assert_eq!(catalog.len(), 12);
        let mut ids: Vec<&str> = catalog.iter().map(|i| i.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 12);

        let emitters = weapon_emitter_catalog();
        assert_eq!(emitters.len(), 4);
        assert_eq!(emitters[0].price, 0);
        let modulators = shield_modulator_catalog();
        assert_eq!(modulators.len(), 3);
        assert_eq!(modulators[0].price, 0);
    }

    #[test]
    fn sab_ammo_has_shield_drain_enabled() {
        assert!(laser_ammo_stats(LaserAmmoType::Sab).shield_drain);
        assert!(!laser_ammo_stats(LaserAmmoType::Plasma).shield_drain);
        assert_eq!(laser_ammo_stats(LaserAmmoType::Arc).damage_multiplier, 4.0);
    }

    #[test]
    fn player_spawn_is_inside_base_safe_zone() {
        assert!(BASE_SAFE_ZONE.contains(PLAYER_SPAWN_POSITION));
        assert!(WORLD_BOUNDS.contains(PLAYER_SPAWN_POSITION));
    }

    #[test]
    fn new_alien_types_have_expected_radii_names_and_elite_flags() {
        assert_eq!(alien_display_name(AlienType::AegisWeaver), "AEGIS WEAVER");
        assert_eq!(alien_display_name(AlienType::HiveCarrier), "HIVE CARRIER");
        assert_eq!(alien_display_name(AlienType::Mite), "MITE");
        assert_eq!(alien_display_name(AlienType::Sapper), "SAPPER");

        assert!(alien_hit_radius(AlienType::Mite) < alien_hit_radius(AlienType::Swarmer));
        assert!(alien_hit_radius(AlienType::HiveCarrier) > alien_hit_radius(AlienType::Swarmer));
        assert_eq!(alien_stats(AlienType::Mite).shield, 0.0);

        assert!(is_sector_boss_or_elite(AlienType::AegisWeaver));
        assert!(is_sector_boss_or_elite(AlienType::HiveCarrier));
        assert!(is_sector_boss_or_elite(AlienType::Sniper));
        assert!(is_sector_boss_or_elite(AlienType::Juggernaut));
        assert!(!is_sector_boss_or_elite(AlienType::Sapper));
        assert!(!is_sector_boss_or_elite(AlienType::Mite));
    }
}
