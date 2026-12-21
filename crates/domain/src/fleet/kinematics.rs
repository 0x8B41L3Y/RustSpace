//! Pure Rust fleet boid separation, wingman/grid formations, patrol waypoints,
//! RTS selection box geometry, and cross-sector transit duration math.

use std::f32::consts::PI;

use crate::models::{Position, Rect, Vec2D, Velocity};
use crate::sector::SectorId;

/// Maximum number of local neighbors evaluated per unit in boid separation to guarantee `O(N)`.
pub const MAX_BOID_NEIGHBORS: usize = 10;

/// Computes one of 6 well-spaced patrol waypoints across `world_bounds` so autonomous Sector Sweep
/// task forces continuously roam and clear all quadrants of a sector.
#[must_use]
pub fn calculate_sweep_patrol_waypoint(world_bounds: Rect, patrol_index: usize) -> Position {
    const WAYPOINTS: [(f32, f32); 6] = [
        (0.20, 0.25),
        (0.50, 0.22),
        (0.80, 0.25),
        (0.80, 0.75),
        (0.50, 0.78),
        (0.20, 0.75),
    ];
    let (fx, fy) = WAYPOINTS[patrol_index % WAYPOINTS.len()];
    Position::new(
        world_bounds.x + world_bounds.width * fx,
        world_bounds.y + world_bounds.height * fy,
    )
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
    fn boid_separation_pushes_away_from_close_neighbors_and_ignores_far() {
        let unit = Position::new(100.0, 100.0);
        let far_only = [Position::new(200.0, 100.0)];
        let sep_far = calculate_boid_separation(unit, &far_only, 65.0);
        assert_eq!(sep_far, Vec2D::ZERO);

        let close_right = [Position::new(120.0, 100.0)];
        let sep_left = calculate_boid_separation(unit, &close_right, 65.0);
        assert!(sep_left.x < -0.5);
        assert!(sep_left.y.abs() < 1e-4);

        let overlap = [unit];
        let sep_overlap = calculate_boid_separation(unit, &overlap, 65.0);
        assert!(sep_overlap.length() > 0.5);
    }

    #[test]
    fn escort_formation_slots_are_curved_behind_flagship_and_distinct() {
        let flagship = Position::new(1_000.0, 1_000.0);
        let slots: Vec<Position> = (0..4)
            .map(|i| calculate_escort_slot_position(flagship, 0.0, i, 4))
            .collect();

        for s in &slots {
            assert!(
                s.x < flagship.x,
                "Escort slot {s:?} should be behind flagship facing +X"
            );
        }

        for i in 0..slots.len() {
            for j in (i + 1)..slots.len() {
                assert!(
                    distance(slots[i], slots[j]) > 45.0,
                    "Slots {i} and {j} are too close"
                );
            }
        }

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

        let arrived =
            calculate_fleet_move_velocity(Position::new(292.0, 0.0), goal, Vec2D::ZERO, 4.6, 16.0);
        assert_eq!(arrived, Velocity::ZERO);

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

        let avg_x: f32 = offsets.iter().map(|o| o.x).sum::<f32>() / 4.0;
        let avg_y: f32 = offsets.iter().map(|o| o.y).sum::<f32>() / 4.0;
        assert!(avg_x.abs() < 1e-4);
        assert!(avg_y.abs() < 1e-4);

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
        let mut neighbors = vec![Position::new(500.0, 500.0); MAX_BOID_NEIGHBORS];
        neighbors.push(Position::new(110.0, 100.0));
        let sep = calculate_boid_separation(unit, &neighbors, 65.0);
        assert_eq!(sep, Vec2D::ZERO);
    }

    #[test]
    fn sweep_patrol_waypoints_are_bounded_and_distinct() {
        let bounds = Rect::new(0.0, 0.0, 6_000.0, 4_000.0);
        let pts: Vec<Position> = (0..6)
            .map(|i| calculate_sweep_patrol_waypoint(bounds, i))
            .collect();
        for p in &pts {
            assert!(bounds.contains(*p));
        }
        assert_ne!(pts[0], pts[1]);
        assert_ne!(pts[2], pts[3]);
        assert_eq!(pts[0], calculate_sweep_patrol_waypoint(bounds, 6));
    }
}
