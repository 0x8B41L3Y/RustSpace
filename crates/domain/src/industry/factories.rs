//! Mining Hub tier stats, modular factory recipes/cycles, and structure cost/pool/repair helpers.

use serde::{Deserialize, Serialize};

use crate::defense::{turret_shield_mult, turret_stats};
use crate::fleet::{ALL_FLEET_UNIT_KINDS, FleetUnitKind, fleet_unit_stats};
use crate::models::AmmoPackKind;

use super::{
    FactoryKind, MINING_HUB_CREDIT_COST, MINING_HUB_HIT_RADIUS, MINING_HUB_MAX_HP,
    MINING_HUB_MAX_SHIELD, MINING_HUB_SCRAP_COST, MINING_HUB_TETHER_RADIUS,
    OUTPOST_SELL_REFUND_RATIO, StructureKind,
};

/// Selectable ammunition recipe for [`FactoryKind::MunitionsForge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ForgeRecipe {
    #[default]
    CryoX2,
    AcidX3,
    ArcX4,
    SabX5,
    HomingRockets,
}

pub const ALL_FORGE_RECIPES: [ForgeRecipe; 5] = [
    ForgeRecipe::CryoX2,
    ForgeRecipe::AcidX3,
    ForgeRecipe::ArcX4,
    ForgeRecipe::SabX5,
    ForgeRecipe::HomingRockets,
];

impl ForgeRecipe {
    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::CryoX2 => "X2 CRYO",
            Self::AcidX3 => "X3 ACID",
            Self::ArcX4 => "X4 ARC",
            Self::SabX5 => "X5 SAB",
            Self::HomingRockets => "ROCKETS",
        }
    }

    #[must_use]
    pub const fn ammo_pack_kind(self) -> AmmoPackKind {
        match self {
            Self::CryoX2 => AmmoPackKind::Cryo,
            Self::AcidX3 => AmmoPackKind::Acid,
            Self::ArcX4 => AmmoPackKind::Arc,
            Self::SabX5 => AmmoPackKind::Sab,
            Self::HomingRockets => AmmoPackKind::Rockets,
        }
    }

    #[must_use]
    pub const fn output_amount(self) -> u32 {
        match self {
            Self::CryoX2 => 120,
            Self::AcidX3 => 90,
            Self::ArcX4 => 60,
            Self::SabX5 => 75,
            Self::HomingRockets => 8,
        }
    }
}

/// Output routing mode for [`FactoryKind::FleetShipyard`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShipyardOutputMode {
    /// Newly constructed ships dock directly into the off-map Empire Reserve Pool (zero map clutter).
    #[default]
    Reserve,
    /// Newly constructed ships spawn immediately into the parent hub's local garrison (up to `MAX_SECTOR_FLEET_UNITS`).
    LocalGarrison,
}

impl ShipyardOutputMode {
    /// Returns `true` if `self` is the default (`Reserve`) mode.
    #[must_use]
    pub const fn is_default(&self) -> bool {
        matches!(self, Self::Reserve)
    }

    /// Short uppercase label for UI toggle pills.
    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Reserve => "RESERVE",
            Self::LocalGarrison => "GARRISON",
        }
    }
}

/// Selectable ship hull recipe for [`FactoryKind::FleetShipyard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ShipyardRecipe {
    #[default]
    VanguardInterceptor,
    AegisSupportDrone,
    SiegeFrigate,
}

pub const ALL_SHIPYARD_RECIPES: [ShipyardRecipe; 3] = [
    ShipyardRecipe::VanguardInterceptor,
    ShipyardRecipe::AegisSupportDrone,
    ShipyardRecipe::SiegeFrigate,
];

