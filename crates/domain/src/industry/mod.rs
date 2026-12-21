//! Pure Rust sector industry definitions: Asteroid Resource Nodes, Mining Hubs,
//! open-sector Defense Turret placement validation, and persistent sector outpost snapshots.
//!
//! Zero `bevy` dependencies.

mod asteroids;
mod factories;
mod placement;
mod raids;

pub use asteroids::{
    AsteroidNodeDef, best_asteroid_grade_near, calculate_offscreen_ore_yield_with_bonus,
    hub_ore_per_minute_with_bonus, hub_ore_per_second_with_bonus, mining_duration_secs,
    mining_trip_ore_yield, mining_trip_ore_yield_with_bonus, sector_asteroid_nodes,
    step_offscreen_ore_yield_with_bonus,
};
pub use factories::{
    ALL_FORGE_RECIPES, ALL_SHIPYARD_RECIPES, FactoryCycleInput, FactoryCycleStep, FactoryStats,
    ForgeRecipe, MiningHubTierStats, MiningHubUpgradeCost, ShipyardOutputMode, ShipyardRecipe,
    StructureStats, calculate_structure_repair_cost, factory_has_power, factory_stats, hub_bot_cap,
    mining_hub_tier_stats, mining_hub_upgrade_cost, step_factory_cycle, structure_max_pools,
    structure_max_pools_with_mastery, structure_sell_refund, structure_sell_refund_full,
    structure_stats,
};
pub use placement::{
    OutpostPlacementError, can_place_outpost_structure_with_stronghold, sector_supports_outposts,
};
pub use raids::{
    MAX_OFFSCREEN_RAID_POWER, MAX_OFFSCREEN_RAIDERS, RaidWavePlan, SavedOffscreenRaid,
    SavedSectorRaidState, SavedSectorState, SavedSectorStructure, calculate_raid_plan,
    sector_is_contested_for_raids, sector_raid_threat_rate,
};

use serde::{Deserialize, Serialize};

use crate::defense::{TURRET_MIN_SPACING, TURRET_SELL_REFUND_RATIO, TurretKind};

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

/// Buildable open-sector outpost structure type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StructureKind {
    MiningHub,
    Turret(TurretKind),
    Factory(FactoryKind),
}
