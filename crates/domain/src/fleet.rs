//! Pure Rust Personal Fleet unit definitions, hull command capacities,
//! boid separation steering, and curved wingman formation math.
//!
//! Zero `bevy` dependencies.

use std::f32::consts::PI;

use serde::{Deserialize, Serialize};

use crate::models::{Position, Rect, Vec2D, Velocity};
use crate::progression::ShipHullId;
use crate::save::SavedFleetUnit;
use crate::sector::SectorId;

/// Performance safety ceiling for total fleet units per sector (Flagship Wing + Garrisons).
pub const MAX_SECTOR_FLEET_UNITS: usize = 200;

/// Maximum number of local neighbors evaluated per unit in boid separation to guarantee `O(N)`.
pub const MAX_BOID_NEIGHBORS: usize = 10;

/// Assignment role of a fleet unit: personal flagship escort wing or persistent sector garrison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FleetAssignment {
    #[default]
    FlagshipWing,
    Garrison {
        sector: SectorId,
        hub_id: u64,
    },
}

/// Persistent snapshot of a single garrisoned fleet unit stationed in an open sector.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SavedGarrisonUnit {
    pub kind: FleetUnitKind,
    pub hp: f32,
    pub shield: f32,
    pub hub_id: u64,
}

/// In-flight troop squad redeploying between sectors or hubs with a deterministic transit timer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitSquad {
    pub id: u64,
    pub from_sector: SectorId,
    pub to_sector: SectorId,
    pub target_hub_id: Option<u64>,
    pub units: Vec<SavedFleetUnit>,
    pub remaining_secs: f32,
    pub total_secs: f32,
}

/// Recruitable Personal Fleet ship classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum FleetUnitKind {
    #[default]
    VanguardInterceptor,
    AegisSupportDrone,
    SiegeFrigate,
}

/// Ordered list of all recruitable fleet unit classes (for shop/UI iteration).
pub const ALL_FLEET_UNIT_KINDS: [FleetUnitKind; 3] = [
    FleetUnitKind::VanguardInterceptor,
    FleetUnitKind::AegisSupportDrone,
    FleetUnitKind::SiegeFrigate,
];

/// Static balance, cost, and display stats for a [`FleetUnitKind`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FleetUnitStats {
    pub kind: FleetUnitKind,
    pub display_name: &'static str,
    pub description: &'static str,
    pub command_cost: u32,
    pub credit_cost: u32,
    pub scrap_cost: u32,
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
}

