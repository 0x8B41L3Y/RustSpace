//! Contested-sector raid threat rates, raid wave builders, and persistent sector/raid snapshots.

use serde::{Deserialize, Serialize};

use crate::fleet::{SavedGarrisonUnit, SectorSweepOrder};
use crate::models::{AlienType, Position};
use crate::save::SavedFleetUnit;
use crate::sector::SectorId;

use super::{ForgeRecipe, ShipyardOutputMode, ShipyardRecipe, StructureKind};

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
}
