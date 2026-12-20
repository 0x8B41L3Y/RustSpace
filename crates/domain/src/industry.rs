//! Pure Rust sector industry definitions: Asteroid Resource Nodes, Mining Hubs,
//! open-sector Defense Turret placement validation, and persistent sector outpost snapshots.
//!
//! Zero `bevy` dependencies.

use serde::{Deserialize, Serialize};

use crate::defense::{
    TURRET_MIN_SPACING, TURRET_SELL_REFUND_RATIO, TurretKind, turret_shield_mult, turret_stats,
};
use crate::fleet::{FleetUnitKind, SavedGarrisonUnit, SectorSweepOrder};
use crate::math::distance;
use crate::models::{AlienType, AmmoPackKind, Position};
use crate::save::SavedFleetUnit;
use crate::sector::{SectorId, sector_definition};

/// Mining Hub construction cost, combat pools, and operational radii.
pub const MINING_HUB_CREDIT_COST: u32 = 12_000;
pub const MINING_HUB_SCRAP_COST: u32 = 30;
pub const MINING_HUB_MAX_HP: f32 = 14_000.0;
pub const MINING_HUB_MAX_SHIELD: f32 = 8_000.0;
pub const MINING_HUB_HIT_RADIUS: f32 = 42.0;
pub const MINING_HUB_TETHER_RADIUS: f32 = 460.0;
pub const MINING_HUB_TURRET_PERIMETER_RADIUS: f32 = 520.0;

/// Open-sector outpost placement rules.
pub const OUTPOST_WORLD_MARGIN: f32 = 120.0;
pub const OUTPOST_JUMP_GATE_CLEARANCE: f32 = 180.0;
pub const MINING_HUB_MIN_SPACING: f32 = 360.0;
pub const MINING_HUB_MAX_ASTEROID_DIST: f32 = 420.0;
pub const OUTPOST_STRUCTURE_MIN_SPACING: f32 = TURRET_MIN_SPACING;
pub const FACTORY_MIN_SPACING: f32 = 95.0;

/// Modular Outpost Factory types snap-buildable within a Mining Hub's tether radius.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum FactoryKind {
    #[default]
    ScrapSmelter,
    MunitionsForge,
    FleetShipyard,
}

/// Ordered list of all 3 modular factory types for UI build bars.
pub const ALL_FACTORY_KINDS: [FactoryKind; 3] = [
    FactoryKind::ScrapSmelter,
    FactoryKind::MunitionsForge,
    FactoryKind::FleetShipyard,
];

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
        match self {
            Self::VanguardInterceptor => "VANGUARD",
            Self::AegisSupportDrone => "AEGIS",
            Self::SiegeFrigate => "FRIGATE",
        }
    }

    #[must_use]
    pub const fn fleet_unit_kind(self) -> FleetUnitKind {
        match self {
            Self::VanguardInterceptor => FleetUnitKind::VanguardInterceptor,
            Self::AegisSupportDrone => FleetUnitKind::AegisSupportDrone,
            Self::SiegeFrigate => FleetUnitKind::SiegeFrigate,
        }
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

/// Returns `true` if `sector` can experience threat-driven alien raids (`AmberBelt`, `CrimsonRift`).
#[must_use]
pub const fn sector_is_contested_for_raids(sector: SectorId) -> bool {
    matches!(sector, SectorId::AmberBelt | SectorId::CrimsonRift)
}

/// Returns raid threat accumulation per second (`0.0..=100.0` scale) for a contested sector.
/// Produces ~90s–130s between raids depending on hub + factory count; `0.0` in safe sectors.
#[must_use]
pub fn sector_raid_threat_rate(sector: SectorId, hub_count: usize, factory_count: usize) -> f32 {
    if !sector_is_contested_for_raids(sector) || hub_count == 0 {
        return 0.0;
    }
    let base_interval = match sector {
        SectorId::AmberBelt => 130.0_f32,
        SectorId::CrimsonRift => 115.0_f32,
        _ => return 0.0,
    };
    let reduction =
        (factory_count.min(4) as f32) * 8.0 + (hub_count.saturating_sub(1).min(2) as f32) * 6.0;
    let interval_secs = (base_interval - reduction).clamp(85.0, 130.0);
    100.0 / interval_secs
}

/// Generated alien raiding squad composition for a contested-sector base raid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaidWavePlan {
    pub sector: SectorId,
    pub enemies: Vec<AlienType>,
}

/// Generates a deterministic alien raid wave targeting a contested-sector outpost.
///
/// - `FrontierBay` and `DefenseGate` return an empty enemy list (never raided).
/// - `AmberBelt`: `Skirmishers`, `Sappers`, `Snipers`, plus `AegisWeaver` at higher footprint/level.
/// - `CrimsonRift`: heavier squad adding `AegisWeaver` and `Juggernaut` at higher footprint/level.
#[must_use]
pub fn calculate_raid_plan(
    sector: SectorId,
    industrial_footprint: usize,
    raid_level: u32,
) -> RaidWavePlan {
    if !sector_is_contested_for_raids(sector) || industrial_footprint == 0 {
        return RaidWavePlan {
            sector,
            enemies: Vec::new(),
        };
    }

    let fp = industrial_footprint.min(8);
    let lvl = raid_level.max(1);
    let mut enemies = Vec::new();

    match sector {
        SectorId::AmberBelt => {
            let skirmishers = (2 + fp / 2 + (lvl as usize / 2)).min(6);
            let sappers = (1 + fp / 3).min(3);
            let snipers = (1 + (fp + lvl as usize) / 4).min(3);
            for _ in 0..skirmishers {
                enemies.push(AlienType::Skirmisher);
            }
            for _ in 0..sappers {
                enemies.push(AlienType::Sapper);
            }
            for _ in 0..snipers {
                enemies.push(AlienType::Sniper);
            }
            if fp >= 3 || lvl >= 2 {
                enemies.push(AlienType::AegisWeaver);
            }
        }
        SectorId::CrimsonRift => {
            let skirmishers = (2 + fp / 2 + (lvl as usize / 2)).min(6);
            let sappers = (1 + fp / 2).min(4);
            let snipers = (2 + fp / 3).min(4);
            for _ in 0..skirmishers {
                enemies.push(AlienType::Skirmisher);
            }
            for _ in 0..sappers {
                enemies.push(AlienType::Sapper);
            }
            for _ in 0..snipers {
                enemies.push(AlienType::Sniper);
            }
            enemies.push(AlienType::AegisWeaver);
            if fp >= 3 || lvl >= 2 {
                enemies.push(AlienType::Juggernaut);
            }
            if fp >= 5 && lvl >= 3 {
                enemies.push(AlienType::Juggernaut);
            }
        }
        _ => {}
    }

    RaidWavePlan { sector, enemies }
}

