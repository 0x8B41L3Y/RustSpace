//! Pure Rust 2D uniform spatial hash grid for fast `O(N)` broad-phase queries.
//!
//! Zero `bevy` dependencies. Reusable across combat, projectiles, weapons, and AI.

use std::collections::HashMap;

use crate::models::Position;

/// Default uniform grid cell size in world units (pixels).
pub const DEFAULT_SPATIAL_CELL_SIZE: f32 = 256.0;

/// 2D uniform spatial hash grid storing generic copyable entity IDs.
///
/// Buckets are retained across [`SpatialGrid::clear`] calls to avoid per-tick
/// heap allocations in high-entity simulations.
#[derive(Debug, Clone)]
pub struct SpatialGrid<Id: Copy + Eq + Ord> {
    cell_size: f32,
    inv_cell_size: f32,
    cells: HashMap<(i32, i32), Vec<Id>>,
}

impl<Id: Copy + Eq + Ord> Default for SpatialGrid<Id> {
    fn default() -> Self {
        Self::new(DEFAULT_SPATIAL_CELL_SIZE)
    }
}

impl<Id: Copy + Eq + Ord> SpatialGrid<Id> {
    /// Creates a new spatial grid with the given positive `cell_size`.
    /// Falls back to [`DEFAULT_SPATIAL_CELL_SIZE`] if `cell_size` is non-positive or non-finite.
    #[must_use]
    pub fn new(cell_size: f32) -> Self {
        let valid_size = if cell_size.is_finite() && cell_size > 0.0 {
            cell_size
        } else {
            DEFAULT_SPATIAL_CELL_SIZE
        };
        Self {
            cell_size: valid_size,
            inv_cell_size: 1.0 / valid_size,
            cells: HashMap::new(),
        }
    }

    /// Returns the configured cell size in world units.
    #[must_use]
    pub const fn cell_size(&self) -> f32 {
        self.cell_size
    }

    /// Clears all entries while retaining allocated `HashMap` and `Vec` bucket capacity.
    pub fn clear(&mut self) {
        for bucket in self.cells.values_mut() {
            bucket.clear();
        }
    }

    /// Inserts `id` into every cell overlapped by the circle's axis-aligned bounding box
    /// `[pos.x - r, pos.x + r] x [pos.y - r, pos.y + r]`.
    /// Ignores non-finite coordinates or non-finite/negative radii.
    pub fn insert(&mut self, id: Id, pos: Position, radius: f32) {
        if !pos.x.is_finite() || !pos.y.is_finite() || !radius.is_finite() || radius < 0.0 {
            return;
        }
        let Some((min_cx, max_cx, min_cy, max_cy)) = self.aabb_cell_range(
            pos.x - radius,
            pos.x + radius,
            pos.y - radius,
            pos.y + radius,
        ) else {
            return;
        };

        for cy in min_cy..=max_cy {
            for cx in min_cx..=max_cx {
                self.cells.entry((cx, cy)).or_default().push(id);
            }
        }
    }

    /// Populates `out` with deduplicated candidate IDs from all cells overlapping
    /// the circle centered at `center` with `radius`. Clears `out` first.
    /// Returns empty results if coordinates or radius are non-finite or radius is negative.
    pub fn query_radius(&self, center: Position, radius: f32, out: &mut Vec<Id>) {
        out.clear();
        if !center.x.is_finite() || !center.y.is_finite() || !radius.is_finite() || radius < 0.0 {
            return;
        }
        let Some((min_cx, max_cx, min_cy, max_cy)) = self.aabb_cell_range(
            center.x - radius,
            center.x + radius,
            center.y - radius,
            center.y + radius,
        ) else {
            return;
        };

        self.collect_cells(min_cx, max_cx, min_cy, max_cy, out);
    }

    /// Populates `out` with deduplicated candidate IDs from all cells overlapping
    /// the padded axis-aligned bounding box of the line segment `start..=end`. Clears `out` first.
    /// Returns empty results if any endpoint or padding is non-finite or padding is negative.
    pub fn query_segment(&self, start: Position, end: Position, padding: f32, out: &mut Vec<Id>) {
        out.clear();
        if !start.x.is_finite()
            || !start.y.is_finite()
            || !end.x.is_finite()
            || !end.y.is_finite()
            || !padding.is_finite()
            || padding < 0.0
        {
            return;
        }
        let min_x = start.x.min(end.x) - padding;
        let max_x = start.x.max(end.x) + padding;
        let min_y = start.y.min(end.y) - padding;
        let max_y = start.y.max(end.y) + padding;

        let Some((min_cx, max_cx, min_cy, max_cy)) =
            self.aabb_cell_range(min_x, max_x, min_y, max_y)
        else {
            return;
        };
        self.collect_cells(min_cx, max_cx, min_cy, max_cy, out);
    }