impl ShipyardRecipe {
    #[must_use]
    pub const fn short_label(self) -> &'static str {
        fleet_unit_stats(self.unit_kind()).short_label
    }

    #[must_use]
    pub const fn unit_kind(self) -> FleetUnitKind {
        match self {
            Self::VanguardInterceptor => ALL_FLEET_UNIT_KINDS[0],
            Self::AegisSupportDrone => ALL_FLEET_UNIT_KINDS[1],
            Self::SiegeFrigate => ALL_FLEET_UNIT_KINDS[2],
        }
    }

    #[must_use]
    pub const fn fleet_unit_kind(self) -> FleetUnitKind {
        self.unit_kind()
    }

    #[must_use]
    pub const fn from_unit_kind(kind: FleetUnitKind) -> Self {
        ALL_SHIPYARD_RECIPES[kind.index()]
    }

    #[must_use]
    pub const fn ore_cost(self) -> u32 {
        match self {
            Self::VanguardInterceptor => 80,
            Self::AegisSupportDrone => 140,
            Self::SiegeFrigate => 240,
        }
    }

    #[must_use]
    pub const fn cycle_secs(self) -> f32 {
        match self {
            Self::VanguardInterceptor => 18.0,
            Self::AegisSupportDrone => 24.0,
            Self::SiegeFrigate => 32.0,
        }
    }
}

/// Static cost, durability, and production parameters for a [`FactoryKind`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FactoryStats {
    pub kind: FactoryKind,
    pub display_name: &'static str,
    pub short_label: &'static str,
    pub credit_cost: u32,
    pub scrap_cost: u32,
    pub ore_cost: u32,
    pub hp: f32,
    pub shield: f32,
    pub hit_radius: f32,
    pub cycle_secs: f32,
    pub ore_per_cycle: u32,
    pub smelter_credits_output: u32,
    pub smelter_scrap_output: u32,
}

/// Returns the static balance & cost definition for a [`FactoryKind`].
#[must_use]
pub const fn factory_stats(kind: FactoryKind) -> FactoryStats {
    match kind {
        FactoryKind::ScrapSmelter => FactoryStats {
            kind,
            display_name: "SCRAP SMELTER",
            short_label: "SMELTER",
            credit_cost: 14_000,
            scrap_cost: 30,
            ore_cost: 60,
            hp: 9_000.0,
            shield: 5_000.0,
            hit_radius: 32.0,
            cycle_secs: 8.0,
            ore_per_cycle: 25,
            smelter_credits_output: 1_800,
            smelter_scrap_output: 12,
        },
        FactoryKind::MunitionsForge => FactoryStats {
            kind,
            display_name: "MUNITIONS FORGE",
            short_label: "FORGE",
            credit_cost: 18_000,
            scrap_cost: 40,
            ore_cost: 80,
            hp: 9_000.0,
            shield: 5_500.0,
            hit_radius: 32.0,
            cycle_secs: 10.0,
            ore_per_cycle: 30,
            smelter_credits_output: 0,
            smelter_scrap_output: 0,
        },
        FactoryKind::FleetShipyard => FactoryStats {
            kind,
            display_name: "FLEET SHIPYARD",
            short_label: "SHIPYARD",
            credit_cost: 28_000,
            scrap_cost: 70,
            ore_cost: 140,
            hp: 12_000.0,
            shield: 7_500.0,
            hit_radius: 38.0,
            cycle_secs: 18.0,
            ore_per_cycle: 80,
            smelter_credits_output: 0,
            smelter_scrap_output: 0,
        },
    }
}

/// Result of advancing a single modular [`OutpostFactory`] cycle over `dt_secs`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FactoryCycleStep {
    pub next_progress: f32,
    pub completed_cycles: u32,
    pub ore_consumed: u32,
}

/// Input parameters for [`step_factory_cycle`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FactoryCycleInput {
    pub kind: FactoryKind,
    pub shipyard_recipe: ShipyardRecipe,
    pub current_progress: f32,
    pub dt_secs: f32,
    pub has_power: bool,
    pub paused: bool,
    pub available_ore: u32,
    pub has_output_capacity: bool,
}

