//! Pure projectile and active-ability geometry: spread fans, homing missile steering,
//! frontal cone target search, and EMP shockwave shield stripping.

use crate::math::{
    calculate_angle, clamp, distance, distance_squared, normalize_angle, shortest_angle_diff,
};
use crate::models::{Position, Velocity};

/// Candidate target for cone search.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TargetCandidate {
    pub id: u64,
    pub position: Position,
}

/// Result of a single homing missile steering step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HomingStepResult {
    pub position: Position,
    pub angle: f32,
    pub velocity: Velocity,
}

/// Target input for EMP shockwave shield stripping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EmpTarget {
    pub id: u64,
    pub position: Position,
    pub shield: f32,
}

/// Output of EMP shockwave shield stripping for an affected target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EmpEffect {
    pub id: u64,
    pub shield_stripped: f32,
    pub remaining_shield: f32,
}

/// Computes the firing angle for `projectile_index` within a symmetric spread fan of
/// `total_projectiles` centered on `base_angle`.
#[must_use]
pub fn calculate_spread_angle(
    base_angle: f32,
    projectile_index: usize,
    total_projectiles: usize,
    total_spread_rad: f32,
) -> f32 {
    if total_projectiles <= 1 {
        return normalize_angle(base_angle);
    }
    let idx = projectile_index.min(total_projectiles - 1) as f32;
    let denom = (total_projectiles - 1) as f32;
    let offset = -total_spread_rad * 0.5 + (idx / denom) * total_spread_rad;
    normalize_angle(base_angle + offset)
}

/// Advances a curving homing missile by `dt_secs`, steering toward `target_pos`
/// within `max_turn_rate_rad_per_sec`.
#[must_use]
pub fn calculate_homing_step(
    current_pos: Position,
    current_angle: f32,
    target_pos: Position,
    speed: f32,
    max_turn_rate_rad_per_sec: f32,
    dt_secs: f32,
) -> HomingStepResult {
    let dt = dt_secs.max(0.0);
    let desired_angle = calculate_angle(current_pos, target_pos);
    let delta = shortest_angle_diff(current_angle, desired_angle);
    let max_turn = max_turn_rate_rad_per_sec.max(0.0) * dt;
    let new_angle = normalize_angle(current_angle + clamp(delta, -max_turn, max_turn));

    let velocity = Velocity::new(new_angle.cos() * speed, new_angle.sin() * speed);
    let position = Position::new(
        current_pos.x + velocity.dx * dt,
        current_pos.y + velocity.dy * dt,
    );

    HomingStepResult {
        position,
        angle: new_angle,
        velocity,
    }
}

/// Finds the nearest candidate inside the frontal cone `[aim_angle - cone_half_angle_rad, aim_angle + cone_half_angle_rad]`
/// within `max_range`. If no target lies inside the cone, falls back to the nearest candidate within `max_range`.
#[must_use]
pub fn find_nearest_target_in_cone(
    origin: Position,
    aim_angle: f32,
    cone_half_angle_rad: f32,
    max_range: f32,
    candidates: &[TargetCandidate],
) -> Option<u64> {
    let max_range_sq = max_range.max(0.0) * max_range.max(0.0);
    let half_cone = cone_half_angle_rad.max(0.0);

    let mut best_in_cone: Option<(u64, f32)> = None;
    let mut best_fallback: Option<(u64, f32)> = None;

    for candidate in candidates {
        let dist_sq = distance_squared(origin, candidate.position);
        if dist_sq > max_range_sq {
            continue;
        }

        if best_fallback.is_none_or(|(_, d)| dist_sq < d) {
            best_fallback = Some((candidate.id, dist_sq));
        }

        let angle_to = calculate_angle(origin, candidate.position);
        let diff = shortest_angle_diff(aim_angle, angle_to).abs();
        if diff <= half_cone && best_in_cone.is_none_or(|(_, d)| dist_sq < d) {
            best_in_cone = Some((candidate.id, dist_sq));
        }
    }

    best_in_cone.or(best_fallback).map(|(id, _)| id)
}

