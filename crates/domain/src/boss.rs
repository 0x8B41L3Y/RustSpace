//! Pure 3-phase boss engine profiles, phase transitions, sweeping beam geometry,
//! orbiting Shield Pylon positioning, and radial barrage math.

use std::f32::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use crate::combat::{calculate_projectile_endpoint, line_segment_intersects_circle};
use crate::math::normalize_angle;
use crate::models::{AlienType, Position};
use crate::sector::SectorId;

pub const BOSS_PHASE2_HP_THRESHOLD: f32 = 0.70;
pub const BOSS_PHASE3_HP_THRESHOLD: f32 = 0.35;
pub const BOSS_PYLON_COUNT: usize = 3;
pub const BOSS_PYLON_HIT_RADIUS: f32 = 24.0;

pub const BOSS_BEAM_TELEGRAPH_SECS: f32 = 0.90;
pub const BOSS_BEAM_SWEEP_SECS: f32 = 1.20;
pub const BOSS_BEAM_ARC_RAD: f32 = 70.0 * PI / 180.0;
pub const BOSS_BEAM_HALF_WIDTH: f32 = 22.0;
pub const BOSS_BEAM_TICK_INTERVAL_SECS: f32 = 0.20;

pub const BOSS_OVERDRIVE_SPEED_MULT: f32 = 1.25;
pub const BOSS_OVERDRIVE_CADENCE_MULT: f32 = 1.25;
pub const BOSS_LOCKDOWN_SHATTER_SHIELD_RATIO: f32 = 0.30;
pub const BOSS_PHASE3_SPAWN_COOLDOWN_SECS: f32 = 7.5;

/// Identifier for reusable 3-phase boss profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum BossProfileId {
    #[default]
    AmberOverseer,
    CrimsonLeviathan,
    GalaxyGateWarden,
}

impl BossProfileId {
    /// Returns all defined boss profiles in progression order.
    #[must_use]
    pub const fn all() -> [Self; 3] {
        [
            Self::AmberOverseer,
            Self::CrimsonLeviathan,
            Self::GalaxyGateWarden,
        ]
    }
}

/// Active phase of a 3-phase boss encounter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum BossPhase {
    #[default]
    Phase1Pressure,
    Phase2ShieldLockdown,
    Phase3Overdrive,
}

/// Static configuration and reward profile for a boss encounter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BossProfile {
    pub id: BossProfileId,
    pub name: &'static str,
    pub max_hp: f32,
    pub max_shield: f32,
    pub hit_radius: f32,
    pub move_speed: f32,
    pub preferred_range: f32,
    pub volley_damage: f32,
    pub volley_cooldown_secs: f32,
    pub beam_cooldown_secs: f32,
    pub beam_dps: f32,
    pub beam_range: f32,
    pub pylon_hp: f32,
    pub pylon_shield: f32,
    pub pylon_orbit_radius: f32,
    pub pylon_orbit_speed: f32,
    pub escort_type: AlienType,
    pub escort_count: usize,
    pub radial_barrage_bolts: usize,
    pub radial_barrage_cooldown_secs: f32,
    pub credits_reward: u32,
    pub scrap_reward: u32,
    pub xp_reward: u32,
    pub cargo_drop_count: usize,
    pub primary_color_rgb: [f32; 3],
    pub accent_color_rgb: [f32; 3],
}