/// Persistent raid threat state for a single contested sector.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SavedSectorRaidState {
    pub sector: SectorId,
    pub threat: f32,
    pub raid_count: u32,
}

/// Upper bounds enforced on persisted/promoted off-screen raids.
pub const MAX_OFFSCREEN_RAIDERS: usize = 32;
pub const MAX_OFFSCREEN_RAID_POWER: f32 = 2_000.0;

/// Persistent snapshot of an active off-screen alien raid skirmishing against a contested outpost.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SavedOffscreenRaid {
    pub sector: SectorId,
    pub target_hub_id: u64,
    pub raider_power: f32,
    pub initial_raider_power: f32,
    pub remaining_raiders: usize,
    #[serde(default)]
    pub low_hp_alerted: bool,
}

/// Result of advancing a single modular [`OutpostFactory`] cycle over `dt_secs`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FactoryCycleStep {
    pub next_progress: f32,
    pub completed_cycles: u32,
    pub ore_consumed: u32,
}

/// Pure factory cycle stepper shared between active-sector and off-screen production.
///
/// - Freezes progress unchanged whenever unpowered, paused, capped, or lacking Ore for a cycle
///   (never banks progress while starved/paused/capped).
/// - Preserves fractional overshoot across cycles while Ore remains available for the next cycle;
///   resets excess fractional progress to `0.0` if Ore runs out immediately after completing a cycle.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn step_factory_cycle(
    kind: FactoryKind,
    _forge_recipe: ForgeRecipe,
    shipyard_recipe: ShipyardRecipe,
    current_progress: f32,
    dt_secs: f32,
    has_power: bool,
    paused: bool,
    available_ore: u32,
    has_output_capacity: bool,
) -> FactoryCycleStep {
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

/// Refund ratio (70%) when selling/dismantling an open-sector structure.
pub const OUTPOST_SELL_REFUND_RATIO: f32 = TURRET_SELL_REFUND_RATIO;

/// Maximum upgrade tier for a [`StructureKind::MiningHub`].
pub const MAX_MINING_HUB_TIER: u8 = 3;

/// Autonomous Mining Bot combat pools, movement, and harvesting timing constants.
pub const MINING_BOT_MAX_HP: f32 = 1_800.0;
pub const MINING_BOT_MAX_SHIELD: f32 = 1_200.0;
pub const MINING_BOT_HIT_RADIUS: f32 = 14.0;
/// Movement speed in pixels per 60 Hz simulation tick (`3.6 * 60 = 216 px/s`).
pub const MINING_BOT_SPEED_PER_60HZ: f32 = 3.6;
pub const MINING_BOT_BASE_MINE_DURATION_SECS: f32 = 3.0;
pub const MINING_BOT_REBUILD_DELAY_SECS: f32 = 10.0;
pub const MINING_BOT_DEPOSIT_RADIUS: f32 = 55.0;
pub const MINING_BOT_ASTEROID_RIM_PADDING: f32 = 26.0;

/// Maximum elapsed seconds credited in a single off-screen catch-up calculation (30 minutes).
pub const OFFSCREEN_CATCHUP_MAX_SECS: f32 = 1_800.0;
/// Estimated average round-trip flight time (seconds) for off-screen production modeling.
const OFFSCREEN_ESTIMATED_TRANSIT_SECS: f32 = 2.2;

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

/// Returns the mining laser hold duration (seconds) for a bot belonging to a hub of `tier`.
#[must_use]
pub fn mining_duration_secs(tier: u8) -> f32 {
    let mult = mining_hub_tier_stats(tier).harvest_speed_mult;
    MINING_BOT_BASE_MINE_DURATION_SECS / mult
}

/// Returns the Ore cargo harvested in a single completed trip for `tier` and `grade`,
/// scaled by `bonus_mult` (e.g., `1.25` in liberated sectors).
#[must_use]
pub fn mining_trip_ore_yield_with_bonus(tier: u8, grade: AsteroidGrade, bonus_mult: f32) -> u32 {
    let base = mining_hub_tier_stats(tier).cargo_capacity as f32;
    let safe_mult = if bonus_mult.is_finite() && bonus_mult > 0.0 {
        bonus_mult
    } else {
        1.0
    };
    (base * grade.yield_multiplier() * safe_mult)
        .round()
        .max(1.0) as u32
}

/// Returns the Ore cargo harvested in a single completed trip for `tier` and `grade`.
#[must_use]
pub fn mining_trip_ore_yield(tier: u8, grade: AsteroidGrade) -> u32 {
    mining_trip_ore_yield_with_bonus(tier, grade, 1.0)
}

/// Returns the expected Ore/second production rate of a single Mining Hub of `hub_tier`
/// harvesting asteroids of `best_asteroid_grade`, scaled by `bonus_mult`.
#[must_use]
pub fn hub_ore_per_second_with_bonus(
    hub_tier: u8,
    best_asteroid_grade: AsteroidGrade,
    bonus_mult: f32,
) -> f32 {
    let stats = mining_hub_tier_stats(hub_tier);
    let trip_ore =
        mining_trip_ore_yield_with_bonus(hub_tier, best_asteroid_grade, bonus_mult) as f32;
    let cycle_secs = mining_duration_secs(hub_tier) + OFFSCREEN_ESTIMATED_TRANSIT_SECS;
    (stats.bot_cap as f32) * trip_ore / cycle_secs
}

/// Returns the rounded Ore/minute production rate for HUD telemetry display, scaled by `bonus_mult`.
#[must_use]
pub fn hub_ore_per_minute_with_bonus(
    hub_tier: u8,
    best_asteroid_grade: AsteroidGrade,
    bonus_mult: f32,
) -> u32 {
    (hub_ore_per_second_with_bonus(hub_tier, best_asteroid_grade, bonus_mult) * 60.0).round() as u32
}

/// Advances an off-screen Mining Hub's Ore yield over `elapsed_secs` (clamped to
/// [`OFFSCREEN_CATCHUP_MAX_SECS`]) while carrying fractional Ore remainders in `[0.0, 1.0)` across
/// catch-up ticks. Returns `(whole_ore_yielded, next_remainder)`.
#[must_use]
pub fn step_offscreen_ore_yield_with_bonus(
    elapsed_secs: f32,
    hub_tier: u8,
    best_asteroid_grade: AsteroidGrade,
    bonus_mult: f32,
    carry_remainder: f32,
) -> (u32, f32) {
    let safe_carry = if carry_remainder.is_finite() {
        carry_remainder.clamp(0.0, 0.999_999)
    } else {
        0.0
    };
    if !elapsed_secs.is_finite() || elapsed_secs <= 0.0 {
        return (0, safe_carry);
    }
    let clamped_secs = elapsed_secs.min(OFFSCREEN_CATCHUP_MAX_SECS);
    let total = safe_carry
        + hub_ore_per_second_with_bonus(hub_tier, best_asteroid_grade, bonus_mult) * clamped_secs;
    let whole = total.floor().max(0.0) as u32;
    let remainder = (total - (whole as f32)).clamp(0.0, 0.999_999);
    (whole, remainder)
}

/// Computes deterministic Ore harvested by an off-screen Mining Hub during `elapsed_secs`
/// (clamped to [`OFFSCREEN_CATCHUP_MAX_SECS`] = `1800.0s` per catch-up), scaled by `bonus_mult`.
#[must_use]
pub fn calculate_offscreen_ore_yield_with_bonus(
    elapsed_secs: f32,
    hub_tier: u8,
    best_asteroid_grade: AsteroidGrade,
    bonus_mult: f32,
) -> u32 {
    step_offscreen_ore_yield_with_bonus(
        elapsed_secs,
        hub_tier,
        best_asteroid_grade,
        bonus_mult,
        0.0,
    )
    .0
}

/// Returns the highest [`AsteroidGrade`] among `asteroids` within `tether_radius` of `hub_pos`
/// (falls back to `AsteroidGrade::Standard` if none are in range).
#[must_use]
pub fn best_asteroid_grade_near(
    hub_pos: Position,
    tether_radius: f32,
    asteroids: &[AsteroidNodeDef],
) -> AsteroidGrade {
    let mut best: Option<AsteroidGrade> = None;
    for node in asteroids {
        if distance(hub_pos, node.position) <= tether_radius {
            best = Some(match best {
                None => node.grade,
                Some(prev) => {
                    if node.grade.yield_multiplier() > prev.yield_multiplier() {
                        node.grade
                    } else {
                        prev
                    }
                }
            });
        }
    }
    best.unwrap_or(AsteroidGrade::Standard)
}

/// Resource richness tier of a harvestable [`AsteroidNodeDef`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AsteroidGrade {
    #[default]
    Standard,
    Rich,
    Pristine,
}