    #[inline]
    fn aabb_cell_range(
        &self,
        min_x: f32,
        max_x: f32,
        min_y: f32,
        max_y: f32,
    ) -> Option<(i32, i32, i32, i32)> {
        let s_min_x = min_x * self.inv_cell_size;
        let s_max_x = max_x * self.inv_cell_size;
        let s_min_y = min_y * self.inv_cell_size;
        let s_max_y = max_y * self.inv_cell_size;
        if !s_min_x.is_finite()
            || !s_max_x.is_finite()
            || !s_min_y.is_finite()
            || !s_max_y.is_finite()
        {
            return None;
        }
        Some((
            s_min_x.floor() as i32,
            s_max_x.floor() as i32,
            s_min_y.floor() as i32,
            s_max_y.floor() as i32,
        ))
    }

    fn collect_cells(&self, min_cx: i32, max_cx: i32, min_cy: i32, max_cy: i32, out: &mut Vec<Id>) {
        for cy in min_cy..=max_cy {
            for cx in min_cx..=max_cx {
                if let Some(bucket) = self.cells.get(&(cx, cy)) {
                    out.extend_from_slice(bucket);
                }
            }
        }
        if out.len() > 1 {
            out.sort_unstable();
            out.dedup();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_and_multi_cell_insertion_and_deduplication() {
        let mut grid: SpatialGrid<u32> = SpatialGrid::new(100.0);
        // Single-cell entity well inside cell (0, 0)
        grid.insert(1, Position::new(50.0, 50.0), 10.0);
        // Multi-cell entity straddling cell boundary at x=100, y=100 (covers 4 cells)
        grid.insert(2, Position::new(100.0, 100.0), 25.0);

        let mut out = Vec::new();
        grid.query_radius(Position::new(100.0, 100.0), 60.0, &mut out);

        assert!(out.contains(&1));
        assert!(out.contains(&2));
        // Entity 2 was inserted into 4 cells, but must appear only once in output
        assert_eq!(out.iter().filter(|&&id| id == 2).count(), 1);
    }

    #[test]
    fn boundary_straddling_large_radius_is_found_from_distant_edge() {
        let mut grid: SpatialGrid<u32> = SpatialGrid::new(256.0);
        // Giant structure/boss centered at (512, 512) with radius 300 -> spans cells 0..=3
        grid.insert(42, Position::new(512.0, 512.0), 300.0);

        let mut out = Vec::new();
        // Query near the far edge of the giant entity's footprint (x=220, y=220 -> cell (0, 0))
        grid.query_radius(Position::new(220.0, 220.0), 10.0, &mut out);
        assert_eq!(out, vec![42]);
    }

    #[test]
    fn zero_result_queries_clear_output_buffer() {
        let mut grid: SpatialGrid<u32> = SpatialGrid::new(256.0);
        grid.insert(7, Position::new(100.0, 100.0), 20.0);

        let mut out = vec![999];
        grid.query_radius(Position::new(2000.0, 2000.0), 50.0, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn segment_query_finds_entities_along_beam_and_deduplicates() {
        let mut grid: SpatialGrid<u32> = SpatialGrid::new(100.0);
        grid.insert(1, Position::new(50.0, 50.0), 15.0);
        grid.insert(2, Position::new(250.0, 60.0), 20.0);
        grid.insert(3, Position::new(400.0, 55.0), 60.0); // straddles multiple cells
        grid.insert(4, Position::new(250.0, 500.0), 15.0); // far away

        let mut out = Vec::new();
        grid.query_segment(
            Position::new(0.0, 50.0),
            Position::new(450.0, 50.0),
            20.0,
            &mut out,
        );

        assert!(out.contains(&1));
        assert!(out.contains(&2));
        assert!(out.contains(&3));
        assert!(!out.contains(&4));
        assert_eq!(out.iter().filter(|&&id| id == 3).count(), 1);
    }

    #[test]
    fn clear_empties_entries_and_reuses_bucket_allocations() {
        let mut grid: SpatialGrid<u32> = SpatialGrid::new(256.0);
        grid.insert(10, Position::new(100.0, 100.0), 10.0);
        grid.insert(11, Position::new(120.0, 120.0), 10.0);

        let bucket_count_before = grid.cells.len();
        let cap_before = grid.cells[&(0, 0)].capacity();
        assert!(cap_before >= 2);

        grid.clear();

        // Buckets are retained with capacity intact, but contain no entries
        assert_eq!(grid.cells.len(), bucket_count_before);
        assert_eq!(grid.cells[&(0, 0)].capacity(), cap_before);
        assert!(grid.cells[&(0, 0)].is_empty());

        let mut out = Vec::new();
        grid.query_radius(Position::new(100.0, 100.0), 50.0, &mut out);
        assert!(out.is_empty());

        // Re-inserting works cleanly
        grid.insert(20, Position::new(110.0, 110.0), 10.0);
        grid.query_radius(Position::new(100.0, 100.0), 50.0, &mut out);
        assert_eq!(out, vec![20]);
    }

    #[test]
    fn negative_coordinates_and_invalid_cell_size_are_handled_safely() {
        let mut grid: SpatialGrid<u32> = SpatialGrid::new(-10.0);
        assert_eq!(grid.cell_size(), DEFAULT_SPATIAL_CELL_SIZE);

        grid.insert(5, Position::new(-150.0, -300.0), 20.0);
        let mut out = Vec::new();
        grid.query_radius(Position::new(-150.0, -300.0), 30.0, &mut out);
        assert_eq!(out, vec![5]);
    }

    #[test]
    fn non_finite_and_negative_inputs_are_ignored_safely_with_multi_cell_dedup() {
        let mut grid: SpatialGrid<u32> = SpatialGrid::new(100.0);
        // Valid multi-cell entities (each overlaps multiple 100x100 cells)
        grid.insert(10, Position::new(100.0, 100.0), 60.0);
        grid.insert(20, Position::new(150.0, 150.0), 75.0);

        // Non-finite coords, radii, and negative radii must be ignored without panicking/hanging
        grid.insert(91, Position::new(f32::NAN, 100.0), 20.0);
        grid.insert(92, Position::new(100.0, f32::INFINITY), 20.0);
        grid.insert(93, Position::new(f32::NEG_INFINITY, 100.0), 20.0);
        grid.insert(94, Position::new(100.0, 100.0), f32::NAN);
        grid.insert(95, Position::new(100.0, 100.0), f32::INFINITY);
        grid.insert(96, Position::new(100.0, 100.0), -10.0);
        grid.insert(97, Position::new(f32::MAX, f32::MAX), f32::MAX);

        let mut out = vec![999];
        grid.query_radius(Position::new(f32::NAN, 100.0), 200.0, &mut out);
        assert!(out.is_empty());
        out.push(999);
        grid.query_radius(Position::new(100.0, 100.0), f32::INFINITY, &mut out);
        assert!(out.is_empty());
        out.push(999);
        grid.query_radius(Position::new(100.0, 100.0), -5.0, &mut out);
        assert!(out.is_empty());

        out.push(999);
        grid.query_segment(
            Position::new(f32::NAN, 0.0),
            Position::new(200.0, 200.0),
            20.0,
            &mut out,
        );
        assert!(out.is_empty());
        out.push(999);
        grid.query_segment(
            Position::new(0.0, 0.0),
            Position::new(f32::INFINITY, 200.0),
            20.0,
            &mut out,
        );
        assert!(out.is_empty());
        out.push(999);
        grid.query_segment(
            Position::new(0.0, 0.0),
            Position::new(200.0, 200.0),
            f32::INFINITY,
            &mut out,
        );
        assert!(out.is_empty());
        out.push(999);
        grid.query_segment(
            Position::new(0.0, 0.0),
            Position::new(200.0, 200.0),
            -1.0,
            &mut out,
        );
        assert!(out.is_empty());

        // Valid multi-cell queries still find only valid entries, deduplicated cleanly
        grid.query_radius(Position::new(125.0, 125.0), 150.0, &mut out);
        assert_eq!(out, vec![10, 20]);

        grid.query_segment(
            Position::new(0.0, 0.0),
            Position::new(300.0, 300.0),
            50.0,
            &mut out,
        );
        assert_eq!(out, vec![10, 20]);
    }
}
