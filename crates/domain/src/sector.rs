//! Multi-sector universe definitions, Jump Gate topology, and sector-weighted enemy spawn tables.

use serde::{Deserialize, Serialize};

use crate::config::{BASE_SAFE_ZONE, WORLD_BOUNDS};
use crate::defense::DEFENSE_ARENA_BOUNDS;
use crate::models::{AlienType, Position, Rect, WorldBounds};

/// Identifier for each connected sector in the universe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SectorId {
    #[default]
    FrontierBay,
    AmberBelt,
    CrimsonRift,
    DefenseGate,
}

impl SectorId {
    /// Returns all sectors in progression order.
    #[must_use]
    pub const fn all() -> [Self; 4] {
        [
            Self::FrontierBay,
            Self::AmberBelt,
            Self::CrimsonRift,
            Self::DefenseGate,
        ]
    }

    /// 1-based sector number for HUD display.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::FrontierBay => 1,
            Self::AmberBelt => 2,
            Self::CrimsonRift => 3,
            Self::DefenseGate => 4,
        }
    }

    /// Returns the static [`SectorDefinition`] for this sector.
    #[must_use]
    pub fn definition(self) -> SectorDefinition {
        sector_definition(self)
    }
}

/// Definition of a bidirectional Jump Gate connecting two sectors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JumpGateDef {
    pub id: &'static str,
    pub position: Position,
    pub destination: SectorId,
    pub arrival_position: Position,
    pub label: &'static str,
}

/// Complete configuration for a single sector.
#[derive(Debug, Clone, PartialEq)]
pub struct SectorDefinition {
    pub id: SectorId,
    pub name: &'static str,
    pub subtitle: &'static str,
    pub world_bounds: WorldBounds,
    pub safe_zone: Option<Rect>,
    pub credit_multiplier: f32,
    pub scrap_multiplier: f32,
    pub alien_cap: usize,
    pub max_juggernauts: usize,
    pub max_carriers: usize,
    pub bonus_box_cap: usize,
    pub jump_gates: Vec<JumpGateDef>,
}

/// Top-left Jump Gate anchor (Bevy 2D `+Y` up).
const TOP_LEFT_GATE_POS: Position = Position::new(650.0, 3_350.0);
/// Arrival point slightly inward from the top-left Jump Gate.
const TOP_LEFT_ARRIVAL_POS: Position = Position::new(830.0, 3_180.0);

/// Bottom-right Jump Gate anchor for Sectors 2 & 3 (no Base Safe Zone).
const BOTTOM_RIGHT_GATE_POS: Position = Position::new(7_300.0, 650.0);
/// Arrival point slightly inward from the bottom-right Jump Gate.
const BOTTOM_RIGHT_ARRIVAL_POS: Position = Position::new(7_120.0, 820.0);

/// Top-right Galaxy Defense Gate anchor in Frontier Bay.
const TOP_RIGHT_DEFENSE_GATE_POS: Position = Position::new(7_350.0, 3_350.0);
/// Arrival point slightly inward from Frontier Bay's Galaxy Defense Gate.
const TOP_RIGHT_DEFENSE_ARRIVAL_POS: Position = Position::new(7_160.0, 3_180.0);

/// Return Jump Gate inside the Defense Gate arena (south of central Warp Core).
const DEFENSE_RETURN_GATE_POS: Position = Position::new(1_600.0, 920.0);
/// Arrival point inside the Defense Gate arena (between Core and return gate).
const DEFENSE_ARRIVAL_POS: Position = Position::new(1_600.0, 1_040.0);

