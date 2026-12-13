//! Pure playable Ship Hull catalog and Permanent Ship System Upgrades.

use serde::{Deserialize, Serialize};

use crate::config::default_ammo_capacity;
use crate::economy::UpgradeCost;
use crate::models::LaserAmmoType;

/// Maximum tier for each permanent Ship System Upgrade (`0..=4`).
pub const MAX_SHIP_UPGRADE_TIER: u8 = 4;

/// One-time Credits cost for the Auto-Rocket CPU tech module.
pub const AUTO_ROCKET_CPU_CREDITS_COST: u32 = 25_000;
/// One-time Scrap cost for the Auto-Rocket CPU tech module.
pub const AUTO_ROCKET_CPU_SCRAP_COST: u32 = 30;
/// Display name for the Auto-Rocket CPU tech module.
pub const AUTO_ROCKET_CPU_NAME: &str = "Auto-Rocket CPU";
/// Shop/Hangar effect description for the Auto-Rocket CPU tech module.
pub const AUTO_ROCKET_CPU_DESCRIPTION: &str =
    "Automatically fires Homing Rocket salvos while firing primary lasers. Toggleable ON/OFF.";

/// Returns the Credits + Scrap cost to unlock the Auto-Rocket CPU tech module.
#[must_use]
pub const fn auto_rocket_cpu_cost() -> UpgradeCost {
    UpgradeCost {
        credits: AUTO_ROCKET_CPU_CREDITS_COST,
        scrap: AUTO_ROCKET_CPU_SCRAP_COST,
    }
}

/// Playable ship hull identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ShipHullId {
    #[default]
    DartMk1,
    Valkyrie,
    Bastion,
    AegisTitan,
}

impl ShipHullId {
    /// Returns all 4 hulls in progression order.
    #[must_use]
    pub const fn all() -> [Self; 4] {
        [
            Self::DartMk1,
            Self::Valkyrie,
            Self::Bastion,
            Self::AegisTitan,
        ]
    }

    /// Returns the static [`ShipHullDef`] for this hull.
    #[must_use]
    pub const fn def(self) -> ShipHullDef {
        ship_hull_def(self)
    }
}

/// Static stat block and passive perk definition for a playable ship hull.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShipHullDef {
    pub id: ShipHullId,
    pub name: &'static str,
    pub class_label: &'static str,
    pub price: u32,
    pub hit_radius: f32,
    pub laser_slots: usize,
    pub generator_slots: usize,
    pub base_hp: f32,
    pub base_shield: f32,
    pub base_reactor_mw: f32,
    pub speed_mult: f32,
    pub dash_cooldown_mult: f32,
    pub weapon_damage_mult: f32,
    pub rocket_salvo_count: u32,
    pub perk_description: &'static str,
}

/// Returns the static [`ShipHullDef`] for `hull`.
#[must_use]
pub const fn ship_hull_def(hull: ShipHullId) -> ShipHullDef {
    match hull {
        ShipHullId::DartMk1 => ShipHullDef {
            id: ShipHullId::DartMk1,
            name: "Dart Mk-I",
            class_label: "Starter Fighter",
            price: 0,
            hit_radius: 28.0,
            laser_slots: 2,
            generator_slots: 2,
            base_hp: 10_000.0,
            base_shield: 6_000.0,
            base_reactor_mw: 100.0,
            speed_mult: 1.0,
            dash_cooldown_mult: 1.0,
            weapon_damage_mult: 1.0,
            rocket_salvo_count: 3,
            perk_description: "Balanced multi-role starter frame",
        },
        ShipHullId::Valkyrie => ShipHullDef {
            id: ShipHullId::Valkyrie,
            name: "Valkyrie Interceptor",
            class_label: "Interceptor",
            price: 65_000,
            hit_radius: 24.0,
            laser_slots: 3,
            generator_slots: 3,
            base_hp: 9_000.0,
            base_shield: 6_500.0,
            base_reactor_mw: 115.0,
            speed_mult: 1.22,
            dash_cooldown_mult: 0.65,
            weapon_damage_mult: 1.0,
            rocket_salvo_count: 3,
            perk_description: "-35% Micro-Warp Dash cooldown",
        },
        ShipHullId::Bastion => ShipHullDef {
            id: ShipHullId::Bastion,
            name: "Bastion Cruiser",
            class_label: "Heavy Cruiser",
            price: 160_000,
            hit_radius: 34.0,
            laser_slots: 3,
            generator_slots: 4,
            base_hp: 20_000.0,
            base_shield: 10_000.0,
            base_reactor_mw: 145.0,
            speed_mult: 0.95,
            dash_cooldown_mult: 1.0,
            weapon_damage_mult: 1.15,
            rocket_salvo_count: 3,
            perk_description: "+15% Primary Weapon Damage",
        },
        ShipHullId::AegisTitan => ShipHullDef {
            id: ShipHullId::AegisTitan,
            name: "Aegis Titan",
            class_label: "Dreadnought",
            price: 350_000,
            hit_radius: 40.0,
            laser_slots: 4,
            generator_slots: 5,
            base_hp: 32_000.0,
            base_shield: 16_000.0,
            base_reactor_mw: 185.0,
            speed_mult: 0.85,
            dash_cooldown_mult: 1.0,
            weapon_damage_mult: 1.0,
            rocket_salvo_count: 5,
            perk_description: "Launches 5 Homing Rockets per salvo",
        },
    }
}

