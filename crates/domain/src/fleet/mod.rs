//! Pure Rust Personal Fleet unit definitions, canonical kind tables,
//! hull command capacities, stances, and assignment roles.
//!
//! Zero `bevy` dependencies.

mod kinematics;
mod pools;

pub use kinematics::{
    MAX_BOID_NEIGHBORS, calculate_boid_separation, calculate_escort_slot_position,
    calculate_fleet_move_velocity, calculate_garrison_patrol_position,
    calculate_grid_formation_offsets, calculate_sweep_patrol_waypoint, calculate_transit_duration,
    rect_from_drag_points,
};
pub use pools::{
    EmpireReservePool, ReinforcementDecision, SavedGarrisonUnit, SectorSweepOrder, TransitSquad,
    draft_sweep_composition_from_reserve, evaluate_sweep_reinforcement,
};

use serde::{Deserialize, Serialize};

use crate::models::LaserAmmoType;
use crate::progression::ShipHullId;
use crate::sector::SectorId;

/// Performance safety ceiling for total fleet units per sector (Flagship Wing + Garrisons).
pub const MAX_SECTOR_FLEET_UNITS: usize = 200;

/// Base global empire ship supply cap before Mining Hubs or conquered strongholds.
pub const BASE_EMPIRE_SUPPLY_CAP: usize = 30;

/// Additional global empire ship supply cap granted by each owned Mining Hub.
pub const SUPPLY_CAP_PER_MINING_HUB: usize = 25;

/// Additional global empire ship supply cap granted by each conquered stronghold.
pub const SUPPLY_CAP_PER_STRONGHOLD: usize = 50;

/// Computes the global empire ship supply cap from owned Mining Hubs and conquered strongholds.
#[must_use]
pub const fn calculate_global_supply_cap(
    mining_hub_count: usize,
    conquered_strongholds: usize,
) -> usize {
    BASE_EMPIRE_SUPPLY_CAP
        .saturating_add(mining_hub_count.saturating_mul(SUPPLY_CAP_PER_MINING_HUB))
        .saturating_add(conquered_strongholds.saturating_mul(SUPPLY_CAP_PER_STRONGHOLD))
}

/// Recruitable Personal Fleet ship classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum FleetUnitKind {
    #[default]
    VanguardInterceptor,
    AegisSupportDrone,
    SiegeFrigate,
}

/// Canonical ordered list of all recruitable fleet unit classes.
pub const ALL_FLEET_UNIT_KINDS: [FleetUnitKind; 3] = [
    FleetUnitKind::VanguardInterceptor,
    FleetUnitKind::AegisSupportDrone,
    FleetUnitKind::SiegeFrigate,
];

impl FleetUnitKind {
    /// Total number of recruitable fleet unit classes.
    pub const COUNT: usize = ALL_FLEET_UNIT_KINDS.len();

    /// Returns the canonical table index (`0..Self::COUNT`) matching [`ALL_FLEET_UNIT_KINDS`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::VanguardInterceptor => 0,
            Self::AegisSupportDrone => 1,
            Self::SiegeFrigate => 2,
        }
    }

    /// Resolves a canonical table index back into a [`FleetUnitKind`].
    #[must_use]
    pub const fn from_index(index: usize) -> Option<Self> {
        if index < Self::COUNT {
            Some(ALL_FLEET_UNIT_KINDS[index])
        } else {
            None
        }
    }

    /// Returns the static metadata & balance table entry for `self`.
    #[must_use]
    pub const fn stats(self) -> FleetUnitStats {
        fleet_unit_stats(self)
    }
}

/// Static balance, cost, combat, and UI display metadata for a [`FleetUnitKind`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FleetUnitStats {
    pub kind: FleetUnitKind,
    pub display_name: &'static str,
    pub short_label: &'static str,
    pub short_code: &'static str,
    pub dispatch_label: &'static str,
    pub description: &'static str,
    pub command_cost: u32,
    /// Global Empire Supply slots consumed per unit (`1` per ship).
    pub supply_cost: u32,
    pub credit_cost: u32,
    pub scrap_cost: u32,
    pub quick_deploy_batch: u32,
    pub defender_power: f32,
    pub hp: f32,
    pub shield: f32,
    /// Movement speed in pixels per 60 Hz tick (matches alien/player speed convention).
    pub speed: f32,
    pub range: f32,
    /// Weapon damage per shot (`0.0` for non-combat support units).
    pub damage: f32,
    /// Weapon fire delay in seconds (`0.0` for non-combat support units).
    pub fire_delay_secs: f32,
    /// Shield restoration rate per second (`0.0` for non-support units).
    pub shield_heal_rate: f32,
    pub hit_radius: f32,
    pub projectile_ammo: LaserAmmoType,
    pub projectile_speed_mult: f32,
}

