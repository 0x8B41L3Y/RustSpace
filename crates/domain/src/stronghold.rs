//! Pure Rust Alien Stronghold definitions, hostile Alien Defense Turrets,
//! Sector Liberation payouts, Empire Conquest bonuses, and raid suppression rules.
//!
//! Zero `bevy` dependencies.

use std::f32::consts::TAU;

use crate::boss::BossProfileId;
use crate::math::distance;
use crate::models::{AlienType, Position};
use crate::sector::SectorId;

/// Contested open sectors that host fortified Alien Strongholds and can be liberated.
pub const CONQUERABLE_SECTORS: [SectorId; 2] = [SectorId::AmberBelt, SectorId::CrimsonRift];

/// Minimum outpost placement clearance radius around an active Stronghold Citadel Core.
pub const STRONGHOLD_EXCLUSION_RADIUS: f32 = 520.0;

/// Perimeter radius around a Stronghold Core that triggers the Garrison Scramble alert.
pub const STRONGHOLD_AGGRO_RADIUS: f32 = 900.0;

/// Permanent `+25%` Mining Hub Ore output bonus in each liberated sector.
pub const STRONGHOLD_MINING_BONUS: f32 = 0.25;

/// Permanent `+15%` Flagship primary weapon damage bonus (`CONQUEROR'S OVERCLOCK`) for liberating Crimson Rift.
pub const CONQUEROR_WEAPON_DAMAGE_BONUS: f32 = 0.15;

/// Repeatable payout multiplier (`50%`) when clearing a Counter-Offensive Replay Siege.
pub const STRONGHOLD_REPLAY_PAYOUT_RATIO: f32 = 0.50;

/// Hit radius for a Stronghold Citadel Core.
pub const STRONGHOLD_CORE_HIT_RADIUS: f32 = 56.0;

/// Hit radius for a Stronghold Shield Pylon.
pub const STRONGHOLD_PYLON_HIT_RADIUS: f32 = 24.0;

/// Hit radius for a hostile Alien Defense Turret.
pub const ALIEN_TURRET_HIT_RADIUS: f32 = 24.0;

/// Hostile perimeter turret archetypes defending Alien Strongholds.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlienTurretKind {
    #[default]
    PlasmaBattery,
    BeamPylon,
}

/// Static durability and weapon stats for a hostile [`AlienTurretKind`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlienTurretStats {
    pub kind: AlienTurretKind,
    pub display_name: &'static str,
    pub hp: f32,
    pub shield: f32,
    pub range: f32,
    pub damage: f32,
    pub fire_delay_secs: f32,
    pub projectile_speed: f32,
    pub burst_count: usize,
    pub hit_radius: f32,
}

/// Returns the static stats definition for a hostile [`AlienTurretKind`].
#[must_use]
pub const fn alien_turret_stats(kind: AlienTurretKind) -> AlienTurretStats {
    match kind {
        AlienTurretKind::PlasmaBattery => AlienTurretStats {
            kind,
            display_name: "ALIEN PLASMA BATTERY",
            hp: 10_000.0,
            shield: 5_000.0,
            range: 540.0,
            damage: 240.0,
            fire_delay_secs: 1.35,
            projectile_speed: 620.0,
            burst_count: 3,
            hit_radius: ALIEN_TURRET_HIT_RADIUS,
        },
        AlienTurretKind::BeamPylon => AlienTurretStats {
            kind,
            display_name: "ALIEN BEAM PYLON",
            hp: 12_000.0,
            shield: 7_500.0,
            range: 760.0,
            damage: 560.0,
            fire_delay_secs: 2.60,
            projectile_speed: 980.0,
            burst_count: 1,
            hit_radius: ALIEN_TURRET_HIT_RADIUS,
        },
    }
}