/// Returns the full [`SectorDefinition`] for `sector`.
#[must_use]
pub fn sector_definition(sector: SectorId) -> SectorDefinition {
    match sector {
        SectorId::FrontierBay => SectorDefinition {
            id: SectorId::FrontierBay,
            name: "Frontier Bay",
            subtitle: "Safe Hub",
            world_bounds: WORLD_BOUNDS,
            safe_zone: Some(BASE_SAFE_ZONE),
            credit_multiplier: 1.0,
            scrap_multiplier: 1.0,
            alien_cap: 18,
            max_juggernauts: 0,
            max_carriers: 0,
            bonus_box_cap: 14,
            jump_gates: vec![
                JumpGateDef {
                    id: "gate_frontier_to_amber",
                    position: TOP_LEFT_GATE_POS,
                    destination: SectorId::AmberBelt,
                    arrival_position: BOTTOM_RIGHT_ARRIVAL_POS,
                    label: "WARP TO AMBER BELT",
                },
                JumpGateDef {
                    id: "gate_frontier_to_defense",
                    position: TOP_RIGHT_DEFENSE_GATE_POS,
                    destination: SectorId::DefenseGate,
                    arrival_position: DEFENSE_ARRIVAL_POS,
                    label: "GALAXY DEFENSE GATE",
                },
            ],
        },
        SectorId::AmberBelt => SectorDefinition {
            id: SectorId::AmberBelt,
            name: "Amber Belt",
            subtitle: "Contested Mining Zone",
            world_bounds: WORLD_BOUNDS,
            safe_zone: None,
            credit_multiplier: 1.4,
            scrap_multiplier: 2.0,
            alien_cap: 22,
            max_juggernauts: 1,
            max_carriers: 1,
            bonus_box_cap: 16,
            jump_gates: vec![
                JumpGateDef {
                    id: "gate_amber_to_frontier",
                    position: BOTTOM_RIGHT_GATE_POS,
                    destination: SectorId::FrontierBay,
                    arrival_position: TOP_LEFT_ARRIVAL_POS,
                    label: "WARP TO FRONTIER BAY",
                },
                JumpGateDef {
                    id: "gate_amber_to_crimson",
                    position: TOP_LEFT_GATE_POS,
                    destination: SectorId::CrimsonRift,
                    arrival_position: BOTTOM_RIGHT_ARRIVAL_POS,
                    label: "WARP TO CRIMSON RIFT",
                },
            ],
        },
        SectorId::CrimsonRift => SectorDefinition {
            id: SectorId::CrimsonRift,
            name: "Crimson Rift",
            subtitle: "High-Risk Deep Space",
            world_bounds: WORLD_BOUNDS,
            safe_zone: None,
            credit_multiplier: 2.0,
            scrap_multiplier: 2.5,
            alien_cap: 26,
            max_juggernauts: 3,
            max_carriers: 2,
            bonus_box_cap: 18,
            jump_gates: vec![JumpGateDef {
                id: "gate_crimson_to_amber",
                position: BOTTOM_RIGHT_GATE_POS,
                destination: SectorId::AmberBelt,
                arrival_position: TOP_LEFT_ARRIVAL_POS,
                label: "WARP TO AMBER BELT",
            }],
        },
        SectorId::DefenseGate => SectorDefinition {
            id: SectorId::DefenseGate,
            name: "Galaxy Defense Gate",
            subtitle: "Tower Defense Arena",
            world_bounds: DEFENSE_ARENA_BOUNDS,
            safe_zone: None,
            credit_multiplier: 1.5,
            scrap_multiplier: 1.5,
            alien_cap: 0,
            max_juggernauts: 4,
            max_carriers: 2,
            bonus_box_cap: 0,
            jump_gates: vec![JumpGateDef {
                id: "gate_defense_to_frontier",
                position: DEFENSE_RETURN_GATE_POS,
                destination: SectorId::FrontierBay,
                arrival_position: TOP_RIGHT_DEFENSE_ARRIVAL_POS,
                label: "RETURN TO FRONTIER BAY",
            }],
        },
    }
}

/// Determines which [`AlienType`] to spawn in `sector` given live `juggernaut_count`
/// and a uniform `random_value` in `[0.0, 1.0)`.
#[must_use]
pub fn determine_sector_alien_type(
    sector: SectorId,
    juggernaut_count: usize,
    random_value: f32,
) -> AlienType {
    determine_sector_alien_type_with_caps(sector, juggernaut_count, 0, random_value)
}