impl AsteroidGrade {
    /// Ore yield multiplier for this asteroid grade.
    #[must_use]
    pub const fn yield_multiplier(self) -> f32 {
        match self {
            Self::Standard => 1.0,
            Self::Rich => 1.75,
            Self::Pristine => 2.75,
        }
    }

    /// Uppercase nameplate label for in-world display.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Standard => "ASTEROID",
            Self::Rich => "RICH ASTEROID",
            Self::Pristine => "PRISTINE ASTEROID",
        }
    }
}

/// Deterministic definition of a harvestable Asteroid Resource Node in an open sector.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AsteroidNodeDef {
    pub id: u32,
    pub position: Position,
    pub radius: f32,
    pub grade: AsteroidGrade,
    pub max_ore_reserve: u32,
}

/// Returns the deterministic list of harvestable Asteroid Resource Nodes for `sector`.
///
/// - `FrontierBay`: 2 compact clusters (6 `Standard` asteroids, outside safe zone & clear of gates).
/// - `AmberBelt`: 3 clusters (10 `Rich` asteroids).
/// - `CrimsonRift`: 3 high-value clusters (9 `Pristine` asteroids).
/// - `DefenseGate`: empty (`Vec::new()`).
#[must_use]
pub fn sector_asteroid_nodes(sector: SectorId) -> Vec<AsteroidNodeDef> {
    match sector {
        SectorId::FrontierBay => vec![
            // Cluster 1: Central-West
            AsteroidNodeDef {
                id: 101,
                position: Position::new(2_620.0, 2_180.0),
                radius: 34.0,
                grade: AsteroidGrade::Standard,
                max_ore_reserve: 1_200,
            },
            AsteroidNodeDef {
                id: 102,
                position: Position::new(2_860.0, 2_010.0),
                radius: 38.0,
                grade: AsteroidGrade::Standard,
                max_ore_reserve: 1_400,
            },
            AsteroidNodeDef {
                id: 103,
                position: Position::new(2_940.0, 2_310.0),
                radius: 30.0,
                grade: AsteroidGrade::Standard,
                max_ore_reserve: 1_100,
            },
            // Cluster 2: Central-South (well west of Base Safe Zone)
            AsteroidNodeDef {
                id: 104,
                position: Position::new(4_950.0, 1_540.0),
                radius: 36.0,
                grade: AsteroidGrade::Standard,
                max_ore_reserve: 1_300,
            },
            AsteroidNodeDef {
                id: 105,
                position: Position::new(5_210.0, 1_410.0),
                radius: 32.0,
                grade: AsteroidGrade::Standard,
                max_ore_reserve: 1_150,
            },
            AsteroidNodeDef {
                id: 106,
                position: Position::new(5_140.0, 1_710.0),
                radius: 40.0,
                grade: AsteroidGrade::Standard,
                max_ore_reserve: 1_500,
            },
        ],
        SectorId::AmberBelt => vec![
            // Cluster 1: Northwest Belt (4 Rich asteroids)
            AsteroidNodeDef {
                id: 201,
                position: Position::new(2_020.0, 2_860.0),
                radius: 38.0,
                grade: AsteroidGrade::Rich,
                max_ore_reserve: 2_200,
            },
            AsteroidNodeDef {
                id: 202,
                position: Position::new(2_280.0, 2_980.0),
                radius: 42.0,
                grade: AsteroidGrade::Rich,
                max_ore_reserve: 2_500,
            },
            AsteroidNodeDef {
                id: 203,
                position: Position::new(2_410.0, 2_690.0),
                radius: 34.0,
                grade: AsteroidGrade::Rich,
                max_ore_reserve: 2_000,
            },
            AsteroidNodeDef {
                id: 204,
                position: Position::new(2_110.0, 2_580.0),
                radius: 36.0,
                grade: AsteroidGrade::Rich,
                max_ore_reserve: 2_100,
            },
            // Cluster 2: Central Belt (3 Rich asteroids)
            AsteroidNodeDef {
                id: 205,
                position: Position::new(4_020.0, 1_960.0),
                radius: 44.0,
                grade: AsteroidGrade::Rich,
                max_ore_reserve: 2_600,
            },
            AsteroidNodeDef {
                id: 206,
                position: Position::new(4_290.0, 2_110.0),
                radius: 36.0,
                grade: AsteroidGrade::Rich,
                max_ore_reserve: 2_100,
            },
            AsteroidNodeDef {
                id: 207,
                position: Position::new(4_260.0, 1_790.0),
                radius: 38.0,
                grade: AsteroidGrade::Rich,
                max_ore_reserve: 2_300,
            },
            // Cluster 3: Southwest Belt (3 Rich asteroids)
            AsteroidNodeDef {
                id: 208,
                position: Position::new(2_420.0, 960.0),
                radius: 40.0,
                grade: AsteroidGrade::Rich,
                max_ore_reserve: 2_400,
            },
            AsteroidNodeDef {
                id: 209,
                position: Position::new(2_690.0, 840.0),
                radius: 35.0,
                grade: AsteroidGrade::Rich,
                max_ore_reserve: 2_050,
            },
            AsteroidNodeDef {
                id: 210,
                position: Position::new(2_650.0, 1_140.0),
                radius: 38.0,
                grade: AsteroidGrade::Rich,
                max_ore_reserve: 2_250,
            },
        ],
        SectorId::CrimsonRift => vec![
            // Cluster 1: North Rift (3 Pristine asteroids)
            AsteroidNodeDef {
                id: 301,
                position: Position::new(3_080.0, 3_120.0),
                radius: 42.0,
                grade: AsteroidGrade::Pristine,
                max_ore_reserve: 3_600,
            },
            AsteroidNodeDef {
                id: 302,
                position: Position::new(3_360.0, 3_240.0),
                radius: 46.0,
                grade: AsteroidGrade::Pristine,
                max_ore_reserve: 4_000,
            },
            AsteroidNodeDef {
                id: 303,
                position: Position::new(3_380.0, 2_920.0),
                radius: 38.0,
                grade: AsteroidGrade::Pristine,
                max_ore_reserve: 3_300,
            },
            // Cluster 2: Deep Core (3 Pristine asteroids)
            AsteroidNodeDef {
                id: 304,
                position: Position::new(4_520.0, 1_980.0),
                radius: 48.0,
                grade: AsteroidGrade::Pristine,
                max_ore_reserve: 4_200,
            },
            AsteroidNodeDef {
                id: 305,
                position: Position::new(4_810.0, 2_120.0),
                radius: 40.0,
                grade: AsteroidGrade::Pristine,
                max_ore_reserve: 3_500,
            },
            AsteroidNodeDef {
                id: 306,
                position: Position::new(4_780.0, 1_780.0),
                radius: 42.0,
                grade: AsteroidGrade::Pristine,
                max_ore_reserve: 3_700,
            },
            // Cluster 3: West Trench (3 Pristine asteroids)
            AsteroidNodeDef {
                id: 307,
                position: Position::new(1_680.0, 1_460.0),
                radius: 44.0,
                grade: AsteroidGrade::Pristine,
                max_ore_reserve: 3_800,
            },
            AsteroidNodeDef {
                id: 308,
                position: Position::new(1_960.0, 1_320.0),
                radius: 38.0,
                grade: AsteroidGrade::Pristine,
                max_ore_reserve: 3_400,
            },
            AsteroidNodeDef {
                id: 309,
                position: Position::new(1_910.0, 1_640.0),
                radius: 42.0,
                grade: AsteroidGrade::Pristine,
                max_ore_reserve: 3_650,
            },
        ],
        SectorId::DefenseGate => Vec::new(),
    }
}

