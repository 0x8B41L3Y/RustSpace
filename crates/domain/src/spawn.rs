//! Pure alien spawning logic: coordinated tactical squads, sector cap enforcement,
//! and base safe-zone exclusion.

use std::f32::consts::TAU;

use crate::models::{AlienType, Position, Rect, WorldBounds};
use crate::sector::SectorId;

/// Shared squad aggro radius (`900px`) in Amber Belt and Crimson Rift.
pub const SQUAD_SHARED_AGGRO_RANGE: f32 = 900.0;

/// Validation result for a candidate spawn coordinate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpawnResult {
    pub pos: Position,
    pub is_valid: bool,
}

/// Tactical enemy squad archetypes spawned in contested/deep sectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SquadKind {
    /// `1` Juggernaut + `1` Aegis Weaver + `2–3` Swarmers.
    AssaultPack,
    /// `2` Snipers + `1` Sapper + `1` Skirmisher.
    AmbushPack,
    /// `1` Hive Carrier + `2` Skirmishers.
    CarrierWing,
    /// `3` Swarmers + `2` Skirmishers.
    RaiderPack,
}

/// Returns `true` when `sector` spawns coordinated squads instead of loose solo/pair enemies.
#[must_use]
pub const fn sector_uses_squads(sector: SectorId) -> bool {
    matches!(sector, SectorId::AmberBelt | SectorId::CrimsonRift)
}

/// Parameters for selecting a tactical squad composition via [`choose_sector_squad`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectorSquadRequest {
    pub sector: SectorId,
    pub remaining_slots: usize,
    pub juggernauts: usize,
    pub max_juggernauts: usize,
    pub carriers: usize,
    pub max_carriers: usize,
    pub roll: f32,
    pub extra_swarmer_roll: f32,
}

/// Selects a tactical squad composition respecting `remaining_slots`, `max_juggernauts`, and `max_carriers`.
#[must_use]
pub fn choose_sector_squad(req: SectorSquadRequest) -> Vec<AlienType> {
    let SectorSquadRequest {
        sector,
        remaining_slots,
        juggernauts,
        max_juggernauts,
        carriers,
        max_carriers,
        roll,
        extra_swarmer_roll,
    } = req;
    if remaining_slots == 0 {
        return Vec::new();
    }

    let r = roll.clamp(0.0, 0.999_999);
    let can_jugg = juggernauts < max_juggernauts && remaining_slots >= 4;
    let can_carrier = carriers < max_carriers && remaining_slots >= 3;

    let kind = match sector {
        SectorId::AmberBelt | SectorId::CrimsonRift => {
            if can_jugg && r < 0.28 {
                SquadKind::AssaultPack
            } else if can_carrier && r < 0.50 {
                SquadKind::CarrierWing
            } else if remaining_slots >= 4 && r < 0.76 {
                SquadKind::AmbushPack
            } else {
                SquadKind::RaiderPack
            }
        }
        SectorId::FrontierBay | SectorId::DefenseGate => SquadKind::RaiderPack,
    };

    let mut members = match kind {
        SquadKind::AssaultPack => {
            let mut v = vec![
                AlienType::Juggernaut,
                AlienType::AegisWeaver,
                AlienType::Swarmer,
                AlienType::Swarmer,
            ];
            if extra_swarmer_roll >= 0.5 && remaining_slots >= 5 {
                v.push(AlienType::Swarmer);
            }
            v
        }
        SquadKind::AmbushPack => vec![
            AlienType::Sniper,
            AlienType::Sniper,
            AlienType::Sapper,
            AlienType::Skirmisher,
        ],
        SquadKind::CarrierWing => vec![
            AlienType::HiveCarrier,
            AlienType::Skirmisher,
            AlienType::Skirmisher,
        ],
        SquadKind::RaiderPack => vec![
            AlienType::Swarmer,
            AlienType::Swarmer,
            AlienType::Swarmer,
            AlienType::Skirmisher,
            AlienType::Skirmisher,
        ],
    };

    if members.len() > remaining_slots {
        members.truncate(remaining_slots);
    }
    members
}

/// Computes a clean formation offset around a squad anchor for member `index` of `total`.
#[must_use]
pub fn calculate_squad_member_offset(index: usize, total: usize, radius: f32) -> Position {
    if index == 0 || total <= 1 {
        return Position::ZERO;
    }
    let ring_count = (total - 1) as f32;
    let angle = ((index - 1) as f32 / ring_count) * TAU;
    Position::new(angle.cos() * radius, angle.sin() * radius)
}

