//! Pure movement logic: keyboard movement, click-to-move, Micro-Warp Dash, and hemisphere flip.

use std::f32::consts::FRAC_PI_2;

use crate::math::{calculate_angle, clamp, distance, normalize_angle, normalize_vector};
use crate::models::{Position, Velocity, WorldBounds};

/// Arrival threshold (in world pixels) for flagship minimap autopilot navigation.
pub const AUTOPILOT_ARRIVAL_RADIUS: f32 = 20.0;

/// Result of a single movement step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MovementResult {
    pub new_pos: Position,
    pub angle: f32,
    pub did_move: bool,
}

/// Clamps a position within [`WorldBounds`].
#[must_use]
pub fn clamp_to_world_bounds(pos: Position, bounds: WorldBounds) -> Position {
    Position::new(
        clamp(pos.x, bounds.min_x, bounds.max_x),
        clamp(pos.y, bounds.min_y, bounds.max_y),
    )
}

/// Computes keyboard-driven movement in Bevy 2D Cartesian space (`+X` right, `+Y` up).
/// Diagonal input is normalized so diagonal speed matches cardinal speed.
#[must_use]
pub fn calculate_keyboard_movement(
    current_pos: Position,
    up: bool,
    down: bool,
    left: bool,
    right: bool,
    speed: f32,
    bounds: Option<WorldBounds>,
) -> MovementResult {
    let raw_dx = (i8::from(right) - i8::from(left)) as f32;
    let raw_dy = (i8::from(up) - i8::from(down)) as f32;

    let dir = normalize_vector(raw_dx, raw_dy);
    if dir.length_sq() == 0.0 || speed <= 0.0 {
        let clamped = bounds.map_or(current_pos, |b| clamp_to_world_bounds(current_pos, b));
        return MovementResult {
            new_pos: clamped,
            angle: 0.0,
            did_move: false,
        };
    }

    let angle = dir.y.atan2(dir.x);
    let candidate = Position::new(current_pos.x + dir.x * speed, current_pos.y + dir.y * speed);
    let new_pos = bounds.map_or(candidate, |b| clamp_to_world_bounds(candidate, b));

    MovementResult {
        new_pos,
        angle,
        did_move: true,
    }
}

/// Computes target/click-driven movement toward `target_pos`, stopping within `threshold`.
#[must_use]
pub fn calculate_movement(
    current_pos: Position,
    target_pos: Position,
    speed: f32,
    threshold: f32,
    bounds: Option<WorldBounds>,
) -> MovementResult {
    let dist = distance(current_pos, target_pos);
    if dist <= threshold {
        let clamped = bounds.map_or(current_pos, |b| clamp_to_world_bounds(current_pos, b));
        return MovementResult {
            new_pos: clamped,
            angle: 0.0,
            did_move: false,
        };
    }

    let angle = calculate_angle(current_pos, target_pos);
    let step = speed.max(0.0).min(dist);
    let candidate = Position::new(
        current_pos.x + angle.cos() * step,
        current_pos.y + angle.sin() * step,
    );
    let new_pos = bounds.map_or(candidate, |b| clamp_to_world_bounds(candidate, b));

    MovementResult {
        new_pos,
        angle,
        did_move: true,
    }
}

/// Returns `true` if `distance(current_pos, target_pos) > threshold`.
#[must_use]
pub fn should_move(current_pos: Position, target_pos: Position, threshold: f32) -> bool {
    distance(current_pos, target_pos) > threshold
}

/// Velocity vector pointing from `current_pos` toward `target_pos` with magnitude `speed`.
#[must_use]
pub fn calculate_velocity(current_pos: Position, target_pos: Position, speed: f32) -> Velocity {
    let angle = calculate_angle(current_pos, target_pos);
    Velocity::new(angle.cos() * speed, angle.sin() * speed)
}

/// Applies an equipment speed multiplier to `base_speed`.
#[must_use]
pub fn apply_speed_modifier(base_speed: f32, speed_multiplier: f32) -> f32 {
    base_speed * speed_multiplier
}

/// Returns the angle in radians from `current_pos` to `target_pos`.
#[must_use]
pub fn calculate_facing_angle(current_pos: Position, target_pos: Position) -> f32 {
    calculate_angle(current_pos, target_pos)
}

/// Adds `velocity` to `current_pos`.
#[must_use]
pub fn apply_velocity(current_pos: Position, velocity: Velocity) -> Position {
    Position::new(current_pos.x + velocity.dx, current_pos.y + velocity.dy)
}

/// Distance from `current_pos` to `target_pos`.
#[must_use]
pub fn distance_to_target(current_pos: Position, target_pos: Position) -> f32 {
    distance(current_pos, target_pos)
}