/// Buildable open-sector outpost structure type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StructureKind {
    MiningHub,
    Turret(TurretKind),
    Factory(FactoryKind),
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

/// Returns `true` if `sector` supports persistent player outposts (`MiningHub` + turrets).
#[must_use]
pub const fn sector_supports_outposts(sector: SectorId) -> bool {
    matches!(
        sector,
        SectorId::FrontierBay | SectorId::AmberBelt | SectorId::CrimsonRift
    )
}

/// Reason why an open-sector outpost structure cannot be placed at a candidate position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutpostPlacementError {
    UnsupportedSector,
    OutOfBounds,
    InsideSafeZone,
    TooCloseToJumpGate,
    TooCloseToStronghold,
    TooCloseToMiningHub,
    NoNearbyAsteroid,
    NoNearbyMiningHub,
    TooCloseToStructure,
}

/// Pure validation check for placing an open-sector [`StructureKind`] at `pos`,
/// rejecting candidates inside `active_stronghold_pos`'s fortress footprint.
pub fn can_place_outpost_structure_with_stronghold(
    sector: SectorId,
    kind: StructureKind,
    pos: Position,
    existing_hubs: &[Position],
    existing_turrets: &[Position],
    asteroids: &[AsteroidNodeDef],
    active_stronghold_pos: Option<Position>,
) -> Result<(), OutpostPlacementError> {
    if !sector_supports_outposts(sector) {
        return Err(OutpostPlacementError::UnsupportedSector);
    }

    if !pos.x.is_finite() || !pos.y.is_finite() {
        return Err(OutpostPlacementError::OutOfBounds);
    }

    let def = sector_definition(sector);
    let bounds = def.world_bounds;
    if pos.x < bounds.min_x + OUTPOST_WORLD_MARGIN
        || pos.x > bounds.max_x - OUTPOST_WORLD_MARGIN
        || pos.y < bounds.min_y + OUTPOST_WORLD_MARGIN
        || pos.y > bounds.max_y - OUTPOST_WORLD_MARGIN
    {
        return Err(OutpostPlacementError::OutOfBounds);
    }

    if def.safe_zone.is_some_and(|sz| sz.contains(pos)) {
        return Err(OutpostPlacementError::InsideSafeZone);
    }

    for gate in &def.jump_gates {
        if distance(pos, gate.position) < OUTPOST_JUMP_GATE_CLEARANCE {
            return Err(OutpostPlacementError::TooCloseToJumpGate);
        }
    }

    let reserved_stronghold_pos = active_stronghold_pos
        .or_else(|| crate::stronghold::stronghold_profile(sector).map(|p| p.position));
    if crate::stronghold::is_blocked_by_stronghold(pos, reserved_stronghold_pos) {
        return Err(OutpostPlacementError::TooCloseToStronghold);
    }

    match kind {
        StructureKind::MiningHub => {
            for &hub_pos in existing_hubs {
                if distance(pos, hub_pos) < MINING_HUB_MIN_SPACING {
                    return Err(OutpostPlacementError::TooCloseToMiningHub);
                }
            }
            for &turret_pos in existing_turrets {
                if distance(pos, turret_pos) < OUTPOST_STRUCTURE_MIN_SPACING {
                    return Err(OutpostPlacementError::TooCloseToStructure);
                }
            }
            let near_asteroid = asteroids
                .iter()
                .any(|node| distance(pos, node.position) <= MINING_HUB_MAX_ASTEROID_DIST);
            if !near_asteroid {
                return Err(OutpostPlacementError::NoNearbyAsteroid);
            }
        }
        StructureKind::Turret(_) => {
            let within_hub_perimeter = existing_hubs
                .iter()
                .any(|&hub_pos| distance(pos, hub_pos) <= MINING_HUB_TURRET_PERIMETER_RADIUS);
            if !within_hub_perimeter {
                return Err(OutpostPlacementError::NoNearbyMiningHub);
            }
            for &other_pos in existing_hubs.iter().chain(existing_turrets.iter()) {
                if distance(pos, other_pos) < OUTPOST_STRUCTURE_MIN_SPACING {
                    return Err(OutpostPlacementError::TooCloseToStructure);
                }
            }
        }
        StructureKind::Factory(_) => {
            let within_tether = existing_hubs
                .iter()
                .any(|&hub_pos| distance(pos, hub_pos) <= MINING_HUB_TETHER_RADIUS);
            if !within_tether {
                return Err(OutpostPlacementError::NoNearbyMiningHub);
            }
            for &other_pos in existing_hubs.iter().chain(existing_turrets.iter()) {
                if distance(pos, other_pos) < FACTORY_MIN_SPACING {
                    return Err(OutpostPlacementError::TooCloseToStructure);
                }
            }
        }
    }

    Ok(())
}

