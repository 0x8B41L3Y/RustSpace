//! Pure alien AI behavior: detection, safe-zone retreat, chase velocity,
//! tangential orbit/strafing for Skirmisher & Sniper, and shooting checks.

use crate::math::{calculate_angle, distance, normalize_vector};
use crate::models::{AlienBehavior, AlienType, Position, Rect, Velocity};
use crate::sector::SectorId;

pub const SWARMER_LUNGE_TRIGGER_RANGE: f32 = 280.0;
pub const SWARMER_LUNGE_TELEGRAPH_SECS: f32 = 0.40;
pub const SWARMER_LUNGE_BURST_SECS: f32 = 0.32;
pub const SWARMER_LUNGE_SPEED_MULT: f32 = 2.3;
pub const SWARMER_SNAP_BURST_SPREAD_RAD: f32 = 0.14;

pub const SKIRMISHER_FAN_BOLT_COUNT: usize = 3;
pub const SKIRMISHER_FAN_SPREAD_RAD: f32 = 0.34;

pub const SNIPER_RANGE: f32 = 550.0;
pub const SNIPER_TELEGRAPH_TOTAL_SECS: f32 = 0.75;
pub const SNIPER_LOCK_WINDOW_SECS: f32 = 0.25;
pub const SNIPER_DAMAGE_MULT: f32 = 1.8;

pub const JUGGERNAUT_BARRAGE_TELEGRAPH_SECS: f32 = 0.65;
pub const JUGGERNAUT_BARRAGE_BOLT_COUNT: usize = 5;
pub const JUGGERNAUT_BARRAGE_SPREAD_RAD: f32 = 0.80;
pub const JUGGERNAUT_BARRAGE_CADENCE: u8 = 3;

/// Per-archetype attack cooldown in seconds, keeping Frontier Bay approachable.
#[must_use]
pub const fn alien_fire_cooldown_secs(alien_type: AlienType, sector: SectorId) -> f32 {
    let base = match alien_type {
        AlienType::Swarmer => 2.4,
        AlienType::Skirmisher => 2.8,
        AlienType::Sniper => 3.8,
        AlienType::Juggernaut => 3.0,
        AlienType::AegisWeaver => 3.4,
        AlienType::HiveCarrier => 3.6,
        AlienType::Sapper => 3.2,
        AlienType::Mite => 1.8,
    };
    if matches!(sector, SectorId::FrontierBay) {
        base * 1.18
    } else {
        base
    }
}

/// Returns `true` during the final `0.25s` lock-on window of a Sniper's `0.75s` telegraph.
#[must_use]
pub const fn is_sniper_telegraph_locked(remaining_secs: f32) -> bool {
    remaining_secs <= SNIPER_LOCK_WINDOW_SECS
}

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

/// Candidate ally evaluated by an `AegisWeaver` for shield tether regeneration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShieldHealCandidate {
    pub id: u64,
    pub alien_type: AlienType,
    pub position: Position,
    pub shield_current: f32,
    pub shield_max: f32,
    pub same_squad: bool,
}

/// Selects the best allied alien within `max_range` (`360px`) that is missing shield.
///
/// Prioritizes same-squad heavy allies (`Juggernaut` / `HiveCarrier`), then other heavies,
/// then same-squad allies, then lowest remaining shield ratio, then closest distance.
#[must_use]
pub fn find_best_shield_heal_target(
    weaver_id: u64,
    weaver_pos: Position,
    max_range: f32,
    candidates: &[ShieldHealCandidate],
) -> Option<u64> {
    candidates
        .iter()
        .filter(|c| {
            c.id != weaver_id
                && c.shield_max > 0.0
                && c.shield_current < c.shield_max
                && distance(weaver_pos, c.position) <= max_range
        })
        .min_by(|a, b| {
            let priority_tier = |c: &ShieldHealCandidate| -> u8 {
                let is_heavy =
                    matches!(c.alien_type, AlienType::Juggernaut | AlienType::HiveCarrier);
                match (c.same_squad, is_heavy) {
                    (true, true) => 0,
                    (false, true) => 1,
                    (true, false) => 2,
                    (false, false) => 3,
                }
            };
            let a_priority = priority_tier(a);
            let b_priority = priority_tier(b);
            let a_ratio = (a.shield_current / a.shield_max).clamp(0.0, 1.0);
            let b_ratio = (b.shield_current / b.shield_max).clamp(0.0, 1.0);
            let a_dist = distance(weaver_pos, a.position);
            let b_dist = distance(weaver_pos, b.position);

            a_priority
                .cmp(&b_priority)
                .then_with(|| a_ratio.total_cmp(&b_ratio))
                .then_with(|| a_dist.total_cmp(&b_dist))
        })
        .map(|c| c.id)
}