/// Returns the static [`BossProfile`] for `id`.
#[must_use]
pub const fn boss_profile(id: BossProfileId) -> BossProfile {
    match id {
        BossProfileId::AmberOverseer => BossProfile {
            id: BossProfileId::AmberOverseer,
            name: "AMBER OVERSEER",
            max_hp: 90_000.0,
            max_shield: 50_000.0,
            hit_radius: 64.0,
            move_speed: 2.0,
            preferred_range: 380.0,
            volley_damage: 1_900.0,
            volley_cooldown_secs: 2.3,
            beam_cooldown_secs: 7.0,
            beam_dps: 6_500.0,
            beam_range: 720.0,
            pylon_hp: 8_500.0,
            pylon_shield: 6_000.0,
            pylon_orbit_radius: 175.0,
            pylon_orbit_speed: 0.95,
            escort_type: AlienType::Swarmer,
            escort_count: 2,
            radial_barrage_bolts: 12,
            radial_barrage_cooldown_secs: 3.4,
            credits_reward: 120_000,
            scrap_reward: 260,
            xp_reward: 25_000,
            cargo_drop_count: 4,
            primary_color_rgb: [2.8, 1.55, 0.25],
            accent_color_rgb: [3.4, 2.5, 0.45],
        },
        BossProfileId::CrimsonLeviathan => BossProfile {
            id: BossProfileId::CrimsonLeviathan,
            name: "CRIMSON LEVIATHAN",
            max_hp: 140_000.0,
            max_shield: 75_000.0,
            hit_radius: 72.0,
            move_speed: 2.15,
            preferred_range: 410.0,
            volley_damage: 2_400.0,
            volley_cooldown_secs: 2.0,
            beam_cooldown_secs: 6.2,
            beam_dps: 8_200.0,
            beam_range: 780.0,
            pylon_hp: 12_000.0,
            pylon_shield: 8_500.0,
            pylon_orbit_radius: 195.0,
            pylon_orbit_speed: 1.05,
            escort_type: AlienType::Skirmisher,
            escort_count: 2,
            radial_barrage_bolts: 16,
            radial_barrage_cooldown_secs: 3.0,
            credits_reward: 220_000,
            scrap_reward: 420,
            xp_reward: 45_000,
            cargo_drop_count: 6,
            primary_color_rgb: [2.9, 0.28, 0.72],
            accent_color_rgb: [2.4, 0.35, 3.2],
        },
        BossProfileId::GalaxyGateWarden => BossProfile {
            id: BossProfileId::GalaxyGateWarden,
            name: "GALAXY GATE WARDEN",
            max_hp: 120_000.0,
            max_shield: 65_000.0,
            hit_radius: 68.0,
            move_speed: 2.05,
            preferred_range: 390.0,
            volley_damage: 2_150.0,
            volley_cooldown_secs: 2.15,
            beam_cooldown_secs: 6.5,
            beam_dps: 7_400.0,
            beam_range: 760.0,
            pylon_hp: 10_000.0,
            pylon_shield: 7_500.0,
            pylon_orbit_radius: 185.0,
            pylon_orbit_speed: 1.0,
            escort_type: AlienType::Skirmisher,
            escort_count: 2,
            radial_barrage_bolts: 14,
            radial_barrage_cooldown_secs: 3.2,
            credits_reward: 175_000,
            scrap_reward: 340,
            xp_reward: 35_000,
            cargo_drop_count: 5,
            primary_color_rgb: [0.40, 2.35, 3.2],
            accent_color_rgb: [3.2, 2.15, 0.38],
        },
    }
}

/// Selects the default boss profile appropriate for `sector`.
#[must_use]
pub const fn default_boss_for_sector(sector: SectorId) -> BossProfileId {
    match sector {
        SectorId::FrontierBay | SectorId::AmberBelt => BossProfileId::AmberOverseer,
        SectorId::CrimsonRift => BossProfileId::CrimsonLeviathan,
        SectorId::DefenseGate => BossProfileId::GalaxyGateWarden,
    }
}

/// Evaluates one-way phase transitions for a boss without ever skipping Phase 2 Shield Lockdown.
#[must_use]
pub fn evaluate_boss_phase_transition(
    current_phase: BossPhase,
    hp_current: f32,
    hp_max: f32,
    lockdown_completed: bool,
) -> BossPhase {
    if hp_max <= 0.0 {
        return current_phase;
    }
    let ratio = (hp_current / hp_max).clamp(0.0, 1.0);
    match current_phase {
        BossPhase::Phase1Pressure => {
            if !lockdown_completed && ratio <= BOSS_PHASE2_HP_THRESHOLD {
                BossPhase::Phase2ShieldLockdown
            } else {
                BossPhase::Phase1Pressure
            }
        }
        BossPhase::Phase2ShieldLockdown => {
            if lockdown_completed && ratio <= BOSS_PHASE3_HP_THRESHOLD {
                BossPhase::Phase3Overdrive
            } else {
                BossPhase::Phase2ShieldLockdown
            }
        }
        BossPhase::Phase3Overdrive => BossPhase::Phase3Overdrive,
    }
}