/// Computes EMP shockwave shield stripping for all targets within `emp_radius`.
/// Targets with `0.0` shield are still included with `shield_stripped = 0.0` if in range.
#[must_use]
pub fn calculate_emp_effects(
    origin: Position,
    emp_radius: f32,
    strip_ratio: f32,
    targets: &[EmpTarget],
) -> Vec<EmpEffect> {
    let radius = emp_radius.max(0.0);
    let ratio = strip_ratio.clamp(0.0, 1.0);

    targets
        .iter()
        .filter(|t| distance(origin, t.position) <= radius)
        .map(|t| {
            let current = t.shield.max(0.0);
            let shield_stripped = current * ratio;
            let remaining_shield = (current - shield_stripped).max(0.0);
            EmpEffect {
                id: t.id,
                shield_stripped,
                remaining_shield,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::approximately;
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    #[test]
    fn spread_angle_is_symmetric_and_wraps_cleanly() {
        assert!(approximately(
            calculate_spread_angle(0.5, 0, 1, 0.4),
            0.5,
            1e-5
        ));
        assert!(approximately(
            calculate_spread_angle(0.0, 0, 3, 0.4),
            -0.2,
            1e-5
        ));
        assert!(approximately(
            calculate_spread_angle(0.0, 1, 3, 0.4),
            0.0,
            1e-5
        ));
        assert!(approximately(
            calculate_spread_angle(0.0, 2, 3, 0.4),
            0.2,
            1e-5
        ));

        // Wrap across +PI
        let wrapped = calculate_spread_angle(PI, 2, 3, 0.4);
        assert!(approximately(wrapped, -PI + 0.2, 1e-5));
    }

    #[test]
    fn homing_step_steers_within_turn_rate_limit() {
        let step = calculate_homing_step(
            Position::ZERO,
            0.0,
            Position::new(0.0, 100.0), // +PI/2 target
            100.0,
            2.0, // max 2 rad/sec
            0.5, // max turn = 1.0 rad
        );
        assert!(approximately(step.angle, 1.0, 1e-5));
        assert!(approximately(step.position.x, 1.0_f32.cos() * 50.0, 1e-3));
        assert!(approximately(step.position.y, 1.0_f32.sin() * 50.0, 1e-3));
    }

    #[test]
    fn cone_search_prefers_frontal_cone_and_falls_back_to_nearest() {
        let candidates = [
            TargetCandidate {
                id: 1,
                position: Position::new(-50.0, 0.0), // closer, but behind
            },
            TargetCandidate {
                id: 2,
                position: Position::new(200.0, 10.0), // inside frontal cone
            },
        ];
        assert_eq!(
            find_nearest_target_in_cone(Position::ZERO, 0.0, FRAC_PI_4, 500.0, &candidates),
            Some(2)
        );

        // Aiming up (+PI/2): neither is in cone -> falls back to nearest (id 1)
        assert_eq!(
            find_nearest_target_in_cone(Position::ZERO, FRAC_PI_2, FRAC_PI_4, 500.0, &candidates),
            Some(1)
        );

        // Out of range -> None
        assert_eq!(
            find_nearest_target_in_cone(Position::ZERO, 0.0, FRAC_PI_4, 10.0, &candidates),
            None
        );
    }

    #[test]
    fn emp_strips_shields_in_radius_and_handles_zero_shield() {
        let targets = [
            EmpTarget {
                id: 1,
                position: Position::new(100.0, 0.0),
                shield: 4_000.0,
            },
            EmpTarget {
                id: 2,
                position: Position::new(200.0, 0.0),
                shield: 0.0,
            },
            EmpTarget {
                id: 3,
                position: Position::new(600.0, 0.0),
                shield: 5_000.0,
            },
        ];
        let effects = calculate_emp_effects(Position::ZERO, 450.0, 0.5, &targets);
        assert_eq!(effects.len(), 2);
        assert_eq!(effects[0].id, 1);
        assert!(approximately(effects[0].shield_stripped, 2_000.0, 1e-4));
        assert!(approximately(effects[0].remaining_shield, 2_000.0, 1e-4));
        assert_eq!(effects[1].id, 2);
        assert_eq!(effects[1].shield_stripped, 0.0);
        assert_eq!(effects[1].remaining_shield, 0.0);
    }
}