/// Returns `true` if `pos` does not fall inside any excluded rectangle (e.g., base safe zone).
#[must_use]
pub fn is_valid_spawn_position(pos: Position, excluded_areas: &[Rect]) -> bool {
    !excluded_areas.iter().any(|area| area.contains(pos))
}

/// Maps normalized random values `random_x`, `random_y` in `[0.0, 1.0]` into `world_bounds`.
#[must_use]
pub fn generate_random_position(
    world_bounds: WorldBounds,
    random_x: f32,
    random_y: f32,
) -> Position {
    let rx = random_x.clamp(0.0, 1.0);
    let ry = random_y.clamp(0.0, 1.0);
    Position::new(
        world_bounds.min_x + rx * (world_bounds.max_x - world_bounds.min_x),
        world_bounds.min_y + ry * (world_bounds.max_y - world_bounds.min_y),
    )
}

/// Validates that `pos` is inside `world_bounds` and outside all `excluded_areas`.
#[must_use]
pub fn validate_spawn_position(
    pos: Position,
    world_bounds: WorldBounds,
    excluded_areas: &[Rect],
) -> SpawnResult {
    let is_valid = world_bounds.contains(pos) && is_valid_spawn_position(pos, excluded_areas);
    SpawnResult { pos, is_valid }
}

/// Returns `true` if `alien_type` is the boss-tier advanced alien (`Juggernaut`).
#[must_use]
pub const fn is_advanced_alien(alien_type: AlienType) -> bool {
    matches!(alien_type, AlienType::Juggernaut)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{BASE_SAFE_ZONE, WORLD_BOUNDS};

    #[test]
    fn squad_selection_respects_caps_and_remaining_slots() {
        assert!(!sector_uses_squads(SectorId::FrontierBay));
        assert!(sector_uses_squads(SectorId::AmberBelt));
        assert!(sector_uses_squads(SectorId::CrimsonRift));

        let assault = choose_sector_squad(SectorSquadRequest {
            sector: SectorId::AmberBelt,
            remaining_slots: 5,
            juggernauts: 0,
            max_juggernauts: 1,
            carriers: 0,
            max_carriers: 1,
            roll: 0.1,
            extra_swarmer_roll: 0.8,
        });
        assert_eq!(assault.len(), 5);
        assert_eq!(assault[0], AlienType::Juggernaut);
        assert_eq!(assault[1], AlienType::AegisWeaver);

        // At Juggernaut cap, must not spawn another Juggernaut
        let capped = choose_sector_squad(SectorSquadRequest {
            sector: SectorId::AmberBelt,
            remaining_slots: 5,
            juggernauts: 1,
            max_juggernauts: 1,
            carriers: 0,
            max_carriers: 1,
            roll: 0.1,
            extra_swarmer_roll: 0.8,
        });
        assert!(!capped.contains(&AlienType::Juggernaut));

        // Final 2-slot top-off must never exceed remaining_slots or spawn capped heavies
        let topoff = choose_sector_squad(SectorSquadRequest {
            sector: SectorId::AmberBelt,
            remaining_slots: 2,
            juggernauts: 0,
            max_juggernauts: 1,
            carriers: 0,
            max_carriers: 1,
            roll: 0.1,
            extra_swarmer_roll: 0.8,
        });
        assert_eq!(topoff.len(), 2);
        assert!(!topoff.contains(&AlienType::Juggernaut));
        assert!(!topoff.contains(&AlienType::HiveCarrier));
    }

    #[test]
    fn spawn_validation_excludes_base_safe_zone_and_out_of_bounds() {
        let base = BASE_SAFE_ZONE;

        let inside_base = validate_spawn_position(base.center(), WORLD_BOUNDS, &[base]);
        assert!(!inside_base.is_valid);

        let outside_world =
            validate_spawn_position(Position::new(-10.0, 500.0), WORLD_BOUNDS, &[base]);
        assert!(!outside_world.is_valid);

        let valid = validate_spawn_position(Position::new(1000.0, 1000.0), WORLD_BOUNDS, &[base]);
        assert!(valid.is_valid);
    }

    #[test]
    fn is_advanced_alien_identifies_juggernaut_only() {
        assert!(is_advanced_alien(AlienType::Juggernaut));
        assert!(!is_advanced_alien(AlienType::Swarmer));
        assert!(!is_advanced_alien(AlienType::Skirmisher));
        assert!(!is_advanced_alien(AlienType::Sniper));
    }
}