/// Static fortress configuration for a conquerable sector's Alien Stronghold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrongholdProfile {
    pub sector: SectorId,
    pub name: &'static str,
    pub position: Position,
    pub boss_profile: BossProfileId,
    pub core_hp: f32,
    pub core_shield: f32,
    pub pylon_count: usize,
    pub pylon_orbit_radius: f32,
    pub pylon_hp: f32,
    pub pylon_shield: f32,
    pub turret_count: usize,
    pub turret_ring_radius: f32,
    pub max_garrison_reinforcements: u32,
    pub reinforce_cooldown_secs: f32,
    pub liberation_credits: u32,
    pub liberation_scrap: u32,
    pub liberation_ore: u32,
    pub primary_color_rgb: [f32; 3],
}

/// Returns `true` if `sector` hosts an Alien Stronghold (`AmberBelt` or `CrimsonRift`).
#[must_use]
pub const fn sector_is_conquerable(sector: SectorId) -> bool {
    matches!(sector, SectorId::AmberBelt | SectorId::CrimsonRift)
}

/// Returns the static [`StrongholdProfile`] for `sector`, or `None` if non-conquerable.
#[must_use]
pub const fn stronghold_profile(sector: SectorId) -> Option<StrongholdProfile> {
    match sector {
        SectorId::AmberBelt => Some(StrongholdProfile {
            sector,
            name: "RIFT CITADEL",
            position: Position::new(6_350.0, 3_050.0),
            boss_profile: BossProfileId::AmberOverseer,
            core_hp: 60_000.0,
            core_shield: 30_000.0,
            pylon_count: 2,
            pylon_orbit_radius: 185.0,
            pylon_hp: 14_000.0,
            pylon_shield: 9_000.0,
            turret_count: 4,
            turret_ring_radius: 290.0,
            max_garrison_reinforcements: 2,
            reinforce_cooldown_secs: 28.0,
            liberation_credits: 100_000,
            liberation_scrap: 300,
            liberation_ore: 600,
            primary_color_rgb: [3.2, 1.5, 0.35],
        }),
        SectorId::CrimsonRift => Some(StrongholdProfile {
            sector,
            name: "CRIMSON DREAD-SPIRE",
            position: Position::new(1_300.0, 3_100.0),
            boss_profile: BossProfileId::CrimsonLeviathan,
            core_hp: 110_000.0,
            core_shield: 55_000.0,
            pylon_count: 3,
            pylon_orbit_radius: 215.0,
            pylon_hp: 24_000.0,
            pylon_shield: 16_000.0,
            turret_count: 6,
            turret_ring_radius: 330.0,
            max_garrison_reinforcements: 3,
            reinforce_cooldown_secs: 24.0,
            liberation_credits: 250_000,
            liberation_scrap: 600,
            liberation_ore: 1_200,
            primary_color_rgb: [3.4, 0.32, 0.85],
        }),
        SectorId::FrontierBay | SectorId::DefenseGate => None,
    }
}

/// Computes world position for Stronghold Shield Pylon `index` out of `total` around `center`.
#[must_use]
pub fn stronghold_pylon_position(
    center: Position,
    radius: f32,
    index: usize,
    total: usize,
) -> Position {
    let denom = total.max(1) as f32;
    let angle = (index as f32 / denom) * TAU + 0.35;
    Position::new(
        center.x + angle.cos() * radius,
        center.y + angle.sin() * radius,
    )
}

/// Returns evenly spaced perimeter `(Position, AlienTurretKind)` coordinates around `sector`'s Stronghold.
#[must_use]
pub fn stronghold_turret_layout(sector: SectorId) -> Vec<(Position, AlienTurretKind)> {
    let Some(prof) = stronghold_profile(sector) else {
        return Vec::new();
    };
    let count = prof.turret_count.max(1);
    (0..prof.turret_count)
        .map(|i| {
            let angle = (i as f32 / count as f32) * TAU + std::f32::consts::FRAC_PI_4;
            let pos = Position::new(
                prof.position.x + angle.cos() * prof.turret_ring_radius,
                prof.position.y + angle.sin() * prof.turret_ring_radius,
            );
            let kind = if i % 2 == 0 {
                AlienTurretKind::PlasmaBattery
            } else {
                AlienTurretKind::BeamPylon
            };
            (pos, kind)
        })
        .collect()
}

