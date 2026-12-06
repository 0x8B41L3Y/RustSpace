//! Pure alien spawning logic: weighted type distribution, Juggernaut cap,
//! and base safe-zone exclusion.

use crate::models::{AlienType, Position, Rect, WorldBounds};

/// Validation result for a candidate spawn coordinate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpawnResult {
    pub pos: Position,
    pub is_valid: bool,
}

/// Determines which [`AlienType`] to spawn given current Juggernaut count, cap,
/// initial-spawn priority, and an injectable `random_value` in `[0.0, 1.0)`.
#[must_use]
pub fn determine_alien_type(
    juggernaut_count: usize,
    max_juggernauts: usize,
    is_initial_spawn: bool,
    random_value: f32,
) -> AlienType {
    if is_initial_spawn && juggernaut_count < max_juggernauts {
        return AlienType::Juggernaut;
    }

    let r = random_value.clamp(0.0, 0.999_999);

    if juggernaut_count >= max_juggernauts {
        // 55% Swarmer, 30% Skirmisher, 15% Sniper
        if r < 0.55 {
            AlienType::Swarmer
        } else if r < 0.85 {
            AlienType::Skirmisher
        } else {
            AlienType::Sniper
        }
    } else {
        // 50% Swarmer, 25% Skirmisher, 15% Sniper, 10% Juggernaut
        if r < 0.50 {
            AlienType::Swarmer
        } else if r < 0.75 {
            AlienType::Skirmisher
        } else if r < 0.90 {
            AlienType::Sniper
        } else {
            AlienType::Juggernaut
        }
    }
}

/// Returns `true` if `pos` is inside `area`.
#[must_use]
pub fn is_in_area(pos: Position, area: Rect) -> bool {
    area.contains(pos)
}

/// Returns `true` if `pos` does not fall inside any excluded rectangle (e.g., base safe zone).
#[must_use]
pub fn is_valid_spawn_position(pos: Position, excluded_areas: &[Rect]) -> bool {
    !excluded_areas.iter().any(|area| area.contains(pos))
}

/// Returns `true` if another Juggernaut (advanced boss-tier alien) is allowed to respawn.
#[must_use]
pub const fn should_respawn_advanced(juggernaut_count: usize, max_juggernauts: usize) -> bool {
    juggernaut_count < max_juggernauts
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

/// Computes the base safe-zone rectangle in the bottom-right corner using Bevy 2D coordinates
/// (`+X` right, `+Y` up; `y = 0` is the bottom edge).
#[must_use]
pub const fn calculate_base_area(
    world_width: f32,
    _world_height: f32,
    base_width: f32,
    base_height: f32,
    margin_right: f32,
    margin_bottom: f32,
) -> Rect {
    Rect::new(
        world_width - margin_right - base_width,
        margin_bottom,
        base_width,
        base_height,
    )
}

/// Returns `true` if `alien_type` is the boss-tier advanced alien (`Juggernaut`).
#[must_use]
pub const fn is_advanced_alien(alien_type: AlienType) -> bool {
    matches!(alien_type, AlienType::Juggernaut)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{BASE_SAFE_ZONE, WORLD_BOUNDS, WORLD_HEIGHT, WORLD_WIDTH};

    #[test]
    fn determine_alien_type_respects_initial_spawn_and_juggernaut_cap() {
        assert_eq!(determine_alien_type(0, 2, true, 0.0), AlienType::Juggernaut);
        assert_eq!(determine_alien_type(2, 2, true, 0.99), AlienType::Sniper);
        assert_eq!(
            determine_alien_type(1, 2, false, 0.95),
            AlienType::Juggernaut
        );
        assert_eq!(determine_alien_type(2, 2, false, 0.95), AlienType::Sniper);
        assert_eq!(determine_alien_type(2, 2, false, 0.10), AlienType::Swarmer);
        assert_eq!(
            determine_alien_type(2, 2, false, 0.70),
            AlienType::Skirmisher
        );
    }

    #[test]
    fn spawn_validation_excludes_base_safe_zone_and_out_of_bounds() {
        let base = calculate_base_area(WORLD_WIDTH, WORLD_HEIGHT, 800.0, 600.0, 100.0, 100.0);
        assert_eq!(base, BASE_SAFE_ZONE);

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