/// Returns all 4 playable ship hulls in progression order.
#[must_use]
pub const fn ship_hull_catalog() -> [ShipHullDef; 4] {
    [
        ship_hull_def(ShipHullId::DartMk1),
        ship_hull_def(ShipHullId::Valkyrie),
        ship_hull_def(ShipHullId::Bastion),
        ship_hull_def(ShipHullId::AegisTitan),
    ]
}

/// Identifier for each of the 5 permanent Ship System Upgrades.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShipUpgradeKind {
    MunitionsBay,
    MissileSilo,
    TractorBeamArray,
    NaniteRepairBay,
    ReinforcedHullPlating,
}

impl ShipUpgradeKind {
    /// Returns all 5 ship system upgrades in display order.
    #[must_use]
    pub const fn all() -> [Self; 5] {
        [
            Self::MunitionsBay,
            Self::MissileSilo,
            Self::TractorBeamArray,
            Self::NaniteRepairBay,
            Self::ReinforcedHullPlating,
        ]
    }
}

/// Current tier (`0..=4`) for all 5 permanent Ship System Upgrades.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ShipSystemUpgrades {
    pub munitions_bay: u8,
    pub missile_silo: u8,
    pub tractor_beam: u8,
    pub nanite_repair: u8,
    pub hull_plating: u8,
}

impl ShipSystemUpgrades {
    #[must_use]
    pub const fn tier(&self, kind: ShipUpgradeKind) -> u8 {
        match kind {
            ShipUpgradeKind::MunitionsBay => self.munitions_bay,
            ShipUpgradeKind::MissileSilo => self.missile_silo,
            ShipUpgradeKind::TractorBeamArray => self.tractor_beam,
            ShipUpgradeKind::NaniteRepairBay => self.nanite_repair,
            ShipUpgradeKind::ReinforcedHullPlating => self.hull_plating,
        }
    }

    /// Increments the tier of `kind` if below [`MAX_SHIP_UPGRADE_TIER`]. Returns `true` on success.
    pub fn increment(&mut self, kind: ShipUpgradeKind) -> bool {
        let slot = match kind {
            ShipUpgradeKind::MunitionsBay => &mut self.munitions_bay,
            ShipUpgradeKind::MissileSilo => &mut self.missile_silo,
            ShipUpgradeKind::TractorBeamArray => &mut self.tractor_beam,
            ShipUpgradeKind::NaniteRepairBay => &mut self.nanite_repair,
            ShipUpgradeKind::ReinforcedHullPlating => &mut self.hull_plating,
        };
        if *slot >= MAX_SHIP_UPGRADE_TIER {
            return false;
        }
        *slot += 1;
        true
    }
}

/// Display name for a [`ShipUpgradeKind`].
#[must_use]
pub const fn ship_upgrade_name(kind: ShipUpgradeKind) -> &'static str {
    match kind {
        ShipUpgradeKind::MunitionsBay => "Munitions Bay",
        ShipUpgradeKind::MissileSilo => "Missile Silo",
        ShipUpgradeKind::TractorBeamArray => "Tractor Beam Array",
        ShipUpgradeKind::NaniteRepairBay => "Nanite Repair Bay",
        ShipUpgradeKind::ReinforcedHullPlating => "Reinforced Hull Plating",
    }
}

