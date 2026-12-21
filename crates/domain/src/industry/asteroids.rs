//! Asteroid node definitions, deterministic per-sector layouts, and ore yield / off-screen
//! catch-up formulas.

use serde::{Deserialize, Serialize};

use crate::math::distance;
use crate::models::Position;
use crate::sector::SectorId;

use super::{
    AsteroidGrade, MINING_BOT_BASE_MINE_DURATION_SECS, OFFSCREEN_CATCHUP_MAX_SECS,
    mining_hub_tier_stats,
};

/// Estimated average round-trip flight time (seconds) for off-screen production modeling.
const OFFSCREEN_ESTIMATED_TRANSIT_SECS: f32 = 2.2;

/// Deterministic definition of a harvestable Asteroid Resource Node in an open sector.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AsteroidNodeDef {
    pub id: u32,
    pub position: Position,
    pub radius: f32,
    pub grade: AsteroidGrade,
    pub max_ore_reserve: u32,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::industry::OUTPOST_JUMP_GATE_CLEARANCE;
    use crate::sector::sector_definition;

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

        // Stronghold liberation +25% ore bonus & fractional carryover parity
        let base_trip = mining_trip_ore_yield(1, AsteroidGrade::Rich);
        let bonus_trip = mining_trip_ore_yield_with_bonus(1, AsteroidGrade::Rich, 1.25);
        assert!(bonus_trip > base_trip);
        let off_base = calculate_offscreen_ore_yield_with_bonus(60.0, 1, AsteroidGrade::Rich, 1.0);
        let off_bonus =
            calculate_offscreen_ore_yield_with_bonus(60.0, 1, AsteroidGrade::Rich, 1.25);
        assert!(off_bonus > off_base);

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
