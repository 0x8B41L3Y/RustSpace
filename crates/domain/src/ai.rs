//! Pure alien AI behavior: detection, safe-zone retreat, chase velocity,
//! tangential orbit/strafing for Skirmisher & Sniper, and shooting checks.

use crate::math::{calculate_angle, distance, normalize_vector};
use crate::models::{AlienBehavior, Position, Rect, Velocity};

/// High-level AI evaluation output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlienAiResult {
    pub behavior: AlienBehavior,
    pub chase_velocity: Option<Velocity>,
    pub should_shoot: bool,
}

/// Determines alien behavior based on player distance and safe-zone status.
/// Aliens always retreat to [`AlienBehavior::Wandering`] when the player is inside the base safe zone.
#[must_use]
pub fn determine_alien_behavior(
    alien_pos: Position,
    player_pos: Position,
    detection_range: f32,
    player_in_base: bool,
    _current_behavior: AlienBehavior,
) -> AlienAiResult {
    if player_in_base {
        return AlienAiResult {
            behavior: AlienBehavior::Wandering,
            chase_velocity: None,
            should_shoot: false,
        };
    }

    if distance(alien_pos, player_pos) <= detection_range {
        return AlienAiResult {
            behavior: AlienBehavior::Chasing,
            chase_velocity: None,
            should_shoot: false,
        };
    }

    AlienAiResult {
        behavior: AlienBehavior::Wandering,
        chase_velocity: None,
        should_shoot: false,
    }
}

/// Returns `true` if `current_behavior != new_behavior`.
#[must_use]
pub const fn should_transition_behavior(
    current_behavior: AlienBehavior,
    new_behavior: AlienBehavior,
) -> bool {
    !matches!(
        (current_behavior, new_behavior),
        (AlienBehavior::Chasing, AlienBehavior::Chasing)
            | (AlienBehavior::Wandering, AlienBehavior::Wandering)
    )
}

/// Computes direct chase velocity from `alien_pos` toward `player_pos`.
#[must_use]
pub fn calculate_chase_velocity(
    alien_pos: Position,
    player_pos: Position,
    chase_speed: f32,
) -> Velocity {
    let dir = normalize_vector(player_pos.x - alien_pos.x, player_pos.y - alien_pos.y);
    if dir.length_sq() == 0.0 || chase_speed <= 0.0 {
        return Velocity::ZERO;
    }
    Velocity::new(dir.x * chase_speed, dir.y * chase_speed)
}

/// Computes tangential strafing / orbiting velocity around `preferred_range` (used by
/// `Skirmisher` and `Sniper` archetypes):
/// - Too far (`dist > preferred_range + tolerance`): closes in while strafing.
/// - Too close (`dist < preferred_range - tolerance`): kites away while strafing.
/// - Within band: pure tangential orbit around the player.
///
/// `orbit_direction`: positive for counter-clockwise, negative for clockwise.
#[must_use]
pub fn calculate_strafe_velocity(
    alien_pos: Position,
    player_pos: Position,
    preferred_range: f32,
    speed: f32,
    orbit_direction: f32,
    range_tolerance: f32,
) -> Velocity {
    if speed <= 0.0 {
        return Velocity::ZERO;
    }

    let dx = player_pos.x - alien_pos.x;
    let dy = player_pos.y - alien_pos.y;
    let dist = (dx * dx + dy * dy).sqrt();
    let orbit_sign = if orbit_direction < 0.0 { -1.0 } else { 1.0 };

    if dist <= f32::EPSILON {
        return Velocity::new(orbit_sign * speed, 0.0);
    }

    // Unit vector from alien toward player
    let rx = dx / dist;
    let ry = dy / dist;

    // Perpendicular tangent vector (CCW when orbit_sign > 0)
    let tx = -ry * orbit_sign;
    let ty = rx * orbit_sign;

    let tol = range_tolerance.max(0.0);
    let radial_weight = if dist > preferred_range + tol {
        0.75
    } else if dist < preferred_range - tol {
        -0.75
    } else {
        0.0
    };

    let combined = normalize_vector(rx * radial_weight + tx, ry * radial_weight + ty);
    Velocity::new(combined.x * speed, combined.y * speed)
}

