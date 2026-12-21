//! Pure open-sector outpost placement validation rules.

use crate::math::distance;
use crate::models::Position;
use crate::sector::{SectorId, sector_definition};

use super::{
    AsteroidNodeDef, FACTORY_MIN_SPACING, MINING_HUB_MAX_ASTEROID_DIST, MINING_HUB_MIN_SPACING,
    MINING_HUB_TETHER_RADIUS, MINING_HUB_TURRET_PERIMETER_RADIUS, OUTPOST_JUMP_GATE_CLEARANCE,
    OUTPOST_STRUCTURE_MIN_SPACING, OUTPOST_WORLD_MARGIN, StructureKind,
};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BASE_SAFE_ZONE;
    use crate::defense::TurretKind;
    use crate::industry::{FactoryKind, sector_asteroid_nodes};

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
    fn factory_and_stronghold_placement_rules_match_spec() {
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

        // Stronghold placement exclusion check
        let stronghold_pos = Position::new(6_350.0, 3_050.0);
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
    }
}