/// Returns the Stronghold Garrison squad scrambled when approaching or damaging `sector`'s Stronghold.
#[must_use]
pub fn stronghold_garrison_composition(sector: SectorId) -> Vec<AlienType> {
    match sector {
        SectorId::AmberBelt => vec![
            AlienType::Juggernaut,
            AlienType::AegisWeaver,
            AlienType::Swarmer,
            AlienType::Swarmer,
            AlienType::Sniper,
            AlienType::Sniper,
        ],
        SectorId::CrimsonRift => vec![
            AlienType::HiveCarrier,
            AlienType::Juggernaut,
            AlienType::Juggernaut,
            AlienType::AegisWeaver,
            AlienType::AegisWeaver,
            AlienType::Sniper,
            AlienType::Sniper,
            AlienType::Skirmisher,
            AlienType::Skirmisher,
        ],
        SectorId::FrontierBay | SectorId::DefenseGate => Vec::new(),
    }
}

/// Returns `(credits, scrap, ore)` awarded when defeating `sector`'s Stronghold Sector Boss
/// (`100%` on liberation, `50%` on a Counter-Offensive Replay Siege).
#[must_use]
pub fn stronghold_payout(sector: SectorId, is_replay: bool) -> (u32, u32, u32) {
    let Some(prof) = stronghold_profile(sector) else {
        return (0, 0, 0);
    };
    if is_replay {
        (
            ((prof.liberation_credits as f32) * STRONGHOLD_REPLAY_PAYOUT_RATIO).round() as u32,
            ((prof.liberation_scrap as f32) * STRONGHOLD_REPLAY_PAYOUT_RATIO).round() as u32,
            ((prof.liberation_ore as f32) * STRONGHOLD_REPLAY_PAYOUT_RATIO).round() as u32,
        )
    } else {
        (
            prof.liberation_credits,
            prof.liberation_scrap,
            prof.liberation_ore,
        )
    }
}

/// Returns the Mining Hub Ore output multiplier for `sector` (`1.25` if liberated, `1.0` otherwise).
#[must_use]
pub fn sector_mining_bonus_mult(sector: SectorId, liberated_sectors: &[SectorId]) -> f32 {
    if sector_is_conquerable(sector) && liberated_sectors.contains(&sector) {
        1.0 + STRONGHOLD_MINING_BONUS
    } else {
        1.0
    }
}

/// Returns the Flagship primary weapon damage multiplier (`1.15` when Crimson Rift is liberated).
#[must_use]
pub fn flagship_conquest_damage_mult(liberated_sectors: &[SectorId]) -> f32 {
    if liberated_sectors.contains(&SectorId::CrimsonRift) {
        1.0 + CONQUEROR_WEAPON_DAMAGE_BONUS
    } else {
        1.0
    }
}

/// Returns `true` if `sector` is contested AND has not yet been liberated (raids allowed).
#[must_use]
pub fn sector_can_experience_raids(sector: SectorId, liberated_sectors: &[SectorId]) -> bool {
    crate::industry::sector_is_contested_for_raids(sector) && !liberated_sectors.contains(&sector)
}

/// Returns ambient respawn interval multiplier for `sector` (`1.75` slower respawns once liberated).
#[must_use]
pub fn sector_ambient_respawn_delay_mult(sector: SectorId, liberated_sectors: &[SectorId]) -> f32 {
    if sector_is_conquerable(sector) && liberated_sectors.contains(&sector) {
        1.75
    } else {
        1.0
    }
}