/// Pure factory cycle stepper shared between active-sector and off-screen production.
///
/// - Freezes progress unchanged whenever unpowered, paused, capped, or lacking Ore for a cycle
///   (never banks progress while starved/paused/capped).
/// - Preserves fractional overshoot across cycles while Ore remains available for the next cycle;
///   resets excess fractional progress to `0.0` if Ore runs out immediately after completing a cycle.
#[must_use]
pub fn step_factory_cycle(input: FactoryCycleInput) -> FactoryCycleStep {
    let FactoryCycleInput {
        kind,
        shipyard_recipe,
        current_progress,
        dt_secs,
        has_power,
        paused,
        available_ore,
        has_output_capacity,
    } = input;
    let safe_progress = if current_progress.is_finite() {
        current_progress.clamp(0.0, 0.999_999)
    } else {
        0.0
    };

    let (ore_cost, cycle_secs) = match kind {
        FactoryKind::ScrapSmelter | FactoryKind::MunitionsForge => {
            let stats = factory_stats(kind);
            (stats.ore_per_cycle, stats.cycle_secs)
        }
        FactoryKind::FleetShipyard => (shipyard_recipe.ore_cost(), shipyard_recipe.cycle_secs()),
    };

    if !has_power
        || paused
        || !has_output_capacity
        || available_ore < ore_cost
        || !dt_secs.is_finite()
        || dt_secs <= 0.0
    {
        return FactoryCycleStep {
            next_progress: safe_progress,
            completed_cycles: 0,
            ore_consumed: 0,
        };
    }

    let mut progress = safe_progress + dt_secs / cycle_secs.max(0.1);
    let mut completed_cycles = 0u32;
    let mut remaining_ore = available_ore;

    while progress >= 1.0 && remaining_ore >= ore_cost {
        progress -= 1.0;
        remaining_ore -= ore_cost;
        completed_cycles = completed_cycles.saturating_add(1);
    }

    // If Ore ran out immediately after completing cycles, do not bank progress while starved.
    let next_progress = if remaining_ore < ore_cost {
        0.0
    } else {
        progress.clamp(0.0, 0.999_999)
    };

    FactoryCycleStep {
        next_progress,
        completed_cycles,
        ore_consumed: available_ore - remaining_ore,
    }
}

/// Static tier-scaled stats for a [`StructureKind::MiningHub`] (`tier` in `1..=3`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MiningHubTierStats {
    pub tier: u8,
    pub bot_cap: usize,
    pub harvest_speed_mult: f32,
    pub cargo_capacity: u32,
    pub max_hp: f32,
    pub max_shield: f32,
}

/// Resource cost to upgrade a [`StructureKind::MiningHub`] to `next_tier` (`2` or `3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MiningHubUpgradeCost {
    pub credits: u32,
    pub scrap: u32,
    pub ore: u32,
}

/// Returns the static tier-scaled stats for a Mining Hub (`tier` clamped to `1..=3`).
#[must_use]
pub const fn mining_hub_tier_stats(tier: u8) -> MiningHubTierStats {
    match tier {
        0 | 1 => MiningHubTierStats {
            tier: 1,
            bot_cap: 2,
            harvest_speed_mult: 1.0,
            cargo_capacity: 20,
            max_hp: MINING_HUB_MAX_HP,
            max_shield: MINING_HUB_MAX_SHIELD,
        },
        2 => MiningHubTierStats {
            tier: 2,
            bot_cap: 3,
            harvest_speed_mult: 1.35,
            cargo_capacity: 30,
            max_hp: MINING_HUB_MAX_HP * 1.5,
            max_shield: MINING_HUB_MAX_SHIELD * 1.5,
        },
        _ => MiningHubTierStats {
            tier: 3,
            bot_cap: 4,
            harvest_speed_mult: 1.75,
            cargo_capacity: 45,
            max_hp: MINING_HUB_MAX_HP * 2.0,
            max_shield: MINING_HUB_MAX_SHIELD * 2.0,
        },
    }
}

/// Returns the maximum number of autonomous Mining Bots supported by a hub of `tier`.
#[must_use]
pub const fn hub_bot_cap(tier: u8) -> usize {
    mining_hub_tier_stats(tier).bot_cap
}