/// Returns `true` if an armed `ProximityMine` (`arm_timer <= 0.0`) is within `trigger_radius`
/// of the player.
#[must_use]
pub fn calculate_mine_trigger(
    mine_pos: Position,
    player_pos: Position,
    arm_timer: f32,
    trigger_radius: f32,
) -> bool {
    arm_timer <= 0.0 && distance(mine_pos, player_pos) <= trigger_radius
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

    #[test]
    fn shield_heal_target_prefers_injured_heavy_allies_within_range() {
        let weaver_pos = Position::new(500.0, 500.0);
        let candidates = [
            ShieldHealCandidate {
                id: 1,
                alien_type: AlienType::AegisWeaver,
                position: weaver_pos,
                shield_current: 1_000.0,
                shield_max: 9_000.0,
                same_squad: true,
            },
            ShieldHealCandidate {
                id: 2,
                alien_type: AlienType::Swarmer,
                position: Position::new(550.0, 500.0),
                shield_current: 500.0,
                shield_max: 3_000.0,
                same_squad: false,
            },
            ShieldHealCandidate {
                id: 3,
                alien_type: AlienType::Juggernaut,
                position: Position::new(720.0, 500.0),
                shield_current: 12_000.0,
                shield_max: 20_000.0,
                same_squad: true,
            },
            ShieldHealCandidate {
                id: 4,
                alien_type: AlienType::HiveCarrier,
                position: Position::new(950.0, 500.0), // outside 360px
                shield_current: 2_000.0,
                shield_max: 16_000.0,
                same_squad: false,
            },
        ];

        assert_eq!(
            find_best_shield_heal_target(1, weaver_pos, 360.0, &candidates),
            Some(3)
        );
    }

    #[test]
    fn archetype_cooldowns_and_sniper_lock_window_match_spec() {
        assert!(
            alien_fire_cooldown_secs(AlienType::Swarmer, SectorId::AmberBelt)
                < alien_fire_cooldown_secs(AlienType::Swarmer, SectorId::FrontierBay)
        );
        assert!(approximately(
            alien_fire_cooldown_secs(AlienType::Swarmer, SectorId::AmberBelt),
            2.4,
            1e-4
        ));
        assert!(approximately(
            alien_fire_cooldown_secs(AlienType::Skirmisher, SectorId::AmberBelt),
            2.8,
            1e-4
        ));
        assert!(approximately(
            alien_fire_cooldown_secs(AlienType::Sniper, SectorId::AmberBelt),
            3.8,
            1e-4
        ));
        assert!(approximately(
            alien_fire_cooldown_secs(AlienType::Juggernaut, SectorId::AmberBelt),
            3.0,
            1e-4
        ));
        assert!(!is_sniper_telegraph_locked(0.40));
        assert!(is_sniper_telegraph_locked(0.25));
        assert!(is_sniper_telegraph_locked(0.10));
    }

    #[test]
    fn mine_trigger_requires_armed_timer_and_player_within_radius() {
        let mine = Position::new(200.0, 200.0);
        let near = Position::new(250.0, 200.0); // 50px <= 65px
        let far = Position::new(300.0, 200.0); // 100px > 65px

        assert!(!calculate_mine_trigger(mine, near, 0.5, 65.0));
        assert!(calculate_mine_trigger(mine, near, 0.0, 65.0));
        assert!(!calculate_mine_trigger(mine, far, 0.0, 65.0));
    }
}
