//! Chamfered sci-fi Safe Zone barrier and radial-fading Tactical Command coordinate grid gizmos.

use bevy::prelude::*;
use domain::models::Rect;
use sim::WorldConfig;

use super::{TACTICAL_GRID_CELL_PX, ViewportAabb};

/// Draws the Frontier Bay safe-zone barrier as a chamfered octagon with an inner double-line,
/// breathing corner pylon diamonds, and subtle traveling edge ticks.
pub(super) fn draw_safe_zone_perimeter(gizmos: &mut Gizmos, rect: Rect, t: f32) {
    let x0 = rect.x;
    let x1 = rect.x + rect.width;
    let y0 = rect.y;
    let y1 = rect.y + rect.height;
    let c = 28.0_f32.min(rect.width * 0.2).min(rect.height * 0.2);

    let outer_pts = [
        Vec2::new(x0 + c, y0),
        Vec2::new(x1 - c, y0),
        Vec2::new(x1, y0 + c),
        Vec2::new(x1, y1 - c),
        Vec2::new(x1 - c, y1),
        Vec2::new(x0 + c, y1),
        Vec2::new(x0, y1 - c),
        Vec2::new(x0, y0 + c),
    ];
    let outer_col = Color::srgba(0.15, 2.1, 1.05, 0.78);
    for i in 0..outer_pts.len() {
        gizmos.line_2d(
            outer_pts[i],
            outer_pts[(i + 1) % outer_pts.len()],
            outer_col,
        );
    }

    // Subtle inner double-line inset (`8px` inward)
    let ins = 8.0_f32;
    let ci = (c - ins * 0.5).max(4.0);
    let inner_pts = [
        Vec2::new(x0 + ins + ci, y0 + ins),
        Vec2::new(x1 - ins - ci, y0 + ins),
        Vec2::new(x1 - ins, y0 + ins + ci),
        Vec2::new(x1 - ins, y1 - ins - ci),
        Vec2::new(x1 - ins - ci, y1 - ins),
        Vec2::new(x0 + ins + ci, y1 - ins),
        Vec2::new(x0 + ins, y1 - ins - ci),
        Vec2::new(x0 + ins, y0 + ins + ci),
    ];
    let inner_col = Color::srgba(0.15, 1.9, 1.15, 0.28);
    for i in 0..inner_pts.len() {
        gizmos.line_2d(
            inner_pts[i],
            inner_pts[(i + 1) % inner_pts.len()],
            inner_col,
        );
    }

    // Glowing corner pylon diamonds at all 4 chamfered corners with slow breathing pulse
    let pulse = 0.70 + 0.30 * (t * 2.5).sin();
    let pylon_r = 7.5 + 2.0 * pulse;
    let pylon_col = Color::srgba(0.35 * pulse + 0.15, 2.6 * pulse, 2.1 * pulse, 0.90);
    let corners = [
        Vec2::new(x0 + c * 0.5, y0 + c * 0.5),
        Vec2::new(x1 - c * 0.5, y0 + c * 0.5),
        Vec2::new(x1 - c * 0.5, y1 - c * 0.5),
        Vec2::new(x0 + c * 0.5, y1 - c * 0.5),
    ];
    for p in corners {
        let d = [
            p + Vec2::new(pylon_r, 0.0),
            p + Vec2::new(0.0, pylon_r),
            p + Vec2::new(-pylon_r, 0.0),
            p + Vec2::new(0.0, -pylon_r),
        ];
        for i in 0..4 {
            gizmos.line_2d(d[i], d[(i + 1) % 4], pylon_col);
        }
    }

    // Clean animated directional perimeter ticks traveling subtly along the 4 straight edges
    let tick_col = Color::srgba(0.30, 2.5, 1.8, 0.65);
    let tick_phase = (t * 0.12).fract();
    let tick_count = 3usize;
    let tick_len = 22.0_f32;
    let h_span = (x1 - c) - (x0 + c);
    let v_span = (y1 - c) - (y0 + c);
    for i in 0..tick_count {
        let frac = (tick_phase + (i as f32) / (tick_count as f32)).fract();
        if h_span > tick_len {
            let hx = (x0 + c) + frac * (h_span - tick_len);
            gizmos.line_2d(Vec2::new(hx, y0), Vec2::new(hx + tick_len, y0), tick_col);
            let top_x = (x1 - c) - frac * (h_span - tick_len);
            gizmos.line_2d(
                Vec2::new(top_x, y1),
                Vec2::new(top_x - tick_len, y1),
                tick_col,
            );
        }
        if v_span > tick_len {
            let ry = (y0 + c) + frac * (v_span - tick_len);
            gizmos.line_2d(Vec2::new(x1, ry), Vec2::new(x1, ry + tick_len), tick_col);
            let ly = (y1 - c) - frac * (v_span - tick_len);
            gizmos.line_2d(Vec2::new(x0, ly), Vec2::new(x0, ly - tick_len), tick_col);
        }
    }
}