impl FleetUnitStats {
    /// Returns `true` for non-combat shield-support drones.
    #[must_use]
    pub const fn is_support(&self) -> bool {
        self.shield_heal_rate > 0.0
    }

    /// Returns `true` for heavy capital-class fleet hulls (`command_cost >= 3`).
    #[must_use]
    pub const fn is_capital(&self) -> bool {
        self.command_cost >= 3
    }
}

const FLEET_UNIT_STATS_TABLE: [FleetUnitStats; FleetUnitKind::COUNT] = [
    FleetUnitStats {
        kind: FleetUnitKind::VanguardInterceptor,
        display_name: "VANGUARD",
        short_label: "VANGUARD",
        short_code: "V",
        dispatch_label: "VANGUARDS",
        description: "Fast twin-wing escort interceptor with rapid pulse bolts.",
        command_cost: 1,
        supply_cost: 1,
        credit_cost: 8_000,
        scrap_cost: 15,
        quick_deploy_batch: 5,
        defender_power: 10.0,
        hp: 3_200.0,
        shield: 2_400.0,
        speed: 4.6,
        range: 360.0,
        damage: 650.0,
        fire_delay_secs: 0.55,
        shield_heal_rate: 0.0,
        hit_radius: 18.0,
        projectile_ammo: LaserAmmoType::Cryo,
        projectile_speed_mult: 1.0,
    },
    FleetUnitStats {
        kind: FleetUnitKind::AegisSupportDrone,
        display_name: "AEGIS DRONE",
        short_label: "AEGIS",
        short_code: "A",
        dispatch_label: "AEGIS",
        description: "Spinning support drone that recharges flagship & fleet shields.",
        command_cost: 2,
        supply_cost: 1,
        credit_cost: 15_000,
        scrap_cost: 30,
        quick_deploy_batch: 2,
        defender_power: 12.0,
        hp: 4_000.0,
        shield: 5_500.0,
        speed: 4.0,
        range: 340.0,
        damage: 0.0,
        fire_delay_secs: 0.0,
        shield_heal_rate: 550.0,
        hit_radius: 20.0,
        projectile_ammo: LaserAmmoType::Cryo,
        projectile_speed_mult: 1.0,
    },
    FleetUnitStats {
        kind: FleetUnitKind::SiegeFrigate,
        display_name: "SIEGE FRIGATE",
        short_label: "FRIGATE",
        short_code: "F",
        dispatch_label: "FRIGATES",
        description: "Heavy long-range gunship firing high-impact rail bolts.",
        command_cost: 3,
        supply_cost: 1,
        credit_cost: 28_000,
        scrap_cost: 60,
        quick_deploy_batch: 2,
        defender_power: 26.0,
        hp: 8_500.0,
        shield: 6_500.0,
        speed: 2.9,
        range: 560.0,
        damage: 1_900.0,
        fire_delay_secs: 1.25,
        shield_heal_rate: 0.0,
        hit_radius: 28.0,
        projectile_ammo: LaserAmmoType::Plasma,
        projectile_speed_mult: 1.25,
    },
];

/// Returns the static balance & cost definition for `kind`.
#[must_use]
pub const fn fleet_unit_stats(kind: FleetUnitKind) -> FleetUnitStats {
    FLEET_UNIT_STATS_TABLE[kind.index()]
}

/// Returns the 50% Credit refund granted when dismissing a fleet unit.
#[must_use]
pub const fn dismiss_credit_refund(kind: FleetUnitKind) -> u32 {
    fleet_unit_stats(kind).credit_cost / 2
}

/// Returns the maximum fleet Command Capacity supported by a playable [`ShipHullId`].
#[must_use]
pub const fn hull_command_capacity(hull: ShipHullId) -> u32 {
    match hull {
        ShipHullId::DartMk1 => 4,
        ShipHullId::Valkyrie => 6,
        ShipHullId::Bastion => 10,
        ShipHullId::AegisTitan => 16,
    }
}

/// Global stance applied to newly recruited or re-commanded Personal Fleet units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum FleetStance {
    #[default]
    Escort,
    Engage,
    Hold,
}

impl FleetStance {
    /// Returns `true` when `self` is the default (`Escort`) stance.
    #[must_use]
    pub const fn is_default(&self) -> bool {
        matches!(self, Self::Escort)
    }
}