/// Clamps Boss post-hit HP at phase thresholds so massive single-tick burst damage cannot skip
/// Phase 2 Shield Lockdown (`70%`) or Phase 3 Overdrive (`35%` once lockdown is completed).
#[must_use]
pub fn clamp_boss_phase_hp(
    hp_after_hit: f32,
    hp_max: f32,
    phase: BossPhase,
    lockdown_completed: bool,
) -> f32 {
    if hp_max <= 0.0 {
        return hp_after_hit;
    }
    match phase {
        BossPhase::Phase1Pressure if !lockdown_completed => {
            hp_after_hit.max(hp_max * BOSS_PHASE2_HP_THRESHOLD)
        }
        BossPhase::Phase2ShieldLockdown if lockdown_completed => {
            hp_after_hit.max(hp_max * BOSS_PHASE3_HP_THRESHOLD)
        }
        _ => hp_after_hit,
    }
}

/// Computes the world position of an orbiting Shield Pylon around `boss_pos`.
#[must_use]
pub fn calculate_pylon_orbit_position(
    boss_pos: Position,
    orbit_radius: f32,
    base_angle: f32,
    pylon_index: usize,
    pylon_count: usize,
) -> Position {
    let count = pylon_count.max(1);
    let idx = pylon_index % count;
    let angle = base_angle + (idx as f32 / count as f32) * TAU;
    Position::new(
        boss_pos.x + angle.cos() * orbit_radius,
        boss_pos.y + angle.sin() * orbit_radius,
    )
}

/// Computes the active sweeping beam angle given `start_angle`, `sweep_arc_rad`,
/// `sweep_direction` (`+1.0` or `-1.0`), and normalized sweep progress in `[0.0, 1.0]`.
#[must_use]
pub fn calculate_sweeping_beam_angle(
    start_angle: f32,
    sweep_arc_rad: f32,
    sweep_direction: f32,
    progress: f32,
) -> f32 {
    let dir = if sweep_direction < 0.0 { -1.0 } else { 1.0 };
    let t = progress.clamp(0.0, 1.0);
    normalize_angle(start_angle + dir * sweep_arc_rad * t)
}

/// Returns `true` if a target circle at `target_pos` with `target_radius` intersects the boss sweeping beam.
#[must_use]
pub fn is_point_hit_by_sweeping_beam(
    origin: Position,
    beam_angle: f32,
    beam_range: f32,
    beam_half_width: f32,
    target_pos: Position,
    target_radius: f32,
) -> bool {
    let beam_end = calculate_projectile_endpoint(origin, beam_angle, beam_range.max(0.0));
    line_segment_intersects_circle(
        origin,
        beam_end,
        target_pos,
        beam_half_width.max(0.0) + target_radius.max(0.0),
    )
}