/// Returns `true` if candidate outpost position `pos` falls inside an active Stronghold footprint.
#[must_use]
pub fn is_blocked_by_stronghold(pos: Position, active_stronghold_pos: Option<Position>) -> bool {
    active_stronghold_pos.is_some_and(|sh_pos| distance(pos, sh_pos) < STRONGHOLD_EXCLUSION_RADIUS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::industry::sector_asteroid_nodes;
    use crate::sector::sector_definition;

    #[test]
    fn strongholds_are_well_clear_of_gates_arrivals_and_asteroids() {
        for sector in CONQUERABLE_SECTORS {
            let prof = stronghold_profile(sector).expect("conquerable sector must have profile");
            let def = sector_definition(sector);
            assert!(def.world_bounds.contains(prof.position));

            for gate in &def.jump_gates {
                assert!(
                    distance(prof.position, gate.position) >= 1_200.0,
                    "{:?} stronghold too close to jump gate {}",
                    sector,
                    gate.id
                );
            }
            for other_sec in SectorId::all() {
                for incoming in sector_definition(other_sec).jump_gates {
                    if incoming.destination == sector {
                        assert!(
                            distance(prof.position, incoming.arrival_position) >= 1_200.0,
                            "{:?} stronghold too close to arrival pos from {}",
                            sector,
                            incoming.id
                        );
                    }
                }
            }

            for asteroid in sector_asteroid_nodes(sector) {
                assert!(
                    distance(prof.position, asteroid.position) >= 1_000.0,
                    "{:?} stronghold too close to asteroid {}",
                    sector,
                    asteroid.id
                );
            }

            let turrets = stronghold_turret_layout(sector);
            assert_eq!(turrets.len(), prof.turret_count);
            for (tpos, _) in turrets {
                assert!(def.world_bounds.contains(tpos));
                assert!((distance(prof.position, tpos) - prof.turret_ring_radius).abs() < 1e-2);
            }
        }
    }

    #[test]
    fn payouts_bonuses_and_raid_suppression_match_spec() {
        assert!(!sector_is_conquerable(SectorId::FrontierBay));
        assert!(!sector_is_conquerable(SectorId::DefenseGate));
        assert!(sector_is_conquerable(SectorId::AmberBelt));
        assert!(sector_is_conquerable(SectorId::CrimsonRift));

        assert_eq!(
            stronghold_payout(SectorId::AmberBelt, false),
            (100_000, 300, 600)
        );
        assert_eq!(
            stronghold_payout(SectorId::AmberBelt, true),
            (50_000, 150, 300)
        );
        assert_eq!(
            stronghold_payout(SectorId::CrimsonRift, false),
            (250_000, 600, 1_200)
        );
        assert_eq!(
            stronghold_payout(SectorId::CrimsonRift, true),
            (125_000, 300, 600)
        );

        let none: Vec<SectorId> = Vec::new();
        assert_eq!(sector_mining_bonus_mult(SectorId::AmberBelt, &none), 1.0);
        assert_eq!(flagship_conquest_damage_mult(&none), 1.0);
        assert!(sector_can_experience_raids(SectorId::AmberBelt, &none));
        assert!(sector_can_experience_raids(SectorId::CrimsonRift, &none));

        let amber_only = vec![SectorId::AmberBelt];
        assert!((sector_mining_bonus_mult(SectorId::AmberBelt, &amber_only) - 1.25).abs() < 1e-6);
        assert_eq!(
            sector_mining_bonus_mult(SectorId::CrimsonRift, &amber_only),
            1.0
        );
        assert_eq!(flagship_conquest_damage_mult(&amber_only), 1.0);
        assert!(!sector_can_experience_raids(
            SectorId::AmberBelt,
            &amber_only
        ));
        assert!(sector_can_experience_raids(
            SectorId::CrimsonRift,
            &amber_only
        ));

        let both = vec![SectorId::AmberBelt, SectorId::CrimsonRift];
        assert!((flagship_conquest_damage_mult(&both) - 1.15).abs() < 1e-6);
        assert!(!sector_can_experience_raids(SectorId::CrimsonRift, &both));
    }
}