/// Checks whether the Micro-Warp Dash cooldown has elapsed.
#[must_use]
pub fn can_dash(current_time_ms: f32, last_dash_time_ms: f32, cooldown_ms: f32) -> bool {
    (current_time_ms - last_dash_time_ms) >= cooldown_ms
}

/// Alias for [`can_dash`].
#[must_use]
pub fn can_use_dash(current_time_ms: f32, last_dash_time_ms: f32, cooldown_ms: f32) -> bool {
    can_dash(current_time_ms, last_dash_time_ms, cooldown_ms)
}

/// Computes the Micro-Warp Dash endpoint along `direction_angle`, clamped to optional world bounds.
#[must_use]
pub fn calculate_dash_endpoint(
    origin: Position,
    direction_angle: f32,
    dash_distance: f32,
    bounds: Option<WorldBounds>,
) -> Position {
    let dist = dash_distance.max(0.0);
    let candidate = Position::new(
        origin.x + direction_angle.cos() * dist,
        origin.y + direction_angle.sin() * dist,
    );
    bounds.map_or(candidate, |b| clamp_to_world_bounds(candidate, b))
}

/// Hemisphere-flip helper: returns `true` when the normalized aim angle points into the left
/// hemisphere (`|angle| > PI / 2`), useful for flipping asymmetric ship sprites horizontally.
#[must_use]
pub fn is_facing_left(aim_angle_rad: f32) -> bool {
    normalize_angle(aim_angle_rad).abs() > FRAC_PI_2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::approximately;
    use std::f32::consts::PI;

    #[test]
    fn keyboard_movement_normalizes_diagonals_and_uses_plus_y_up() {
        let start = Position::new(100.0, 100.0);
        let res = calculate_keyboard_movement(start, true, false, false, true, 10.0, None);
        assert!(res.did_move);
        let moved_dist = distance(start, res.new_pos);
        assert!(approximately(moved_dist, 10.0, 1e-4));
        assert!(res.new_pos.x > start.x);
        assert!(res.new_pos.y > start.y);
    }

    #[test]
    fn keyboard_movement_cancels_opposing_keys_and_clamps_bounds() {
        let bounds = WorldBounds::new(0.0, 200.0, 0.0, 200.0);
        let canceled = calculate_keyboard_movement(
            Position::new(50.0, 50.0),
            true,
            true,
            true,
            true,
            10.0,
            Some(bounds),
        );
        assert!(!canceled.did_move);
        assert_eq!(canceled.new_pos, Position::new(50.0, 50.0));

        let clamped = calculate_keyboard_movement(
            Position::new(198.0, 2.0),
            false,
            true,
            false,
            true,
            10.0,
            Some(bounds),
        );
        assert!(clamped.did_move);
        assert_eq!(clamped.new_pos, Position::new(200.0, 0.0));
    }

    #[test]
    fn target_movement_stops_within_threshold() {
        let start = Position::new(100.0, 100.0);
        let near = Position::new(120.0, 100.0);
        let res = calculate_movement(start, near, 5.0, 50.0, None);
        assert!(!res.did_move);
        assert_eq!(res.new_pos, start);

        let far = Position::new(200.0, 100.0);
        let moved = calculate_movement(start, far, 5.0, 50.0, None);
        assert!(moved.did_move);
        assert!(approximately(moved.new_pos.x, 105.0, 1e-4));
        assert!(approximately(moved.new_pos.y, 100.0, 1e-4));
    }

    #[test]
    fn micro_warp_dash_respects_cooldown_and_bounds() {
        assert!(!can_dash(2_500.0, 0.0, 3_000.0));
        assert!(can_dash(3_000.0, 0.0, 3_000.0));

        let bounds = WorldBounds::new(0.0, 500.0, 0.0, 500.0);
        let end = calculate_dash_endpoint(Position::new(400.0, 250.0), 0.0, 280.0, Some(bounds));
        assert_eq!(end, Position::new(500.0, 250.0));
    }

    #[test]
    fn hemisphere_flip_handles_pi_wraparound() {
        assert!(!is_facing_left(0.0));
        assert!(!is_facing_left(FRAC_PI_2 - 0.01));
        assert!(!is_facing_left(-FRAC_PI_2 + 0.01));
        assert!(is_facing_left(FRAC_PI_2 + 0.01));
        assert!(is_facing_left(-FRAC_PI_2 - 0.01));
        assert!(is_facing_left(PI));
        assert!(is_facing_left(3.0 * PI));
        assert!(!is_facing_left(2.0 * PI));
    }
}