fn default_structure_tier() -> u8 {
    1
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

/// Persistent snapshot of a single player-built open-sector structure (`MiningHub`, `Turret`, or `Factory`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedSectorStructure {
    pub structure_id: u64,
    pub kind: StructureKind,
    pub position: Position,
    pub hp: f32,
    pub shield: f32,
    #[serde(default = "default_structure_tier")]
    pub tier: u8,
    #[serde(default)]
    pub parent_hub_id: u64,
    #[serde(default)]
    pub forge_recipe: ForgeRecipe,
    #[serde(default)]
    pub shipyard_recipe: ShipyardRecipe,
    #[serde(default, skip_serializing_if = "is_false")]
    pub paused: bool,
    #[serde(default, skip_serializing_if = "ShipyardOutputMode::is_default")]
    pub output_mode: ShipyardOutputMode,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub cycle_progress: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub ore_remainder: f32,
}

/// Persistent snapshot of all player-built structures, stationed garrison units, and active sweep ops in a single open sector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedSectorState {
    pub sector: SectorId,
    pub structures: Vec<SavedSectorStructure>,
    #[serde(default)]
    pub last_sim_elapsed_secs: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub garrison_units: Vec<SavedGarrisonUnit>,
    #[serde(default, skip_serializing_if = "SectorSweepOrder::is_default_inactive")]
    pub sweep_order: SectorSweepOrder,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sweep_units: Vec<SavedFleetUnit>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BASE_SAFE_ZONE;

    #[test]
    fn asteroid_node_generator_matches_sector_counts_grades_and_clearance() {
        let fb = sector_asteroid_nodes(SectorId::FrontierBay);
        assert_eq!(fb.len(), 6);
        assert!(fb.iter().all(|a| a.grade == AsteroidGrade::Standard));

        let ab = sector_asteroid_nodes(SectorId::AmberBelt);
        assert_eq!(ab.len(), 10);
        assert!(ab.iter().all(|a| a.grade == AsteroidGrade::Rich));

        let cr = sector_asteroid_nodes(SectorId::CrimsonRift);
        assert_eq!(cr.len(), 9);
        assert!(cr.iter().all(|a| a.grade == AsteroidGrade::Pristine));

        assert!(sector_asteroid_nodes(SectorId::DefenseGate).is_empty());

        for sector in [
            SectorId::FrontierBay,
            SectorId::AmberBelt,
            SectorId::CrimsonRift,
        ] {
            let def = sector_definition(sector);
            let nodes = sector_asteroid_nodes(sector);
            for node in &nodes {
                assert!(
                    def.world_bounds.contains(node.position),
                    "asteroid {} out of bounds in {:?}",
                    node.id,
                    sector
                );
                if let Some(sz) = def.safe_zone {
                    assert!(
                        !sz.contains(node.position),
                        "asteroid {} overlaps safe zone",
                        node.id
                    );
                }
                for gate in &def.jump_gates {
                    assert!(
                        distance(node.position, gate.position) >= OUTPOST_JUMP_GATE_CLEARANCE,
                        "asteroid {} too close to gate {}",
                        node.id,
                        gate.id
                    );
                }
            }
        }
    }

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
    fn mining_hub_and_turret_placement_validation_enforces_all_rules() {
        let asteroids = sector_asteroid_nodes(SectorId::FrontierBay);
        let first_asteroid = asteroids[0].position;
        let valid_hub_pos = Position::new(first_asteroid.x + 140.0, first_asteroid.y);

        // DefenseGate rejected
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::DefenseGate,
                StructureKind::MiningHub,
                valid_hub_pos,
                &[],
                &[],
                &asteroids,
                None,
            ),
            Err(OutpostPlacementError::UnsupportedSector)
        );

        // Out of bounds margin
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::FrontierBay,
                StructureKind::MiningHub,
                Position::new(40.0, 40.0),
                &[],
                &[],
                &asteroids,
                None,
            ),
            Err(OutpostPlacementError::OutOfBounds)
        );

        // Inside Base Safe Zone
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::FrontierBay,
                StructureKind::MiningHub,
                BASE_SAFE_ZONE.center(),
                &[],
                &[],
                &asteroids,
                None,
            ),
            Err(OutpostPlacementError::InsideSafeZone)
        );

        // Too close to Jump Gate
        let gate_pos = sector_definition(SectorId::FrontierBay).jump_gates[0].position;
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::FrontierBay,
                StructureKind::MiningHub,
                Position::new(gate_pos.x + 50.0, gate_pos.y),
                &[],
                &[],
                &asteroids,
                None,
            ),
            Err(OutpostPlacementError::TooCloseToJumpGate)
        );

        // Far from any asteroid
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::FrontierBay,
                StructureKind::MiningHub,
                Position::new(1_000.0, 1_000.0),
                &[],
                &[],
                &asteroids,
                None,
            ),
            Err(OutpostPlacementError::NoNearbyAsteroid)
        );

        // Valid MiningHub placement
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::FrontierBay,
                StructureKind::MiningHub,
                valid_hub_pos,
                &[],
                &[],
                &asteroids,
                None,
            ),
            Ok(())
        );

        // Second MiningHub too close (< 360px)
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::FrontierBay,
                StructureKind::MiningHub,
                Position::new(valid_hub_pos.x + 200.0, valid_hub_pos.y),
                &[valid_hub_pos],
                &[],
                &asteroids,
                None,
            ),
            Err(OutpostPlacementError::TooCloseToMiningHub)
        );

        // Turret without any nearby MiningHub rejected
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::FrontierBay,
                StructureKind::Turret(TurretKind::FlakBattery),
                Position::new(valid_hub_pos.x + 150.0, valid_hub_pos.y),
                &[],
                &[],
                &asteroids,
                None,
            ),
            Err(OutpostPlacementError::NoNearbyMiningHub)
        );

        // Turret within 520px of MiningHub and >= 85px away succeeds
        let valid_turret_pos = Position::new(valid_hub_pos.x + 150.0, valid_hub_pos.y);
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::FrontierBay,
                StructureKind::Turret(TurretKind::FlakBattery),
                valid_turret_pos,
                &[valid_hub_pos],
                &[],
                &asteroids,
                None,
            ),
            Ok(())
        );

        // Turret too close to hub (< 85px) rejected
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::FrontierBay,
                StructureKind::Turret(TurretKind::FlakBattery),
                Position::new(valid_hub_pos.x + 50.0, valid_hub_pos.y),
                &[valid_hub_pos],
                &[],
                &asteroids,
                None,
            ),
            Err(OutpostPlacementError::TooCloseToStructure)
        );

        // Turret too close to existing turret (< 85px) rejected
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::FrontierBay,
                StructureKind::Turret(TurretKind::RailgunPylon),
                Position::new(valid_turret_pos.x + 40.0, valid_turret_pos.y),
                &[valid_hub_pos],
                &[valid_turret_pos],
                &asteroids,
                None,
            ),
            Err(OutpostPlacementError::TooCloseToStructure)
        );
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
    fn offscreen_ore_yield_scales_with_grade_tier_and_respects_1800s_cap() {
        assert_eq!(
            calculate_offscreen_ore_yield_with_bonus(0.0, 1, AsteroidGrade::Standard, 1.0),
            0
        );
        assert_eq!(
            calculate_offscreen_ore_yield_with_bonus(-10.0, 2, AsteroidGrade::Rich, 1.0),
            0
        );
        assert_eq!(
            calculate_offscreen_ore_yield_with_bonus(f32::NAN, 1, AsteroidGrade::Pristine, 1.0),
            0
        );

        let std_60 =
            calculate_offscreen_ore_yield_with_bonus(60.0, 1, AsteroidGrade::Standard, 1.0);
        let rich_60 = calculate_offscreen_ore_yield_with_bonus(60.0, 1, AsteroidGrade::Rich, 1.0);
        let pristine_60 =
            calculate_offscreen_ore_yield_with_bonus(60.0, 1, AsteroidGrade::Pristine, 1.0);
        assert!(std_60 > 0);
        assert!(rich_60 > std_60);
        assert!(pristine_60 > rich_60);

        let t1_60 = calculate_offscreen_ore_yield_with_bonus(60.0, 1, AsteroidGrade::Rich, 1.0);
        let t2_60 = calculate_offscreen_ore_yield_with_bonus(60.0, 2, AsteroidGrade::Rich, 1.0);
        let t3_60 = calculate_offscreen_ore_yield_with_bonus(60.0, 3, AsteroidGrade::Rich, 1.0);
        assert!(t2_60 > t1_60);
        assert!(t3_60 > t2_60);

        // Cap at 1800.0s
        let at_cap =
            calculate_offscreen_ore_yield_with_bonus(1_800.0, 3, AsteroidGrade::Pristine, 1.0);
        let over_cap =
            calculate_offscreen_ore_yield_with_bonus(99_999.0, 3, AsteroidGrade::Pristine, 1.0);
        assert_eq!(at_cap, over_cap);
    }

    #[test]
    fn factory_recipes_costs_and_placement_rules_match_spec() {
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

        // Placement: must be within 460px of a hub and >= 95px from existing structures
        let asteroids = sector_asteroid_nodes(SectorId::AmberBelt);
        let hub = Position::new(asteroids[0].position.x + 140.0, asteroids[0].position.y);
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::AmberBelt,
                StructureKind::Factory(FactoryKind::ScrapSmelter),
                Position::new(hub.x + 140.0, hub.y),
                &[hub],
                &[],
                &asteroids,
                None,
            ),
            Ok(())
        );
        // Outside 460px tether radius
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::AmberBelt,
                StructureKind::Factory(FactoryKind::ScrapSmelter),
                Position::new(hub.x + 490.0, hub.y),
                &[hub],
                &[],
                &asteroids,
                None,
            ),
            Err(OutpostPlacementError::NoNearbyMiningHub)
        );
        // Too close (< 95px)
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::AmberBelt,
                StructureKind::Factory(FactoryKind::MunitionsForge),
                Position::new(hub.x + 70.0, hub.y),
                &[hub],
                &[],
                &asteroids,
                None,
            ),
            Err(OutpostPlacementError::TooCloseToStructure)
        );
    }

    #[test]
    fn raid_planner_never_raids_frontier_bay_and_scales_contested_sectors() {
        assert!(!sector_is_contested_for_raids(SectorId::FrontierBay));
        assert!(sector_is_contested_for_raids(SectorId::AmberBelt));
        assert!(sector_is_contested_for_raids(SectorId::CrimsonRift));
        assert_eq!(sector_raid_threat_rate(SectorId::FrontierBay, 3, 5), 0.0);
        assert!(sector_raid_threat_rate(SectorId::AmberBelt, 1, 1) > 0.0);

        let fb_raid = calculate_raid_plan(SectorId::FrontierBay, 4, 3);
        assert!(fb_raid.enemies.is_empty());

        let ab_raid = calculate_raid_plan(SectorId::AmberBelt, 2, 1);
        assert!(!ab_raid.enemies.is_empty());
        assert!(ab_raid.enemies.contains(&AlienType::Skirmisher));
        assert!(ab_raid.enemies.contains(&AlienType::Sapper));

        let cr_raid = calculate_raid_plan(SectorId::CrimsonRift, 4, 2);
        assert!(cr_raid.enemies.contains(&AlienType::AegisWeaver));
        assert!(cr_raid.enemies.contains(&AlienType::Juggernaut));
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
        let paused = step_factory_cycle(
            FactoryKind::ScrapSmelter,
            ForgeRecipe::default(),
            ShipyardRecipe::default(),
            0.40,
            10.0,
            true,
            true,
            100,
            true,
        );
        assert_eq!(paused.completed_cycles, 0);
        assert_eq!(paused.ore_consumed, 0);
        assert!((paused.next_progress - 0.40).abs() < 1e-6);

        let starved = step_factory_cycle(
            FactoryKind::ScrapSmelter,
            ForgeRecipe::default(),
            ShipyardRecipe::default(),
            0.25,
            20.0,
            true,
            false,
            10,
            true,
        );
        assert_eq!(starved.completed_cycles, 0);
        assert!((starved.next_progress - 0.25).abs() < 1e-6);

        // Supplied Smelter (8s cycle, 25 Ore) stepped for 20s with 100 Ore -> 2 cycles + 0.5 overshoot
        let supplied = step_factory_cycle(
            FactoryKind::ScrapSmelter,
            ForgeRecipe::default(),
            ShipyardRecipe::default(),
            0.0,
            20.0,
            true,
            false,
            100,
            true,
        );
        assert_eq!(supplied.completed_cycles, 2);
        assert_eq!(supplied.ore_consumed, 50);
        assert!((supplied.next_progress - 0.5).abs() < 1e-5);

        // Supplied for exactly 1 cycle (25 Ore) stepped for 20s -> 1 cycle, no banked progress while starved
        let exact = step_factory_cycle(
            FactoryKind::ScrapSmelter,
            ForgeRecipe::default(),
            ShipyardRecipe::default(),
            0.0,
            20.0,
            true,
            false,
            25,
            true,
        );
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

        // Stronghold liberation +25% ore bonus & placement exclusion check
        let base_trip = mining_trip_ore_yield(1, AsteroidGrade::Rich);
        let bonus_trip = mining_trip_ore_yield_with_bonus(1, AsteroidGrade::Rich, 1.25);
        assert!(bonus_trip > base_trip);
        let off_base = calculate_offscreen_ore_yield_with_bonus(60.0, 1, AsteroidGrade::Rich, 1.0);
        let off_bonus =
            calculate_offscreen_ore_yield_with_bonus(60.0, 1, AsteroidGrade::Rich, 1.25);
        assert!(off_bonus > off_base);

        let stronghold_pos = Position::new(6_350.0, 3_050.0);
        let asteroids = sector_asteroid_nodes(SectorId::AmberBelt);
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::AmberBelt,
                StructureKind::MiningHub,
                Position::new(stronghold_pos.x + 100.0, stronghold_pos.y),
                &[],
                &[],
                &asteroids,
                Some(stronghold_pos),
            ),
            Err(OutpostPlacementError::TooCloseToStronghold)
        );
        // Stronghold footprint remains reserved unconditionally even when active_stronghold_pos is None
        assert_eq!(
            can_place_outpost_structure_with_stronghold(
                SectorId::AmberBelt,
                StructureKind::MiningHub,
                Position::new(stronghold_pos.x + 100.0, stronghold_pos.y),
                &[],
                &[],
                &asteroids,
                None,
            ),
            Err(OutpostPlacementError::TooCloseToStronghold)
        );

        // Fractional off-screen ore carryover over 12 x 5s ticks matches a single 60s calculation
        let mut total_stepped = 0u32;
        let mut remainder = 0.0_f32;
        for _ in 0..12 {
            let (ore, next_rem) = step_offscreen_ore_yield_with_bonus(
                5.0,
                1,
                AsteroidGrade::Standard,
                1.25,
                remainder,
            );
            total_stepped += ore;
            remainder = next_rem;
        }
        let continuous_60 =
            calculate_offscreen_ore_yield_with_bonus(60.0, 1, AsteroidGrade::Standard, 1.25);
        assert_eq!(total_stepped, continuous_60);
        assert!(
            hub_ore_per_minute_with_bonus(1, AsteroidGrade::Rich, 1.25)
                > hub_ore_per_minute_with_bonus(1, AsteroidGrade::Rich, 1.0)
        );
    }

    #[test]
    fn orphaned_factory_zero_parent_hub_id_is_never_powered() {
        assert!(!factory_has_power(0, &[1]));
        assert!(!factory_has_power(0, &[1, 2, 3]));
        assert!(factory_has_power(1, &[1, 2]));
    }

    #[test]
    fn f64_clock_catchup_remains_exact_past_f32_stagnation_threshold() {
        // In f32, 524_288.0 + (1.0 / 60.0) == 524_288.0 (complete clock freeze).
        // With f64 timestamps, 300 ticks at 60 Hz advances by exactly 5.0 seconds.
        let last_elapsed: f64 = 524_288.0;
        let dt_60hz: f64 = 1.0 / 60.0;
        let mut now_elapsed = last_elapsed;
        for _ in 0..300 {
            now_elapsed += dt_60hz;
        }
        let delta_secs = (now_elapsed - last_elapsed).max(0.0) as f32;
        assert!(
            (delta_secs - 5.0).abs() < 1e-5,
            "Expected exact 5.0s catch-up past 524_288.0s, got {delta_secs}"
        );

        let (ore_high_clock, rem_high) =
            step_offscreen_ore_yield_with_bonus(delta_secs, 2, AsteroidGrade::Rich, 1.0, 0.0);
        let (ore_zero_clock, rem_zero) =
            step_offscreen_ore_yield_with_bonus(5.0, 2, AsteroidGrade::Rich, 1.0, 0.0);
        assert!(ore_high_clock > 0);
        assert_eq!(ore_high_clock, ore_zero_clock);
        assert!((rem_high - rem_zero).abs() < 1e-4);
    }
}
