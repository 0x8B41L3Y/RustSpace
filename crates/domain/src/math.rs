//! Pure mathematical utility functions in `f32` precision.

use std::f32::consts::{PI, TAU};

use crate::models::{Position, Vec2D};

/// Euclidean distance squared between two positions.
#[must_use]
pub fn distance_squared(a: Position, b: Position) -> f32 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    dx * dx + dy * dy
}

/// Euclidean distance between two positions.
#[must_use]
pub fn distance(a: Position, b: Position) -> f32 {
    distance_squared(a, b).sqrt()
}

/// Euclidean distance between two `(x, y)` coordinate pairs.
#[must_use]
pub fn calculate_distance(x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    distance(Position::new(x1, y1), Position::new(x2, y2))
}

/// Angle in radians from `origin` to `target` in Bevy 2D space (`[-PI, PI]`).
#[must_use]
pub fn calculate_angle(origin: Position, target: Position) -> f32 {
    (target.y - origin.y).atan2(target.x - origin.x)
}

/// Normalizes any angle in radians into the canonical range `[-PI, PI]`.
#[must_use]
pub fn normalize_angle(radians: f32) -> f32 {
    let mut a = (radians + PI).rem_euclid(TAU) - PI;
    if a <= -PI {
        a += TAU;
    }
    a
}

/// Shortest signed angular difference from `from` to `to` in `[-PI, PI]`.
#[must_use]
pub fn shortest_angle_diff(from: f32, to: f32) -> f32 {
    normalize_angle(to - from)
}

/// Converts radians to degrees.
#[must_use]
pub fn rad_to_deg(radians: f32) -> f32 {
    radians.to_degrees()
}

/// Converts degrees to radians.
#[must_use]
pub fn deg_to_rad(degrees: f32) -> f32 {
    degrees.to_radians()
}

/// Clamps `value` into `[min, max]`.
#[must_use]
pub fn clamp(value: f32, min: f32, max: f32) -> f32 {
    value.clamp(min, max)
}

/// Linearly interpolates between `start` and `end` by factor `t`.
#[must_use]
pub fn lerp(start: f32, end: f32, t: f32) -> f32 {
    start + (end - start) * t
}

/// Returns `true` if `|a - b| < epsilon`.
#[must_use]
pub fn approximately(a: f32, b: f32, epsilon: f32) -> bool {
    (a - b).abs() < epsilon
}

/// Normalizes a 2D vector, returning [`Vec2D::ZERO`] if its length is zero or non-finite.
#[must_use]
pub fn normalize_vector(dx: f32, dy: f32) -> Vec2D {
    let len_sq = dx * dx + dy * dy;
    if len_sq <= f32::EPSILON * f32::EPSILON || !len_sq.is_finite() {
        return Vec2D::ZERO;
    }
    let inv_len = len_sq.sqrt().recip();
    Vec2D::new(dx * inv_len, dy * inv_len)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn distance_and_distance_squared_match_3_4_5() {
        let a = Position::new(1.0, 2.0);
        let b = Position::new(4.0, 6.0);
        assert!(approximately(distance_squared(a, b), 25.0, 1e-5));
        assert!(approximately(distance(a, b), 5.0, 1e-5));
        assert!(approximately(
            calculate_distance(1.0, 2.0, 4.0, 6.0),
            5.0,
            1e-5
        ));
    }

    #[test]
    fn angle_follows_bevy_2d_ccw_cartesian_convention() {
        let origin = Position::ZERO;
        assert!(approximately(
            calculate_angle(origin, Position::new(10.0, 0.0)),
            0.0,
            1e-5
        ));
        assert!(approximately(
            calculate_angle(origin, Position::new(0.0, 10.0)),
            FRAC_PI_2,
            1e-5
        ));
        assert!(approximately(
            calculate_angle(origin, Position::new(0.0, -10.0)),
            -FRAC_PI_2,
            1e-5
        ));
        assert!(approximately(
            calculate_angle(origin, Position::new(-10.0, 0.0)),
            PI,
            1e-5
        ));
    }

    #[test]
    fn normalize_angle_wraps_across_pi_boundaries() {
        assert!(approximately(normalize_angle(0.0), 0.0, 1e-5));
        assert!(approximately(normalize_angle(3.0 * PI).abs(), PI, 1e-5));
        assert!(approximately(normalize_angle(-3.0 * PI).abs(), PI, 1e-5));
        assert!(approximately(normalize_angle(PI + 0.25), -PI + 0.25, 1e-5));
        assert!(approximately(normalize_angle(-PI - 0.25), PI - 0.25, 1e-5));
    }

    #[test]
    fn shortest_angle_diff_takes_short_arc_across_pi() {
        let diff = shortest_angle_diff(PI - 0.1, -PI + 0.1);
        assert!(approximately(diff, 0.2, 1e-5));
        let diff_rev = shortest_angle_diff(-PI + 0.1, PI - 0.1);
        assert!(approximately(diff_rev, -0.2, 1e-5));
    }

    #[test]
    fn normalize_vector_handles_zero_and_diagonals() {
        assert_eq!(normalize_vector(0.0, 0.0), Vec2D::ZERO);
        let diag = normalize_vector(1.0, 1.0);
        assert!(approximately(diag.length(), 1.0, 1e-5));
        assert!(approximately(diag.x, std::f32::consts::FRAC_1_SQRT_2, 1e-5));
        assert!(approximately(diag.y, std::f32::consts::FRAC_1_SQRT_2, 1e-5));
    }
}