/// Returns the upgrade cost to reach `next_tier` (`2` or `3`), or `None` if already max tier.
#[must_use]
pub const fn mining_hub_upgrade_cost(next_tier: u8) -> Option<MiningHubUpgradeCost> {
    match next_tier {
        2 => Some(MiningHubUpgradeCost {
            credits: 18_000,
            scrap: 45,
            ore: 120,
        }),
        3 => Some(MiningHubUpgradeCost {
            credits: 38_000,
            scrap: 90,
            ore: 300,
        }),
        _ => None,
    }
}

/// Static cost, durability, and range stats for any [`StructureKind`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StructureStats {
    pub kind: StructureKind,
    pub display_name: &'static str,
    pub short_label: &'static str,
    pub credit_cost: u32,
    pub scrap_cost: u32,
    pub ore_cost: u32,
    pub hp: f32,
    pub shield: f32,
    pub hit_radius: f32,
    /// Harvest tether radius for `MiningHub`, weapon/aura range for `Turret`, or `0.0` for `Factory`.
    pub range: f32,
}

/// Returns the static cost & combat stats for `kind`.
#[must_use]
pub const fn structure_stats(kind: StructureKind) -> StructureStats {
    match kind {
        StructureKind::MiningHub => StructureStats {
            kind,
            display_name: "MINING HUB",
            short_label: "MINING HUB",
            credit_cost: MINING_HUB_CREDIT_COST,
            scrap_cost: MINING_HUB_SCRAP_COST,
            ore_cost: 0,
            hp: MINING_HUB_MAX_HP,
            shield: MINING_HUB_MAX_SHIELD,
            hit_radius: MINING_HUB_HIT_RADIUS,
            range: MINING_HUB_TETHER_RADIUS,
        },
        StructureKind::Turret(turret_kind) => {
            let t = turret_stats(turret_kind);
            StructureStats {
                kind,
                display_name: t.display_name,
                short_label: t.short_label,
                credit_cost: t.credit_cost,
                scrap_cost: t.scrap_cost,
                ore_cost: 0,
                hp: t.hp,
                shield: t.shield,
                hit_radius: t.hit_radius,
                range: t.range,
            }
        }
        StructureKind::Factory(factory_kind) => {
            let f = factory_stats(factory_kind);
            StructureStats {
                kind,
                display_name: f.display_name,
                short_label: f.short_label,
                credit_cost: f.credit_cost,
                scrap_cost: f.scrap_cost,
                ore_cost: f.ore_cost,
                hp: f.hp,
                shield: f.shield,
                hit_radius: f.hit_radius,
                range: 0.0,
            }
        }
    }
}

/// Returns `(max_hp, max_shield)` for any open-sector [`StructureKind`] at `tier`.
#[must_use]
pub const fn structure_max_pools(kind: StructureKind, tier: u8) -> (f32, f32) {
    match kind {
        StructureKind::MiningHub => {
            let s = mining_hub_tier_stats(tier);
            (s.max_hp, s.max_shield)
        }
        StructureKind::Turret(tk) => {
            let s = turret_stats(tk);
            (s.hp, s.shield)
        }
        StructureKind::Factory(fk) => {
            let s = factory_stats(fk);
            (s.hp, s.shield)
        }
    }
}

/// Returns `(max_hp, max_shield)` for any open-sector [`StructureKind`] at `tier`,
/// applying Galaxy Gate Mastery's `+15%` turret shield bonus when `has_mastery` is `true`.
#[must_use]
pub const fn structure_max_pools_with_mastery(
    kind: StructureKind,
    tier: u8,
    has_mastery: bool,
) -> (f32, f32) {
    let (hp, sh) = structure_max_pools(kind, tier);
    match kind {
        StructureKind::Turret(_) => (hp, sh * turret_shield_mult(has_mastery)),
        StructureKind::MiningHub | StructureKind::Factory(_) => (hp, sh),
    }
}

/// Returns `true` if a factory with `parent_hub_id` has power from `live_hub_ids`
/// (requires an explicitly linked `parent_hub_id > 0` that is currently alive).
#[must_use]
pub fn factory_has_power(parent_hub_id: u64, live_hub_ids: &[u64]) -> bool {
    parent_hub_id > 0 && live_hub_ids.contains(&parent_hub_id)
}