/// Concise effect summary for a [`ShipUpgradeKind`] at a given `tier` (`0..=4`).
#[must_use]
pub fn ship_upgrade_effect_text(kind: ShipUpgradeKind, tier: u8) -> String {
    let t = tier.min(MAX_SHIP_UPGRADE_TIER);
    match kind {
        ShipUpgradeKind::MunitionsBay => {
            let mult = 1.0 + 0.5 * f32::from(t);
            format!("{mult:.1}x Laser Ammo Capacity")
        }
        ShipUpgradeKind::MissileSilo => {
            let cap = rocket_capacity_for_tier(t);
            let cd_red = u32::from(t) * 8;
            format!("{cap} Max Rockets, -{cd_red}% Cooldown")
        }
        ShipUpgradeKind::TractorBeamArray => {
            let radius = 120 + u32::from(t) * 65;
            let speed = 380 + u32::from(t) * 60;
            format!("{radius}px Pull Radius, {speed} px/s")
        }
        ShipUpgradeKind::NaniteRepairBay => {
            let mult = 1.0 + 0.25 * f32::from(t);
            format!("{mult:.2}x Auto-Repair Rate")
        }
        ShipUpgradeKind::ReinforcedHullPlating => {
            let bonus = u32::from(t) * 3_000;
            format!("+{bonus} Max Hull HP")
        }
    }
}

/// Calculates Credits + Scrap cost to upgrade `kind` to `next_tier` (`1..=4`).
#[must_use]
pub const fn ship_upgrade_cost(kind: ShipUpgradeKind, next_tier: u8) -> UpgradeCost {
    let mult = match next_tier {
        0 | 1 => 1,
        2 => 2,
        3 => 3,
        _ => 5,
    };
    let (base_credits, base_scrap) = match kind {
        ShipUpgradeKind::MunitionsBay => (12_000, 20),
        ShipUpgradeKind::MissileSilo => (15_000, 25),
        ShipUpgradeKind::TractorBeamArray => (10_000, 18),
        ShipUpgradeKind::NaniteRepairBay => (14_000, 22),
        ShipUpgradeKind::ReinforcedHullPlating => (18_000, 30),
    };
    UpgradeCost {
        credits: base_credits * mult,
        scrap: base_scrap * mult,
    }
}

const fn rocket_capacity_for_tier(tier: u8) -> u32 {
    match tier {
        0 => 50,
        1 => 100,
        2 => 175,
        3 => 250,
        _ => 350,
    }
}

/// Effective maximum capacities for all 5 laser ammo types and homing rockets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectiveAmmoCapacities {
    pub plasma: u32,
    pub cryo: u32,
    pub acid: u32,
    pub arc: u32,
    pub sab: u32,
    pub rockets: u32,
}

/// Computes effective laser ammo and homing rocket capacities from [`ShipSystemUpgrades`].
#[must_use]
pub fn calculate_effective_ammo_capacities(
    upgrades: &ShipSystemUpgrades,
) -> EffectiveAmmoCapacities {
    let mult = 1.0 + 0.5 * f32::from(upgrades.munitions_bay.min(MAX_SHIP_UPGRADE_TIER));
    let scale =
        |ammo: LaserAmmoType| -> u32 { (default_ammo_capacity(ammo) as f32 * mult).round() as u32 };
    EffectiveAmmoCapacities {
        plasma: scale(LaserAmmoType::Plasma),
        cryo: scale(LaserAmmoType::Cryo),
        acid: scale(LaserAmmoType::Acid),
        arc: scale(LaserAmmoType::Arc),
        sab: scale(LaserAmmoType::Sab),
        rockets: rocket_capacity_for_tier(upgrades.missile_silo.min(MAX_SHIP_UPGRADE_TIER)),
    }
}

/// Effective tractor beam pull kinematics derived from `TractorBeamArray` tier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TractorParams {
    pub pull_radius: f32,
    pub pull_speed: f32,
}

/// Computes tractor beam pull radius (`120..=380px`) and pull speed (`380..=620 px/s`).
#[must_use]
pub fn calculate_tractor_params(upgrades: &ShipSystemUpgrades) -> TractorParams {
    let t = f32::from(upgrades.tractor_beam.min(MAX_SHIP_UPGRADE_TIER));
    TractorParams {
        pull_radius: 120.0 + 65.0 * t,
        pull_speed: 380.0 + 60.0 * t,
    }
}