/// Draws a viewport-clipped Tactical Command coordinate grid with radial edge fade
/// and crisp `+` crosshair ticks at major `4x4` intersections near the camera center.
pub(super) fn draw_tactical_grid_overlay(
    gizmos: &mut Gizmos,
    config: &WorldConfig,
    aabb: ViewportAabb,
) {
    let bounds = config.world_bounds();
    let min_x = aabb.min.x.max(bounds.min_x);
    let max_x = aabb.max.x.min(bounds.max_x);
    let min_y = aabb.min.y.max(bounds.min_y);
    let max_y = aabb.max.y.min(bounds.max_y);

    if min_x >= max_x || min_y >= max_y {
        return;
    }

    let center = (aabb.min + aabb.max) * 0.5;
    let half_extent = ((aabb.max - aabb.min) * 0.5).max(Vec2::splat(1.0));
    let fade_alpha = |p: Vec2, center_alpha: f32| -> f32 {
        let norm = ((p - center) / half_extent).length().clamp(0.0, 1.0);
        center_alpha * (1.0 - norm) + 0.06 * norm
    };

    let start_gx = (min_x / TACTICAL_GRID_CELL_PX).ceil() as i32;
    let end_gx = (max_x / TACTICAL_GRID_CELL_PX).floor() as i32;
    let start_gy = (min_y / TACTICAL_GRID_CELL_PX).ceil() as i32;
    let end_gy = (max_y / TACTICAL_GRID_CELL_PX).floor() as i32;

    // Vertical lines segmented per cell with radial edge fade
    for gx in start_gx..=end_gx {
        let x = gx as f32 * TACTICAL_GRID_CELL_PX;
        let is_major = gx % 4 == 0;
        let (rgb, center_alpha) = if is_major {
            ((0.22, 1.15, 1.35), 0.34)
        } else {
            ((0.14, 0.85, 1.0), 0.18)
        };
        let mut y = min_y;
        while y < max_y {
            let next_y = (y + TACTICAL_GRID_CELL_PX).min(max_y);
            let mid = Vec2::new(x, (y + next_y) * 0.5);
            let a = fade_alpha(mid, center_alpha);
            gizmos.line_2d(
                Vec2::new(x, y),
                Vec2::new(x, next_y),
                Color::srgba(rgb.0, rgb.1, rgb.2, a),
            );
            y = next_y;
        }
    }

    // Horizontal lines segmented per cell with radial edge fade
    for gy in start_gy..=end_gy {
        let y = gy as f32 * TACTICAL_GRID_CELL_PX;
        let is_major = gy % 4 == 0;
        let (rgb, center_alpha) = if is_major {
            ((0.22, 1.15, 1.35), 0.34)
        } else {
            ((0.14, 0.85, 1.0), 0.18)
        };
        let mut x = min_x;
        while x < max_x {
            let next_x = (x + TACTICAL_GRID_CELL_PX).min(max_x);
            let mid = Vec2::new((x + next_x) * 0.5, y);
            let a = fade_alpha(mid, center_alpha);
            gizmos.line_2d(
                Vec2::new(x, y),
                Vec2::new(next_x, y),
                Color::srgba(rgb.0, rgb.1, rgb.2, a),
            );
            x = next_x;
        }
    }

    // Tiny crisp `+` crosshair ticks at visible major 4x4 intersections near the center
    let tick_r = 6.0_f32;
    let tick_col = Color::srgba(0.35, 1.9, 2.2, 0.48);
    for gx in start_gx..=end_gx {
        if gx % 4 != 0 {
            continue;
        }
        let x = gx as f32 * TACTICAL_GRID_CELL_PX;
        for gy in start_gy..=end_gy {
            if gy % 4 != 0 {
                continue;
            }
            let y = gy as f32 * TACTICAL_GRID_CELL_PX;
            let p = Vec2::new(x, y);
            if ((p - center) / half_extent).length() < 0.75 {
                gizmos.line_2d(
                    p + Vec2::new(-tick_r, 0.0),
                    p + Vec2::new(tick_r, 0.0),
                    tick_col,
                );
                gizmos.line_2d(
                    p + Vec2::new(0.0, -tick_r),
                    p + Vec2::new(0.0, tick_r),
                    tick_col,
                );
            }
        }
    }
}