/// Computes the firing angle for bolt `index` of a `total`-bolt radial 360-degree barrage.
#[must_use]
pub fn calculate_radial_barrage_angle(base_angle: f32, index: usize, total: usize) -> f32 {
    let count = total.max(1);
    let step = TAU / count as f32;
    normalize_angle(base_angle + (index % count) as f32 * step)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{approximately, distance};

    #[test]
    fn all_three_boss_profiles_have_distinct_names_pools_and_rewards() {
        let profiles: Vec<BossProfile> =
            BossProfileId::all().into_iter().map(boss_profile).collect();
        assert_eq!(profiles.len(), 3);
        assert_ne!(profiles[0].name, profiles[1].name);
        assert_ne!(profiles[1].name, profiles[2].name);
        assert!(profiles[1].max_hp > profiles[2].max_hp);
        assert!(profiles[2].max_hp > profiles[0].max_hp);
        assert!(profiles[1].credits_reward > profiles[0].credits_reward);
        assert_eq!(
            default_boss_for_sector(SectorId::AmberBelt),
            BossProfileId::AmberOverseer
        );
        assert_eq!(
            default_boss_for_sector(SectorId::CrimsonRift),
            BossProfileId::CrimsonLeviathan
        );
        assert_eq!(
            default_boss_for_sector(SectorId::DefenseGate),
            BossProfileId::GalaxyGateWarden
        );
    }

    #[test]
    fn burst_damage_clamps_phase1_to_lockdown_and_never_skips_phase2() {
        let max_hp = 100_000.0;
        let clamped = clamp_boss_phase_hp(25_000.0, max_hp, BossPhase::Phase1Pressure, false);
        assert!(approximately(clamped, 70_000.0, 1e-3));

        // After lockdown breaks, a massive hit cannot skip past 35% HP straight to 0 HP
        let clamped_p3 = clamp_boss_phase_hp(0.0, max_hp, BossPhase::Phase2ShieldLockdown, true);
        assert!(approximately(clamped_p3, 35_000.0, 1e-3));

        // Once in Phase 3 Overdrive, lethal damage drops cleanly to 0 HP
        assert!(approximately(
            clamp_boss_phase_hp(0.0, max_hp, BossPhase::Phase3Overdrive, true),
            0.0,
            1e-3
        ));

        // Even if HP were already below 35%, Phase 1 must transition to Phase 2 first
        assert_eq!(
            evaluate_boss_phase_transition(BossPhase::Phase1Pressure, 25_000.0, max_hp, false),
            BossPhase::Phase2ShieldLockdown
        );
        // While lockdown is NOT completed, Phase 2 cannot jump to Phase 3
        assert_eq!(
            evaluate_boss_phase_transition(
                BossPhase::Phase2ShieldLockdown,
                20_000.0,
                max_hp,
                false
            ),
            BossPhase::Phase2ShieldLockdown
        );
        // Once lockdown IS completed and HP <= 35%, enters Phase 3 Overdrive
        assert_eq!(
            evaluate_boss_phase_transition(BossPhase::Phase2ShieldLockdown, 35_000.0, max_hp, true),
            BossPhase::Phase3Overdrive
        );
        // Phase 3 never regresses
        assert_eq!(
            evaluate_boss_phase_transition(BossPhase::Phase3Overdrive, 80_000.0, max_hp, true),
            BossPhase::Phase3Overdrive
        );
    }

    #[test]
    fn pylon_orbit_positions_are_equally_spaced_on_radius() {
        let boss = Position::new(1000.0, 1000.0);
        let p0 = calculate_pylon_orbit_position(boss, 180.0, 0.0, 0, 3);
        let p1 = calculate_pylon_orbit_position(boss, 180.0, 0.0, 1, 3);
        let p2 = calculate_pylon_orbit_position(boss, 180.0, 0.0, 2, 3);

        assert!(approximately(distance(boss, p0), 180.0, 1e-3));
        assert!(approximately(distance(boss, p1), 180.0, 1e-3));
        assert!(approximately(distance(boss, p2), 180.0, 1e-3));
        assert!(approximately(distance(p0, p1), distance(p1, p2), 1e-2));
    }

    #[test]
    fn sweeping_beam_geometry_hits_targets_on_beam_and_misses_outside() {
        let origin = Position::new(500.0, 500.0);
        let angle = calculate_sweeping_beam_angle(-0.35, 0.70, 1.0, 0.5);
        assert!(approximately(angle, 0.0, 1e-5));

        assert!(is_point_hit_by_sweeping_beam(
            origin,
            angle,
            700.0,
            22.0,
            Position::new(850.0, 30.0 + 500.0),
            28.0
        ));
        assert!(!is_point_hit_by_sweeping_beam(
            origin,
            angle,
            700.0,
            22.0,
            Position::new(850.0, 620.0),
            28.0
        ));
    }

    #[test]
    fn radial_barrage_covers_full_circle_evenly() {
        let a0 = calculate_radial_barrage_angle(0.0, 0, 12);
        let a3 = calculate_radial_barrage_angle(0.0, 3, 12);
        let a6 = calculate_radial_barrage_angle(0.0, 6, 12);
        assert!(approximately(a0, 0.0, 1e-5));
        assert!(approximately(a3, std::f32::consts::FRAC_PI_2, 1e-5));
        assert!(approximately(a6.abs(), PI, 1e-5));
    }
}