/// Combined player ship hull & permanent upgrade stat multipliers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HullAndPerkStats {
    pub max_hp: f32,
    pub base_shield: f32,
    pub base_reactor_mw: f32,
    pub speed_mult: f32,
    pub dash_cooldown_mult: f32,
    pub weapon_damage_mult: f32,
    pub rocket_salvo_count: u32,
    pub rocket_cooldown_mult: f32,
    pub repair_rate_mult: f32,
    pub hit_radius: f32,
}

/// Computes combined hull stats, hull passive perks, and permanent system upgrade bonuses.
#[must_use]
pub fn calculate_hull_and_perk_stats(
    hull: ShipHullId,
    upgrades: &ShipSystemUpgrades,
) -> HullAndPerkStats {
    let def = ship_hull_def(hull);
    let plating = f32::from(upgrades.hull_plating.min(MAX_SHIP_UPGRADE_TIER));
    let silo = f32::from(upgrades.missile_silo.min(MAX_SHIP_UPGRADE_TIER));
    let nanite = f32::from(upgrades.nanite_repair.min(MAX_SHIP_UPGRADE_TIER));

    HullAndPerkStats {
        max_hp: def.base_hp + 3_000.0 * plating,
        base_shield: def.base_shield,
        base_reactor_mw: def.base_reactor_mw,
        speed_mult: def.speed_mult,
        dash_cooldown_mult: def.dash_cooldown_mult,
        weapon_damage_mult: def.weapon_damage_mult,
        rocket_salvo_count: def.rocket_salvo_count,
        rocket_cooldown_mult: 1.0 - 0.08 * silo,
        repair_rate_mult: 1.0 + 0.25 * nanite,
        hit_radius: def.hit_radius,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::approximately;

    #[test]
    fn all_four_hulls_match_expected_slots_and_perks() {
        let dart = ship_hull_def(ShipHullId::DartMk1);
        let valk = ship_hull_def(ShipHullId::Valkyrie);
        let bastion = ship_hull_def(ShipHullId::Bastion);
        let titan = ship_hull_def(ShipHullId::AegisTitan);

        assert_eq!(dart.price, 0);
        assert_eq!((dart.laser_slots, dart.generator_slots), (2, 2));
        assert_eq!((valk.laser_slots, valk.generator_slots), (3, 3));
        assert_eq!((bastion.laser_slots, bastion.generator_slots), (3, 4));
        assert!(approximately(valk.dash_cooldown_mult, 0.65, 1e-4));
        assert!(approximately(bastion.weapon_damage_mult, 1.15, 1e-4));
        assert_eq!(titan.rocket_salvo_count, 5);
        assert_eq!((titan.laser_slots, titan.generator_slots), (4, 5));
    }

    #[test]
    fn system_upgrades_scale_across_all_four_tiers() {
        let mut upg = ShipSystemUpgrades::default();
        let base_caps = calculate_effective_ammo_capacities(&upg);
        assert_eq!(base_caps.plasma, 2_000);
        assert_eq!(base_caps.rockets, 50);

        for kind in ShipUpgradeKind::all() {
            for expected_tier in 1..=MAX_SHIP_UPGRADE_TIER {
                assert!(upg.increment(kind));
                assert_eq!(upg.tier(kind), expected_tier);
                let cost = ship_upgrade_cost(kind, expected_tier);
                assert!(cost.credits > 0 && cost.scrap > 0);
            }
            assert!(!upg.increment(kind), "must cap at tier 4");
        }

        let max_caps = calculate_effective_ammo_capacities(&upg);
        assert_eq!(max_caps.plasma, 6_000); // 3.0x
        assert_eq!(max_caps.rockets, 350);

        let tractor = calculate_tractor_params(&upg);
        assert!(approximately(tractor.pull_radius, 380.0, 1e-3));
        assert!(tractor.pull_speed > 380.0);

        let stats = calculate_hull_and_perk_stats(ShipHullId::DartMk1, &upg);
        assert!(approximately(stats.max_hp, 22_000.0, 1e-3)); // 10k + 12k
        assert!(approximately(stats.repair_rate_mult, 2.0, 1e-4));
        assert!(approximately(stats.rocket_cooldown_mult, 0.68, 1e-4));
    }
}