/// Returns `(credits_refund, scrap_refund)` (70%) when selling an outpost structure.
#[must_use]
pub fn structure_sell_refund(kind: StructureKind) -> (u32, u32) {
    let stats = structure_stats(kind);
    (
        ((stats.credit_cost as f32) * OUTPOST_SELL_REFUND_RATIO).round() as u32,
        ((stats.scrap_cost as f32) * OUTPOST_SELL_REFUND_RATIO).round() as u32,
    )
}

/// Returns `(credits_refund, scrap_refund, ore_refund)` (70%) when selling an outpost structure.
#[must_use]
pub fn structure_sell_refund_full(kind: StructureKind) -> (u32, u32, u32) {
    let stats = structure_stats(kind);
    (
        ((stats.credit_cost as f32) * OUTPOST_SELL_REFUND_RATIO).round() as u32,
        ((stats.scrap_cost as f32) * OUTPOST_SELL_REFUND_RATIO).round() as u32,
        ((stats.ore_cost as f32) * OUTPOST_SELL_REFUND_RATIO).round() as u32,
    )
}

/// Computes `(credits, scrap)` repair cost for a damaged structure based on missing HP ratio.
///
/// - Returns `(0, 0)` if `current_hp >= max_hp - 0.5`.
/// - Otherwise charges `missing_ratio * 0.35` of `(base_credits, base_scrap)` rounded up,
///   with a minimum of `100 Credits` when damaged.
#[must_use]
pub fn calculate_structure_repair_cost(
    current_hp: f32,
    max_hp: f32,
    base_credits: u32,
    base_scrap: u32,
) -> (u32, u32) {
    if !current_hp.is_finite() || !max_hp.is_finite() || max_hp <= 0.0 || current_hp >= max_hp - 0.5
    {
        return (0, 0);
    }
    let missing_ratio = ((max_hp - current_hp.max(0.0)) / max_hp).clamp(0.0, 1.0);
    let factor = missing_ratio * 0.35;
    let credits = (((base_credits as f32) * factor).ceil() as u32).max(100);
    let scrap = ((base_scrap as f32) * factor).ceil() as u32;
    (credits, scrap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::defense::TurretKind;
    use crate::industry::AsteroidGrade;

    #[test]
    fn grade_multipliers_and_structure_stats_match_spec() {
        assert!((AsteroidGrade::Standard.yield_multiplier() - 1.0).abs() < 1e-6);
        assert!((AsteroidGrade::Rich.yield_multiplier() - 1.75).abs() < 1e-6);
        assert!((AsteroidGrade::Pristine.yield_multiplier() - 2.75).abs() < 1e-6);

        let hub = structure_stats(StructureKind::MiningHub);
        assert_eq!(hub.credit_cost, 12_000);
        assert_eq!(hub.scrap_cost, 30);
        assert_eq!(hub.hp, 14_000.0);
        assert_eq!(hub.shield, 8_000.0);
        assert_eq!(hub.hit_radius, 42.0);
        assert_eq!(hub.range, 460.0);
        assert_eq!(structure_sell_refund(StructureKind::MiningHub), (8_400, 21));

        let flak = structure_stats(StructureKind::Turret(TurretKind::FlakBattery));
        let raw_flak = turret_stats(TurretKind::FlakBattery);
        assert_eq!(flak.credit_cost, raw_flak.credit_cost);
        assert_eq!(flak.scrap_cost, raw_flak.scrap_cost);
        assert_eq!(flak.hp, raw_flak.hp);
        assert_eq!(flak.shield, raw_flak.shield);
        assert_eq!(flak.range, raw_flak.range);
    }

    #[test]
    fn mining_hub_tiers_and_upgrade_costs_scale_per_spec() {
        let t1 = mining_hub_tier_stats(1);
        assert_eq!(t1.bot_cap, 2);
        assert!((t1.harvest_speed_mult - 1.0).abs() < 1e-6);
        assert_eq!(t1.cargo_capacity, 20);

        let t2 = mining_hub_tier_stats(2);
        assert_eq!(t2.bot_cap, 3);
        assert!((t2.harvest_speed_mult - 1.35).abs() < 1e-6);
        assert_eq!(t2.cargo_capacity, 30);
        assert!(t2.max_hp > t1.max_hp);
        assert!(t2.max_shield > t1.max_shield);

        let t3 = mining_hub_tier_stats(3);
        assert_eq!(t3.bot_cap, 4);
        assert!((t3.harvest_speed_mult - 1.75).abs() < 1e-6);
        assert_eq!(t3.cargo_capacity, 45);
        assert!(t3.max_hp > t2.max_hp);
        assert!(t3.max_shield > t2.max_shield);

        assert_eq!(
            mining_hub_upgrade_cost(2),
            Some(MiningHubUpgradeCost {
                credits: 18_000,
                scrap: 45,
                ore: 120,
            })
        );
        assert_eq!(
            mining_hub_upgrade_cost(3),
            Some(MiningHubUpgradeCost {
                credits: 38_000,
                scrap: 90,
                ore: 300,
            })
        );
        assert_eq!(mining_hub_upgrade_cost(4), None);
        assert_eq!(mining_hub_upgrade_cost(1), None);
    }

    #[test]
    fn factory_recipes_and_costs_match_spec() {
        let smelter = factory_stats(FactoryKind::ScrapSmelter);
        assert_eq!(smelter.credit_cost, 14_000);
        assert_eq!(smelter.scrap_cost, 30);
        assert_eq!(smelter.ore_cost, 60);
        assert_eq!(smelter.ore_per_cycle, 25);
        assert_eq!(smelter.smelter_credits_output, 1_800);
        assert_eq!(smelter.smelter_scrap_output, 12);

        let forge = factory_stats(FactoryKind::MunitionsForge);
        assert_eq!(forge.credit_cost, 18_000);
        assert_eq!(forge.ore_cost, 80);
        assert_eq!(ForgeRecipe::CryoX2.output_amount(), 120);
        assert_eq!(ForgeRecipe::AcidX3.output_amount(), 90);
        assert_eq!(ForgeRecipe::ArcX4.output_amount(), 60);
        assert_eq!(ForgeRecipe::SabX5.output_amount(), 75);
        assert_eq!(ForgeRecipe::HomingRockets.output_amount(), 8);

        let shipyard = factory_stats(FactoryKind::FleetShipyard);
        assert_eq!(shipyard.credit_cost, 28_000);
        assert_eq!(shipyard.ore_cost, 140);
        assert_eq!(ShipyardRecipe::VanguardInterceptor.ore_cost(), 80);
        assert_eq!(ShipyardRecipe::AegisSupportDrone.ore_cost(), 140);
        assert_eq!(ShipyardRecipe::SiegeFrigate.ore_cost(), 240);
        for kind in ALL_FLEET_UNIT_KINDS {
            let recipe = ShipyardRecipe::from_unit_kind(kind);
            assert_eq!(recipe.unit_kind(), kind);
            assert_eq!(recipe.fleet_unit_kind(), kind);
            assert_eq!(recipe.short_label(), fleet_unit_stats(kind).short_label);
        }
    }

    #[test]
    fn structure_repair_cost_handles_undamaged_minimum_and_proportional_damage() {
        // Undamaged or within 0.5 tolerance -> free
        assert_eq!(
            calculate_structure_repair_cost(14_000.0, 14_000.0, 12_000, 30),
            (0, 0)
        );
        assert_eq!(
            calculate_structure_repair_cost(13_999.6, 14_000.0, 12_000, 30),
            (0, 0)
        );

        // Tiny damage hits minimum 100 Credits floor
        let (min_c, min_s) = calculate_structure_repair_cost(13_990.0, 14_000.0, 12_000, 30);
        assert_eq!(min_c, 100);
        assert_eq!(min_s, 1);

        // 50% damage -> 0.5 * 0.35 = 17.5% of build cost, rounded up
        // 12_000 * 0.175 = 2_100, 30 * 0.175 = 5.25 -> 6
        assert_eq!(
            calculate_structure_repair_cost(7_000.0, 14_000.0, 12_000, 30),
            (2_100, 6)
        );

        // 100% missing (0 HP) -> 35% of build cost
        assert_eq!(
            calculate_structure_repair_cost(0.0, 10_000.0, 10_000, 40),
            (3_500, 14)
        );
    }

    #[test]
    fn step_factory_cycle_freezes_when_blocked_and_preserves_overshoot() {
        // Paused or starved freezes progress without banking 0.99
        let paused = step_factory_cycle(FactoryCycleInput {
            kind: FactoryKind::ScrapSmelter,
            shipyard_recipe: ShipyardRecipe::default(),
            current_progress: 0.40,
            dt_secs: 10.0,
            has_power: true,
            paused: true,
            available_ore: 100,
            has_output_capacity: true,
        });
        assert_eq!(paused.completed_cycles, 0);
        assert_eq!(paused.ore_consumed, 0);
        assert!((paused.next_progress - 0.40).abs() < 1e-6);

        let starved = step_factory_cycle(FactoryCycleInput {
            kind: FactoryKind::ScrapSmelter,
            shipyard_recipe: ShipyardRecipe::default(),
            current_progress: 0.25,
            dt_secs: 20.0,
            has_power: true,
            paused: false,
            available_ore: 10,
            has_output_capacity: true,
        });
        assert_eq!(starved.completed_cycles, 0);
        assert!((starved.next_progress - 0.25).abs() < 1e-6);

        // Supplied Smelter (8s cycle, 25 Ore) stepped for 20s with 100 Ore -> 2 cycles + 0.5 overshoot
        let supplied = step_factory_cycle(FactoryCycleInput {
            kind: FactoryKind::ScrapSmelter,
            shipyard_recipe: ShipyardRecipe::default(),
            current_progress: 0.0,
            dt_secs: 20.0,
            has_power: true,
            paused: false,
            available_ore: 100,
            has_output_capacity: true,
        });
        assert_eq!(supplied.completed_cycles, 2);
        assert_eq!(supplied.ore_consumed, 50);
        assert!((supplied.next_progress - 0.5).abs() < 1e-5);

        // Supplied for exactly 1 cycle (25 Ore) stepped for 20s -> 1 cycle, no banked progress while starved
        let exact = step_factory_cycle(FactoryCycleInput {
            kind: FactoryKind::ScrapSmelter,
            shipyard_recipe: ShipyardRecipe::default(),
            current_progress: 0.0,
            dt_secs: 20.0,
            has_power: true,
            paused: false,
            available_ore: 25,
            has_output_capacity: true,
        });
        assert_eq!(exact.completed_cycles, 1);
        assert_eq!(exact.ore_consumed, 25);
        assert_eq!(exact.next_progress, 0.0);

        // Power & pool helpers
        assert!(factory_has_power(5, &[3, 5, 8]));
        assert!(!factory_has_power(5, &[3, 8]));
        assert!(!factory_has_power(0, &[3]));
        assert!(!factory_has_power(0, &[]));
        assert_eq!(
            structure_max_pools(StructureKind::MiningHub, 2),
            (MINING_HUB_MAX_HP * 1.5, MINING_HUB_MAX_SHIELD * 1.5)
        );
        let (t_hp, t_sh_base) = structure_max_pools_with_mastery(
            StructureKind::Turret(TurretKind::FlakBattery),
            1,
            false,
        );
        let (t_hp_m, t_sh_m) = structure_max_pools_with_mastery(
            StructureKind::Turret(TurretKind::FlakBattery),
            1,
            true,
        );
        assert_eq!(t_hp, t_hp_m);
        assert!((t_sh_m - t_sh_base * 1.15).abs() < 1e-3);
        assert_eq!(
            structure_max_pools_with_mastery(StructureKind::MiningHub, 1, true),
            structure_max_pools(StructureKind::MiningHub, 1)
        );
    }

    #[test]
    fn orphaned_factory_zero_parent_hub_id_is_never_powered() {
        assert!(!factory_has_power(0, &[1]));
        assert!(!factory_has_power(0, &[1, 2, 3]));
        assert!(factory_has_power(1, &[1, 2]));
    }
}
