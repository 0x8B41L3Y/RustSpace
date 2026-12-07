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
pub struct SpatialGrid<Id: Copy + Eq> {
    cell_size: f32,
    inv_cell_size: f32,
    cells: HashMap<(i32, i32), Vec<Id>>,
}

impl<Id: Copy + Eq> Default for SpatialGrid<Id> {
    fn default() -> Self {
        Self::new(DEFAULT_SPATIAL_CELL_SIZE)
    }
}

impl<Id: Copy + Eq> SpatialGrid<Id> {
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
    pub fn insert(&mut self, id: Id, pos: Position, radius: f32) {
        let r = if radius.is_finite() {
            radius.max(0.0)
        } else {
            0.0
        };
        let (min_cx, max_cx, min_cy, max_cy) =
            self.aabb_cell_range(pos.x - r, pos.x + r, pos.y - r, pos.y + r);

        for cy in min_cy..=max_cy {
            for cx in min_cx..=max_cx {
                self.cells.entry((cx, cy)).or_default().push(id);
            }
        }
    }

    /// Populates `out` with deduplicated candidate IDs from all cells overlapping
    /// the circle centered at `center` with `radius`. Clears `out` first.
    pub fn query_radius(&self, center: Position, radius: f32, out: &mut Vec<Id>) {
        out.clear();
        let r = if radius.is_finite() {
            radius.max(0.0)
        } else {
            0.0
        };
        let (min_cx, max_cx, min_cy, max_cy) =
            self.aabb_cell_range(center.x - r, center.x + r, center.y - r, center.y + r);

        self.collect_cells(min_cx, max_cx, min_cy, max_cy, out);
    }

    /// Populates `out` with deduplicated candidate IDs from all cells overlapping
    /// the padded axis-aligned bounding box of the line segment `start..=end`. Clears `out` first.
    pub fn query_segment(&self, start: Position, end: Position, padding: f32, out: &mut Vec<Id>) {
        out.clear();
        let pad = if padding.is_finite() {
            padding.max(0.0)
        } else {
            0.0
        };
        let min_x = start.x.min(end.x) - pad;
        let max_x = start.x.max(end.x) + pad;
        let min_y = start.y.min(end.y) - pad;
        let max_y = start.y.max(end.y) + pad;

        let (min_cx, max_cx, min_cy, max_cy) = self.aabb_cell_range(min_x, max_x, min_y, max_y);
        self.collect_cells(min_cx, max_cx, min_cy, max_cy, out);
    }

    #[inline]
    fn cell_coord(&self, coord: f32) -> i32 {
        (coord * self.inv_cell_size).floor() as i32
    }

    #[inline]
    fn aabb_cell_range(
        &self,
        min_x: f32,
        max_x: f32,
        min_y: f32,
        max_y: f32,
    ) -> (i32, i32, i32, i32) {
        (
            self.cell_coord(min_x),
            self.cell_coord(max_x),
            self.cell_coord(min_y),
            self.cell_coord(max_y),
        )
    }

    fn collect_cells(&self, min_cx: i32, max_cx: i32, min_cy: i32, max_cy: i32, out: &mut Vec<Id>) {
        for cy in min_cy..=max_cy {
            for cx in min_cx..=max_cx {
                if let Some(bucket) = self.cells.get(&(cx, cy)) {
                    for &id in bucket {
                        if !out.contains(&id) {
                            out.push(id);
                        }
                    }
                }
            }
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
}