/// Returns the static balance & cost definition for `kind`.
#[must_use]
pub const fn fleet_unit_stats(kind: FleetUnitKind) -> FleetUnitStats {
    match kind {
        FleetUnitKind::VanguardInterceptor => FleetUnitStats {
            kind,
            display_name: "VANGUARD",
            description: "Fast twin-wing escort interceptor with rapid pulse bolts.",
            command_cost: 1,
            credit_cost: 8_000,
            scrap_cost: 15,
            hp: 3_200.0,
            shield: 2_400.0,
            speed: 4.6,
            range: 360.0,
            damage: 650.0,
            fire_delay_secs: 0.55,
            shield_heal_rate: 0.0,
            hit_radius: 18.0,
        },
        FleetUnitKind::AegisSupportDrone => FleetUnitStats {
            kind,
            display_name: "AEGIS DRONE",
            description: "Spinning support drone that recharges flagship & fleet shields.",
            command_cost: 2,
            credit_cost: 15_000,
            scrap_cost: 30,
            hp: 4_000.0,
            shield: 5_500.0,
            speed: 4.0,
            range: 340.0,
            damage: 0.0,
            fire_delay_secs: 0.0,
            shield_heal_rate: 550.0,
            hit_radius: 20.0,
        },
        FleetUnitKind::SiegeFrigate => FleetUnitStats {
            kind,
            display_name: "SIEGE FRIGATE",
            description: "Heavy long-range gunship firing high-impact rail bolts.",
            command_cost: 3,
            credit_cost: 28_000,
            scrap_cost: 60,
            hp: 8_500.0,
            shield: 6_500.0,
            speed: 2.9,
            range: 560.0,
            damage: 1_900.0,
            fire_delay_secs: 1.25,
            shield_heal_rate: 0.0,
            hit_radius: 28.0,
        },
    }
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

/// Computes a smooth boid separation repulsion vector away from all neighbors within
/// `separation_radius` so fleet units spread naturally instead of stacking on one pixel.
#[must_use]
pub fn calculate_boid_separation(
    unit_pos: Position,
    neighbor_positions: &[Position],
    separation_radius: f32,
) -> Vec2D {
    if !separation_radius.is_finite() || separation_radius <= 0.0 || neighbor_positions.is_empty() {
        return Vec2D::ZERO;
    }

    let radius_sq = separation_radius * separation_radius;
    let mut accum_x = 0.0_f32;
    let mut accum_y = 0.0_f32;

    for (idx, &neighbor) in neighbor_positions
        .iter()
        .take(MAX_BOID_NEIGHBORS)
        .enumerate()
    {
        let dx = unit_pos.x - neighbor.x;
        let dy = unit_pos.y - neighbor.y;
        let dist_sq = dx * dx + dy * dy;
        if dist_sq >= radius_sq {
            continue;
        }
        if dist_sq < 1e-6 {
            // Exact overlap: deterministic angular push so stacked units split apart cleanly.
            let angle = (idx as f32 + 1.0) * 2.399_963_1;
            accum_x += angle.cos();
            accum_y += angle.sin();
        } else {
            let dist = dist_sq.sqrt();
            let weight = 1.0 - (dist / separation_radius);
            accum_x += (dx / dist) * weight;
            accum_y += (dy / dist) * weight;
        }
    }

    let mag_sq = accum_x * accum_x + accum_y * accum_y;
    if mag_sq > 1.0 {
        let mag = mag_sq.sqrt();
        Vec2D::new(accum_x / mag, accum_y / mag)
    } else {
        Vec2D::new(accum_x, accum_y)
    }
}

/// Computes a clean curved wingman formation slot position behind and beside the flagship.
///
/// Units are arranged in concentric rear arcs (up to 6 units per arc) centered behind
/// `flagship_angle` (`flagship_angle + PI`).
#[must_use]
pub fn calculate_escort_slot_position(
    flagship_pos: Position,
    flagship_angle: f32,
    slot_index: usize,
    total_units: usize,
) -> Position {
    const UNITS_PER_ARC: usize = 6;
    const BASE_ARC_RADIUS: f32 = 95.0;
    const ARC_RING_SPACING: f32 = 68.0;
    const MAX_HALF_SPREAD_RAD: f32 = 1.15;

    let effective_total = total_units.max(slot_index + 1);
    let ring = slot_index / UNITS_PER_ARC;
    let idx_in_ring = slot_index % UNITS_PER_ARC;
    let remaining = effective_total - ring * UNITS_PER_ARC;
    let count_in_ring = remaining.min(UNITS_PER_ARC);

    let radius = BASE_ARC_RADIUS + (ring as f32) * ARC_RING_SPACING;
    let rear_angle = flagship_angle + PI;

    let angle_offset = if count_in_ring <= 1 {
        0.0
    } else {
        let half_spread = ((count_in_ring - 1) as f32 * 0.36).min(MAX_HALF_SPREAD_RAD);
        let t = (idx_in_ring as f32) / ((count_in_ring - 1) as f32);
        -half_spread + t * (2.0 * half_spread)
    };

    let slot_angle = rear_angle + angle_offset;
    Position::new(
        flagship_pos.x + slot_angle.cos() * radius,
        flagship_pos.y + slot_angle.sin() * radius,
    )
}

/// Computes fleet unit movement velocity toward `goal_pos` blended with boid `separation`,
/// smoothly decelerating inside `arrival_radius` while preserving separation repulsion.
#[must_use]
pub fn calculate_fleet_move_velocity(
    current_pos: Position,
    goal_pos: Position,
    separation: Vec2D,
    speed: f32,
    arrival_radius: f32,
) -> Velocity {
    if !speed.is_finite() || speed <= 0.0 {
        return Velocity::ZERO;
    }

    let dx = goal_pos.x - current_pos.x;
    let dy = goal_pos.y - current_pos.y;
    let dist_sq = dx * dx + dy * dy;
    let dist = dist_sq.sqrt();
    let safe_arrival = arrival_radius.max(0.0);

    let (goal_vx, goal_vy) = if dist <= safe_arrival || dist < 1e-4 {
        (0.0, 0.0)
    } else {
        let slow_radius = (safe_arrival * 2.5).max(40.0);
        let desired_speed = if dist < slow_radius {
            let factor = ((dist - safe_arrival) / (slow_radius - safe_arrival)).clamp(0.15, 1.0);
            speed * factor
        } else {
            speed
        };
        ((dx / dist) * desired_speed, (dy / dist) * desired_speed)
    };

    let sep_weight = speed * 0.85;
    let mut vx = goal_vx + separation.x * sep_weight;
    let mut vy = goal_vy + separation.y * sep_weight;

    let mag_sq = vx * vx + vy * vy;
    let max_speed = speed * 1.25;
    if mag_sq > max_speed * max_speed {
        let scale = max_speed / mag_sq.sqrt();
        vx *= scale;
        vy *= scale;
    }

    if mag_sq < 1e-6 {
        Velocity::ZERO
    } else {
        Velocity::new(vx, vy)
    }
}

/// Computes centered 2D grid formation offsets around a target waypoint so ordered
/// fleet units arrive in clean formation instead of stacking on a single pixel.
#[must_use]
pub fn calculate_grid_formation_offsets(unit_count: usize, spacing: f32) -> Vec<Vec2D> {
    if unit_count == 0 {
        return Vec::new();
    }
    if unit_count == 1 {
        return vec![Vec2D::ZERO];
    }

    let safe_spacing = if spacing.is_finite() && spacing > 0.0 {
        spacing
    } else {
        64.0
    };
    let cols = (unit_count as f32).sqrt().ceil() as usize;
    let rows = unit_count.div_ceil(cols);
    let mut offsets = Vec::with_capacity(unit_count);

    for idx in 0..unit_count {
        let row = idx / cols;
        let col = idx % cols;
        let count_in_row = (unit_count - row * cols).min(cols);
        let x = (col as f32 - (count_in_row - 1) as f32 * 0.5) * safe_spacing;
        let y = ((rows - 1) as f32 * 0.5 - row as f32) * safe_spacing;
        offsets.push(Vec2D::new(x, y));
    }
    offsets
}

/// Constructs an axis-aligned [`Rect`] from any two opposite drag corners regardless of drag direction.
#[must_use]
pub fn rect_from_drag_points(start: Position, end: Position) -> Rect {
    let min_x = start.x.min(end.x);
    let min_y = start.y.min(end.y);
    let max_x = start.x.max(end.x);
    let max_y = start.y.max(end.y);
    Rect::new(min_x, min_y, max_x - min_x, max_y - min_y)
}

/// Computes cross-sector or intra-sector troop transit duration in seconds.
///
/// - Same-sector hub relocation: `5.0s`
/// - Adjacent connected sectors (1 jump hop): `8.0s`
/// - Multi-hop trips (2+ jumps): `14.0s`
#[must_use]
pub const fn calculate_transit_duration(from: SectorId, to: SectorId) -> f32 {
    if matches!(
        (from, to),
        (SectorId::FrontierBay, SectorId::FrontierBay)
            | (SectorId::AmberBelt, SectorId::AmberBelt)
            | (SectorId::CrimsonRift, SectorId::CrimsonRift)
            | (SectorId::DefenseGate, SectorId::DefenseGate)
    ) {
        return 5.0;
    }

    let is_adjacent = matches!(
        (from, to),
        (SectorId::FrontierBay, SectorId::AmberBelt)
            | (SectorId::AmberBelt, SectorId::FrontierBay)
            | (SectorId::FrontierBay, SectorId::DefenseGate)
            | (SectorId::DefenseGate, SectorId::FrontierBay)
            | (SectorId::AmberBelt, SectorId::CrimsonRift)
            | (SectorId::CrimsonRift, SectorId::AmberBelt)
    );

    if is_adjacent { 8.0 } else { 14.0 }
}

/// Computes a garrison patrol orbit point around `hub_pos` at `orbit_angle` (radians) and `orbit_radius`.
#[must_use]
pub fn calculate_garrison_patrol_position(
    hub_pos: Position,
    orbit_angle: f32,
    orbit_radius: f32,
) -> Position {
    let safe_radius = if orbit_radius.is_finite() && orbit_radius > 0.0 {
        orbit_radius
    } else {
        0.0
    };
    let safe_angle = if orbit_angle.is_finite() {
        orbit_angle
    } else {
        0.0
    };
    Position::new(
        hub_pos.x + safe_angle.cos() * safe_radius,
        hub_pos.y + safe_angle.sin() * safe_radius,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::distance;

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
    fn boid_separation_pushes_away_from_close_neighbors_and_ignores_far() {
        let unit = Position::new(100.0, 100.0);
        let far_only = [Position::new(200.0, 100.0)];
        let sep_far = calculate_boid_separation(unit, &far_only, 65.0);
        assert_eq!(sep_far, Vec2D::ZERO);

        // Neighbor 20px to the right -> should push left (-X)
        let close_right = [Position::new(120.0, 100.0)];
        let sep_left = calculate_boid_separation(unit, &close_right, 65.0);
        assert!(sep_left.x < -0.5);
        assert!(sep_left.y.abs() < 1e-4);

        // Exact overlap -> non-zero deterministic separation push
        let overlap = [unit];
        let sep_overlap = calculate_boid_separation(unit, &overlap, 65.0);
        assert!(sep_overlap.length() > 0.5);
    }

    #[test]
    fn escort_formation_slots_are_curved_behind_flagship_and_distinct() {
        let flagship = Position::new(1_000.0, 1_000.0);
        // Facing +X (angle 0.0) -> slots should lie behind (x < flagship.x)
        let slots: Vec<Position> = (0..4)
            .map(|i| calculate_escort_slot_position(flagship, 0.0, i, 4))
            .collect();

        for s in &slots {
            assert!(
                s.x < flagship.x,
                "Escort slot {s:?} should be behind flagship facing +X"
            );
        }

        // All 4 slots must be well separated from each other
        for i in 0..slots.len() {
            for j in (i + 1)..slots.len() {
                assert!(
                    distance(slots[i], slots[j]) > 45.0,
                    "Slots {i} and {j} are too close"
                );
            }
        }

        // Rotating flagship by PI (facing -X) places single escort at +X
        let rear_slot = calculate_escort_slot_position(flagship, PI, 0, 1);
        assert!(rear_slot.x > flagship.x + 80.0);
        assert!((rear_slot.y - flagship.y).abs() < 1e-3);
    }

    #[test]
    fn fleet_move_velocity_advances_stops_on_arrival_and_blends_separation() {
        let start = Position::new(0.0, 0.0);
        let goal = Position::new(300.0, 0.0);
        let vel = calculate_fleet_move_velocity(start, goal, Vec2D::ZERO, 4.6, 16.0);
        assert!((vel.dx - 4.6).abs() < 1e-3);
        assert!(vel.dy.abs() < 1e-4);

        // Inside arrival radius with no separation -> zero velocity
        let arrived =
            calculate_fleet_move_velocity(Position::new(292.0, 0.0), goal, Vec2D::ZERO, 4.6, 16.0);
        assert_eq!(arrived, Velocity::ZERO);

        // Inside arrival radius with separation -> still pushes along separation
        let arrived_sep = calculate_fleet_move_velocity(
            Position::new(292.0, 0.0),
            goal,
            Vec2D::new(0.0, 1.0),
            4.6,
            16.0,
        );
        assert!(arrived_sep.dy > 2.0);
    }

    #[test]
    fn grid_formation_offsets_are_centered_and_non_overlapping() {
        assert!(calculate_grid_formation_offsets(0, 64.0).is_empty());
        assert_eq!(calculate_grid_formation_offsets(1, 64.0), vec![Vec2D::ZERO]);

        let offsets = calculate_grid_formation_offsets(4, 70.0);
        assert_eq!(offsets.len(), 4);

        // Centroid must be (0, 0)
        let avg_x: f32 = offsets.iter().map(|o| o.x).sum::<f32>() / 4.0;
        let avg_y: f32 = offsets.iter().map(|o| o.y).sum::<f32>() / 4.0;
        assert!(avg_x.abs() < 1e-4);
        assert!(avg_y.abs() < 1e-4);

        // Every pair must be at least `spacing` apart
        for i in 0..offsets.len() {
            for j in (i + 1)..offsets.len() {
                assert!(
                    distance(offsets[i], offsets[j]) >= 69.9,
                    "Formation offsets {i} and {j} are too close"
                );
            }
        }
    }

    #[test]
    fn rect_from_drag_points_handles_all_four_drag_directions() {
        let a = Position::new(100.0, 200.0);
        let b = Position::new(350.0, 450.0);
        let r1 = rect_from_drag_points(a, b);
        let r2 = rect_from_drag_points(b, a);
        let r3 = rect_from_drag_points(Position::new(100.0, 450.0), Position::new(350.0, 200.0));
        let r4 = rect_from_drag_points(Position::new(350.0, 200.0), Position::new(100.0, 450.0));

        for r in [r1, r2, r3, r4] {
            assert_eq!(r, Rect::new(100.0, 200.0, 250.0, 250.0));
            assert!(r.contains(Position::new(225.0, 325.0)));
            assert!(!r.contains(Position::new(50.0, 325.0)));
        }
    }

    #[test]
    fn transit_duration_scales_by_sector_hop_distance() {
        assert_eq!(
            calculate_transit_duration(SectorId::FrontierBay, SectorId::FrontierBay),
            5.0
        );
        assert_eq!(
            calculate_transit_duration(SectorId::AmberBelt, SectorId::AmberBelt),
            5.0
        );
        assert_eq!(
            calculate_transit_duration(SectorId::FrontierBay, SectorId::AmberBelt),
            8.0
        );
        assert_eq!(
            calculate_transit_duration(SectorId::AmberBelt, SectorId::CrimsonRift),
            8.0
        );
        assert_eq!(
            calculate_transit_duration(SectorId::FrontierBay, SectorId::CrimsonRift),
            14.0
        );
        assert_eq!(
            calculate_transit_duration(SectorId::CrimsonRift, SectorId::FrontierBay),
            14.0
        );
    }

    #[test]
    fn garrison_patrol_position_orbits_hub_at_exact_radius() {
        let hub = Position::new(1_000.0, 2_000.0);
        let east = calculate_garrison_patrol_position(hub, 0.0, 220.0);
        assert!((east.x - 1_220.0).abs() < 1e-3);
        assert!((east.y - 2_000.0).abs() < 1e-3);

        let north = calculate_garrison_patrol_position(hub, PI * 0.5, 220.0);
        assert!((north.x - 1_000.0).abs() < 1e-3);
        assert!((north.y - 2_220.0).abs() < 1e-3);
        assert!((distance(hub, north) - 220.0).abs() < 1e-3);
    }

    #[test]
    fn boid_separation_caps_neighbors_to_max_boid_neighbors() {
        let unit = Position::new(100.0, 100.0);
        // First MAX_BOID_NEIGHBORS neighbors are far away (ignored); a close neighbor after the cap
        // must not affect the result because iteration is strictly bounded by MAX_BOID_NEIGHBORS.
        let mut neighbors = vec![Position::new(500.0, 500.0); MAX_BOID_NEIGHBORS];
        neighbors.push(Position::new(110.0, 100.0));
        let sep = calculate_boid_separation(unit, &neighbors, 65.0);
        assert_eq!(sep, Vec2D::ZERO);
    }
}