/// Returns `true` if the alien can shoot at the player (within `shooting_range` and player not in base).
#[must_use]
pub fn should_alien_shoot(
    alien_pos: Position,
    player_pos: Position,
    shooting_range: f32,
    player_in_base: bool,
) -> bool {
    if player_in_base {
        return false;
    }
    distance(alien_pos, player_pos) <= shooting_range
}

/// Returns `true` if `pos` lies inside `area`.
#[must_use]
pub fn is_position_in_area(pos: Position, area: Rect) -> bool {
    area.contains(pos)
}

/// Distance between `alien_pos` and `player_pos`.
#[must_use]
pub fn distance_to_player(alien_pos: Position, player_pos: Position) -> f32 {
    distance(alien_pos, player_pos)
}

/// Returns `true` if the alien can see the player (within `detection_range` and not in base).
#[must_use]
pub fn can_see_player(
    alien_pos: Position,
    player_pos: Position,
    detection_range: f32,
    player_in_base: bool,
) -> bool {
    !player_in_base && distance(alien_pos, player_pos) <= detection_range
}

/// Helper to compute angle from alien to player.
#[must_use]
pub fn angle_to_player(alien_pos: Position, player_pos: Position) -> f32 {
    calculate_angle(alien_pos, player_pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::approximately;

    #[test]
    fn alien_retreats_to_wandering_when_player_enters_safe_zone() {
        let alien = Position::new(100.0, 100.0);
        let player = Position::new(150.0, 100.0);

        let chase = determine_alien_behavior(alien, player, 800.0, false, AlienBehavior::Wandering);
        assert_eq!(chase.behavior, AlienBehavior::Chasing);
        assert!(should_transition_behavior(
            AlienBehavior::Wandering,
            chase.behavior
        ));

        let retreat = determine_alien_behavior(alien, player, 800.0, true, AlienBehavior::Chasing);
        assert_eq!(retreat.behavior, AlienBehavior::Wandering);
        assert!(!should_alien_shoot(alien, player, 500.0, true));
    }

    #[test]
    fn chase_velocity_handles_same_position_and_normal_direction() {
        assert_eq!(
            calculate_chase_velocity(Position::new(10.0, 10.0), Position::new(10.0, 10.0), 3.0),
            Velocity::ZERO
        );
        let vel = calculate_chase_velocity(Position::new(0.0, 0.0), Position::new(0.0, 100.0), 3.0);
        assert!(approximately(vel.dx, 0.0, 1e-5));
        assert!(approximately(vel.dy, 3.0, 1e-5));
    }

    #[test]
    fn strafe_velocity_orbits_tangentially_at_preferred_range_and_kites_when_too_close() {
        let player = Position::ZERO;
        // Alien at (320, 0), preferred range 320 -> pure tangent (0, +speed) for CCW orbit
        let orbit =
            calculate_strafe_velocity(Position::new(320.0, 0.0), player, 320.0, 3.0, 1.0, 20.0);
        assert!(approximately(orbit.speed(), 3.0, 1e-4));
        assert!(approximately(orbit.dx, 0.0, 1e-4));
        assert!(approximately(orbit.dy, -3.0, 1e-4));

        // Alien too close at (100, 0) -> dx > 0 (moving away from player at origin)
        let kite =
            calculate_strafe_velocity(Position::new(100.0, 0.0), player, 320.0, 3.0, 1.0, 20.0);
        assert!(approximately(kite.speed(), 3.0, 1e-4));
        assert!(kite.dx > 0.0);

        // Alien too far at (600, 0) -> dx < 0 (closing in on player at origin)
        let close_in =
            calculate_strafe_velocity(Position::new(600.0, 0.0), player, 320.0, 3.0, 1.0, 20.0);
        assert!(approximately(close_in.speed(), 3.0, 1e-4));
        assert!(close_in.dx < 0.0);
    }
}
