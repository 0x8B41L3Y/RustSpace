//! Viewport-culled 2D world Gizmos: floating HP/shield bars, aiming reticle, sniper telegraphs,
//! shield tethers, proximity mine trigger rings, and Tactical Command coordinate grid overlay.

mod build_ghost;
mod overlays;
mod world;

use bevy::prelude::*;
use domain::models::Position;

pub use world::{GizmoWorldState, draw_world_gizmos};

const CULL_MARGIN_PX: f32 = 120.0;
const TACTICAL_GRID_CELL_PX: f32 = 256.0;

#[derive(Clone, Copy)]
pub(crate) struct ViewportAabb {
    pub(crate) min: Vec2,
    pub(crate) max: Vec2,
}

impl ViewportAabb {
    #[inline]
    #[must_use]
    pub(crate) fn contains(self, pos: Vec2) -> bool {
        pos.x >= self.min.x && pos.x <= self.max.x && pos.y >= self.min.y && pos.y <= self.max.y
    }

    #[inline]
    #[must_use]
    pub(crate) fn contains_with_margin(self, pos: Vec2, extra_margin: f32) -> bool {
        pos.x >= self.min.x - extra_margin
            && pos.x <= self.max.x + extra_margin
            && pos.y >= self.min.y - extra_margin
            && pos.y <= self.max.y + extra_margin
    }
}

pub(crate) fn compute_visible_aabb_with_margin(
    cam_transform: &Transform,
    projection: &Projection,
    margin_px: f32,
) -> ViewportAabb {
    let center = cam_transform.translation.truncate();
    if let Projection::Orthographic(ortho) = projection
        && ortho.area.width() > 1.0
        && ortho.area.height() > 1.0
    {
        return ViewportAabb {
            min: center + ortho.area.min - Vec2::splat(margin_px),
            max: center + ortho.area.max + Vec2::splat(margin_px),
        };
    }
    let fallback_half = Vec2::new(1400.0, 900.0);
    ViewportAabb {
        min: center - fallback_half - Vec2::splat(margin_px),
        max: center + fallback_half + Vec2::splat(margin_px),
    }
}

pub(crate) fn compute_visible_aabb(
    cam_transform: &Transform,
    projection: &Projection,
) -> ViewportAabb {
    compute_visible_aabb_with_margin(cam_transform, projection, CULL_MARGIN_PX)
}

#[derive(Default)]
pub struct BuildGhostScratch {
    existing_hubs: Vec<Position>,
    existing_other: Vec<Position>,
}
