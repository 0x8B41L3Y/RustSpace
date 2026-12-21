//! Shop catalogs, reactor cores, ammo packs, weapon emitters, and shield modulators.

use crate::models::{
    AmmoPack, AmmoPackKind, ItemStats, ItemType, ReactorCore, ShieldModulatorDef,
    ShieldModulatorId, ShopItem, WeaponEmitterDef, WeaponEmitterId,
};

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
}