/// Assignment role of a fleet unit: personal flagship escort wing, persistent sector garrison,
/// or autonomous sector sweep task force.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FleetAssignment {
    #[default]
    FlagshipWing,
    Garrison {
        sector: SectorId,
        hub_id: u64,
    },
    SectorSweep {
        sector: SectorId,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_fleet_unit_kinds_canonical_indexing_and_table_parity() {
        assert_eq!(ALL_FLEET_UNIT_KINDS.len(), FleetUnitKind::COUNT);
        for (expected_idx, &kind) in ALL_FLEET_UNIT_KINDS.iter().enumerate() {
            assert_eq!(kind.index(), expected_idx);
            assert_eq!(FleetUnitKind::from_index(expected_idx), Some(kind));
            let stats = fleet_unit_stats(kind);
            assert_eq!(stats.kind, kind);
            assert_eq!(kind.stats(), stats);
            assert!(!stats.display_name.is_empty());
            assert!(!stats.short_label.is_empty());
            assert!(!stats.short_code.is_empty());
            assert!(!stats.dispatch_label.is_empty());
            assert_eq!(stats.supply_cost, 1);
            assert!(stats.quick_deploy_batch > 0);
        }
        assert_eq!(FleetUnitKind::from_index(FleetUnitKind::COUNT), None);
        assert!(fleet_unit_stats(FleetUnitKind::AegisSupportDrone).is_support());
        assert!(!fleet_unit_stats(FleetUnitKind::VanguardInterceptor).is_support());
        assert!(fleet_unit_stats(FleetUnitKind::SiegeFrigate).is_capital());
        assert!(!fleet_unit_stats(FleetUnitKind::VanguardInterceptor).is_capital());
    }

    #[test]
    fn fleet_unit_stats_match_spec() {
        let vanguard = fleet_unit_stats(FleetUnitKind::VanguardInterceptor);
        assert_eq!(vanguard.command_cost, 1);
        assert_eq!(vanguard.credit_cost, 8_000);
        assert_eq!(vanguard.scrap_cost, 15);
        assert_eq!(vanguard.hp, 3_200.0);
        assert_eq!(vanguard.shield, 2_400.0);
        assert_eq!(vanguard.speed, 4.6);
        assert_eq!(vanguard.range, 360.0);
        assert_eq!(vanguard.damage, 650.0);
        assert_eq!(vanguard.fire_delay_secs, 0.55);
        assert_eq!(vanguard.hit_radius, 18.0);
        assert_eq!(vanguard.display_name, "VANGUARD");
        assert_eq!(
            dismiss_credit_refund(FleetUnitKind::VanguardInterceptor),
            4_000
        );

        let aegis = fleet_unit_stats(FleetUnitKind::AegisSupportDrone);
        assert_eq!(aegis.command_cost, 2);
        assert_eq!(aegis.credit_cost, 15_000);
        assert_eq!(aegis.scrap_cost, 30);
        assert_eq!(aegis.hp, 4_000.0);
        assert_eq!(aegis.shield, 5_500.0);
        assert_eq!(aegis.speed, 4.0);
        assert_eq!(aegis.range, 340.0);
        assert_eq!(aegis.shield_heal_rate, 550.0);
        assert_eq!(aegis.hit_radius, 20.0);
        assert_eq!(aegis.display_name, "AEGIS DRONE");
        assert_eq!(
            dismiss_credit_refund(FleetUnitKind::AegisSupportDrone),
            7_500
        );

        let siege = fleet_unit_stats(FleetUnitKind::SiegeFrigate);
        assert_eq!(siege.command_cost, 3);
        assert_eq!(siege.credit_cost, 28_000);
        assert_eq!(siege.scrap_cost, 60);
        assert_eq!(siege.hp, 8_500.0);
        assert_eq!(siege.shield, 6_500.0);
        assert_eq!(siege.speed, 2.9);
        assert_eq!(siege.range, 560.0);
        assert_eq!(siege.damage, 1_900.0);
        assert_eq!(siege.fire_delay_secs, 1.25);
        assert_eq!(siege.hit_radius, 28.0);
        assert_eq!(siege.display_name, "SIEGE FRIGATE");
        assert_eq!(dismiss_credit_refund(FleetUnitKind::SiegeFrigate), 14_000);
    }

    #[test]
    fn hull_command_capacities_match_progression() {
        assert_eq!(hull_command_capacity(ShipHullId::DartMk1), 4);
        assert_eq!(hull_command_capacity(ShipHullId::Valkyrie), 6);
        assert_eq!(hull_command_capacity(ShipHullId::Bastion), 10);
        assert_eq!(hull_command_capacity(ShipHullId::AegisTitan), 16);
    }

    #[test]
    fn global_supply_cap_scales_with_mining_hubs_and_strongholds() {
        assert_eq!(calculate_global_supply_cap(0, 0), BASE_EMPIRE_SUPPLY_CAP);
        assert_eq!(calculate_global_supply_cap(1, 0), 55);
        assert_eq!(calculate_global_supply_cap(2, 1), 130);
        assert_eq!(calculate_global_supply_cap(4, 2), 230);
    }
}