/// Determines which [`AlienType`] to spawn in `sector` given both live `juggernaut_count`
/// and `carrier_count`, plus a uniform `random_value` in `[0.0, 1.0)`.
#[must_use]
pub fn determine_sector_alien_type_with_caps(
    sector: SectorId,
    juggernaut_count: usize,
    carrier_count: usize,
    random_value: f32,
) -> AlienType {
    let r = random_value.clamp(0.0, 0.999_999);
    let def = sector_definition(sector);
    let can_spawn_jugg = juggernaut_count < def.max_juggernauts;
    let can_spawn_carrier = carrier_count < def.max_carriers;

    match sector {
        SectorId::FrontierBay => {
            // Safe Hub: Swarmer (55%), Skirmisher (33%), occasional Sapper (12%).
            // Zero Juggernauts, HiveCarriers, or AegisWeavers.
            if r < 0.55 {
                AlienType::Swarmer
            } else if r < 0.88 {
                AlienType::Skirmisher
            } else {
                AlienType::Sapper
            }
        }
        SectorId::AmberBelt => {
            // Contested Mining Zone: Swarmer, Skirmisher, Sniper, Sapper, AegisWeaver,
            // plus up to 1 Juggernaut and 1 HiveCarrier.
            if r >= 0.92 && can_spawn_jugg {
                return AlienType::Juggernaut;
            }
            if (0.84..0.92).contains(&r) && can_spawn_carrier {
                return AlienType::HiveCarrier;
            }
            if r < 0.28 {
                AlienType::Swarmer
            } else if r < 0.52 {
                AlienType::Skirmisher
            } else if r < 0.68 {
                AlienType::Sniper
            } else if r < 0.80 {
                AlienType::Sapper
            } else {
                AlienType::AegisWeaver
            }
        }
        SectorId::CrimsonRift => {
            // High-Risk Deep Space: heavy Skirmisher, Sniper, Sapper, AegisWeaver,
            // plus up to 3 Juggernauts and 2 HiveCarriers.
            if r >= 0.88 && can_spawn_jugg {
                return AlienType::Juggernaut;
            }
            if (0.78..0.88).contains(&r) && can_spawn_carrier {
                return AlienType::HiveCarrier;
            }
            if r < 0.26 {
                AlienType::Skirmisher
            } else if r < 0.50 {
                AlienType::Sniper
            } else if r < 0.66 {
                AlienType::Sapper
            } else {
                AlienType::AegisWeaver
            }
        }
        SectorId::DefenseGate => {
            if r < 0.50 {
                AlienType::Swarmer
            } else {
                AlienType::Skirmisher
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontier_bay_spawns_only_swarmer_skirmisher_and_sapper() {
        for i in 0..100 {
            let r = i as f32 / 100.0;
            let ty = determine_sector_alien_type(SectorId::FrontierBay, 0, r);
            assert!(
                matches!(
                    ty,
                    AlienType::Swarmer | AlienType::Skirmisher | AlienType::Sapper
                ),
                "unexpected alien type {ty:?} in FrontierBay for r={r}"
            );
        }
    }

    #[test]
    fn amber_belt_and_crimson_rift_respect_juggernaut_and_carrier_caps() {
        assert_eq!(
            determine_sector_alien_type_with_caps(SectorId::AmberBelt, 0, 0, 0.95),
            AlienType::Juggernaut
        );
        assert_eq!(
            determine_sector_alien_type_with_caps(SectorId::AmberBelt, 1, 0, 0.95),
            AlienType::AegisWeaver
        );
        assert_eq!(
            determine_sector_alien_type_with_caps(SectorId::AmberBelt, 0, 0, 0.88),
            AlienType::HiveCarrier
        );
        assert_eq!(
            determine_sector_alien_type_with_caps(SectorId::AmberBelt, 0, 1, 0.88),
            AlienType::AegisWeaver
        );

        assert_eq!(
            determine_sector_alien_type_with_caps(SectorId::CrimsonRift, 2, 0, 0.90),
            AlienType::Juggernaut
        );
        assert_eq!(
            determine_sector_alien_type_with_caps(SectorId::CrimsonRift, 3, 0, 0.90),
            AlienType::AegisWeaver
        );
        assert_eq!(
            determine_sector_alien_type_with_caps(SectorId::CrimsonRift, 0, 1, 0.82),
            AlienType::HiveCarrier
        );
        assert_eq!(
            determine_sector_alien_type_with_caps(SectorId::CrimsonRift, 0, 2, 0.82),
            AlienType::AegisWeaver
        );
    }

    #[test]
    fn jump_gates_are_symmetric_and_within_world_bounds_outside_safe_zone() {
        for sector in SectorId::all() {
            let def = sector_definition(sector);
            for gate in &def.jump_gates {
                assert!(
                    def.world_bounds.contains(gate.position),
                    "gate {} out of bounds",
                    gate.id
                );
                if let Some(sz) = def.safe_zone {
                    assert!(
                        !sz.contains(gate.position),
                        "gate {} overlaps safe zone",
                        gate.id
                    );
                }

                let dest_def = sector_definition(gate.destination);
                assert!(
                    dest_def.world_bounds.contains(gate.arrival_position),
                    "arrival for {} out of dest bounds",
                    gate.id
                );
                if let Some(dest_sz) = dest_def.safe_zone {
                    assert!(
                        !dest_sz.contains(gate.arrival_position),
                        "arrival for {} overlaps dest safe zone",
                        gate.id
                    );
                }

                // Every gate must have a matching return gate in its destination sector
                let has_return = dest_def
                    .jump_gates
                    .iter()
                    .any(|ret| ret.destination == sector);
                assert!(
                    has_return,
                    "sector {:?} lacks return gate to {:?}",
                    gate.destination, sector
                );
            }
        }
    }

    #[test]
    fn sector_definitions_match_expected_progression_scaling() {
        let s1 = sector_definition(SectorId::FrontierBay);
        let s2 = sector_definition(SectorId::AmberBelt);
        let s3 = sector_definition(SectorId::CrimsonRift);

        assert!(s1.safe_zone.is_some());
        assert!(s2.safe_zone.is_none());
        assert!(s3.safe_zone.is_none());

        assert_eq!(s1.alien_cap, 18);
        assert_eq!(s2.alien_cap, 22);
        assert_eq!(s3.alien_cap, 26);

        assert_eq!(s1.max_juggernauts, 0);
        assert_eq!(s2.max_juggernauts, 1);
        assert_eq!(s3.max_juggernauts, 3);

        assert_eq!(s1.bonus_box_cap, 14);
        assert_eq!(s2.bonus_box_cap, 16);
        assert_eq!(s3.bonus_box_cap, 18);
    }
}
