//! Viewport-culled 2D world Gizmos: floating HP/shield bars, aiming reticle, sniper telegraphs,
//! shield tethers, proximity mine trigger rings, and Tactical Command coordinate grid overlay.

use bevy::prelude::*;
use domain::models::AlienType;
use sim::{
    AimState, Alien, Health, JumpGate, LootPickup, Player, Position2D, ProximityMine, Shield,
    ShieldTether, SniperTelegraph, WorldConfig, to_bevy_vec2,
};

use crate::input::ControlMode;

const CULL_MARGIN_PX: f32 = 120.0;
const TACTICAL_GRID_CELL_PX: f32 = 256.0;

#[derive(Clone, Copy)]
struct ViewportAabb {
    min: Vec2,
    max: Vec2,
}

impl ViewportAabb {
    #[inline]
    fn contains(self, pos: Vec2) -> bool {
        pos.x >= self.min.x && pos.x <= self.max.x && pos.y >= self.min.y && pos.y <= self.max.y
    }
}

fn compute_visible_aabb(cam_transform: &Transform, projection: &Projection) -> ViewportAabb {
    let center = cam_transform.translation.truncate();
    if let Projection::Orthographic(ortho) = projection
        && ortho.area.width() > 1.0
        && ortho.area.height() > 1.0
    {
        return ViewportAabb {
            min: center + ortho.area.min - Vec2::splat(CULL_MARGIN_PX),
            max: center + ortho.area.max + Vec2::splat(CULL_MARGIN_PX),
        };
    }
    let fallback_half = Vec2::new(1400.0, 900.0);
    ViewportAabb {
        min: center - fallback_half - Vec2::splat(CULL_MARGIN_PX),
        max: center + fallback_half + Vec2::splat(CULL_MARGIN_PX),
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn draw_world_gizmos(
    time: Res<Time>,
    mut gizmos: Gizmos,
    config: Res<WorldConfig>,
    control_mode: Res<ControlMode>,
    camera_q: Query<(&Transform, &Projection), With<Camera2d>>,
    player_q: Query<(&Position2D, &AimState, &Health, &Shield), With<Player>>,
    alien_q: Query<
        (
            &Alien,
            &Position2D,
            &Health,
            &Shield,
            Option<&SniperTelegraph>,
            Option<&ShieldTether>,
        ),
        With<Alien>,
    >,
    gate_q: Query<(&Position2D, &JumpGate)>,
    loot_q: Query<(&Position2D, &LootPickup)>,
    mine_q: Query<(&Position2D, &ProximityMine)>,
) {
    let visible = camera_q
        .single()
        .ok()
        .map(|(tf, proj)| compute_visible_aabb(tf, proj));

    // Tactical Command coordinate grid overlay (clipped to visible camera bounds & sector bounds)
    if *control_mode == ControlMode::TacticalCommand
        && let Some(aabb) = visible
    {
        draw_tactical_grid_overlay(&mut gizmos, &config, aabb);
    }

    if config.has_safe_zone {
        let safe_zone = config.safe_zone_rect();
        let safe_center = to_bevy_vec2(safe_zone.center());
        gizmos.rect_2d(
            Isometry2d::from_translation(safe_center),
            Vec2::new(safe_zone.width, safe_zone.height),
            Color::srgba(0.15, 1.8, 0.85, 0.7),
        );
    }

    // Rotating concentric Jump Gate energy spokes & interaction rings
    let t = time.elapsed_secs();
    for (gate_pos, gate) in &gate_q {
        let center = gate_pos.0;
        if visible.is_some_and(|aabb| !aabb.contains(center)) {
            continue;
        }
        gizmos.circle_2d(
            Isometry2d::from_translation(center),
            gate.radius,
            Color::srgba(0.30, 2.2, 3.0, 0.35),
        );
        for i in 0..4 {
            let angle = t * 1.15 + (i as f32) * std::f32::consts::FRAC_PI_2;
            let dir = Vec2::new(angle.cos(), angle.sin());
            gizmos.line_2d(
                center + dir * 74.0,
                center + dir * 94.0,
                Color::srgb(0.45, 2.6, 3.4),
            );
            let inner_angle = -t * 1.65 + (i as f32) * std::f32::consts::FRAC_PI_2;
            let inner_dir = Vec2::new(inner_angle.cos(), inner_angle.sin());
            gizmos.line_2d(
                center + inner_dir * 32.0,
                center + inner_dir * 60.0,
                Color::srgb(2.1, 0.5, 3.2),
            );
        }
    }

    if let Ok((pos, aim, health, shield)) = player_q.single() {
        draw_status_bars(&mut gizmos, pos.0, 44.0, health, shield);

        // Glowing cyan tractor-beam tether to any pickup currently being pulled
        for (loot_pos, pickup) in &loot_q {
            if pickup.is_being_pulled {
                gizmos.line_2d(pos.0, loot_pos.0, Color::srgba(0.25, 2.5, 3.4, 0.85));
            }
        }

        if *control_mode == ControlMode::TacticalCommand {
            // Pulsing flagship beacon ring in Tactical Command mode
            let beacon_pulse = 1.0 + 0.14 * (t * 4.5).sin();
            gizmos.circle_2d(
                Isometry2d::from_translation(pos.0),
                48.0 * beacon_pulse,
                Color::srgba(0.25, 2.5, 3.2, 0.85),
            );
            gizmos.circle_2d(
                Isometry2d::from_translation(pos.0),
                66.0 * beacon_pulse,
                Color::srgba(2.4, 1.7, 0.25, 0.45),
            );
        } else {
            let to_cursor = aim.target_world - pos.0;
            let clamped_dist = to_cursor.length().min(config.shooting_range);
            if clamped_dist > 10.0 {
                let sight_end = pos.0 + to_cursor.normalize_or_zero() * clamped_dist;
                gizmos.line_2d(pos.0, sight_end, Color::srgba(0.2, 1.6, 2.0, 0.2));
            }

            let reticle = aim.target_world;
            let cyan = Color::srgb(0.3, 2.2, 2.8);
            gizmos.circle_2d(Isometry2d::from_translation(reticle), 10.0, cyan);
            gizmos.line_2d(
                reticle + Vec2::new(-16.0, 0.0),
                reticle + Vec2::new(-6.0, 0.0),
                cyan,
            );
            gizmos.line_2d(
                reticle + Vec2::new(6.0, 0.0),
                reticle + Vec2::new(16.0, 0.0),
                cyan,
            );
            gizmos.line_2d(
                reticle + Vec2::new(0.0, -16.0),
                reticle + Vec2::new(0.0, -6.0),
                cyan,
            );
            gizmos.line_2d(
                reticle + Vec2::new(0.0, 6.0),
                reticle + Vec2::new(0.0, 16.0),
                cyan,
            );
        }
    }

    let pulse = 0.55 + 0.45 * (t * 28.0).sin().abs();
    for (alien, pos, health, shield, telegraph, tether) in &alien_q {
        let in_view = visible.is_none_or(|aabb| aabb.contains(pos.0));
        if in_view {
            let bar_offset = match alien.alien_type {
                AlienType::Mite => 20.0,
                AlienType::Juggernaut | AlienType::HiveCarrier => 54.0,
                _ => 42.0,
            };
            draw_status_bars(&mut gizmos, pos.0, bar_offset, health, shield);
        }
        if let Some(tele) = telegraph
            && (in_view || visible.is_none_or(|aabb| aabb.contains(tele.target_pos)))
        {
            gizmos.line_2d(pos.0, tele.target_pos, Color::srgba(3.0, 0.2, 0.2, pulse));
        }
        if let Some(tether) = tether
            && (in_view || visible.is_none_or(|aabb| aabb.contains(tether.target_pos)))
        {
            gizmos.line_2d(pos.0, tether.target_pos, Color::srgba(0.25, 2.8, 3.0, 0.85));
        }
    }

    // Viewport-culled dotted trigger-radius ring around every ProximityMine
    for (mine_pos, mine) in &mine_q {
        if visible.is_some_and(|aabb| !aabb.contains(mine_pos.0)) {
            continue;
        }
        let armed = mine.arm_timer <= 0.0;
        let ring_color = if armed {
            Color::srgba(2.4, 0.25, 0.30, 0.38)
        } else {
            Color::srgba(1.4, 0.45, 0.25, 0.22)
        };
        let segments = 12usize;
        let step = std::f32::consts::TAU / segments as f32;
        for i in 0..segments {
            let a0 = i as f32 * step;
            let a1 = a0 + step * 0.45;
            let p0 = mine_pos.0 + Vec2::new(a0.cos(), a0.sin()) * mine.trigger_radius;
            let p1 = mine_pos.0 + Vec2::new(a1.cos(), a1.sin()) * mine.trigger_radius;
            gizmos.line_2d(p0, p1, ring_color);
        }
    }
}

fn draw_tactical_grid_overlay(gizmos: &mut Gizmos, config: &WorldConfig, aabb: ViewportAabb) {
    let bounds = config.world_bounds();
    let min_x = aabb.min.x.max(bounds.min_x);
    let max_x = aabb.max.x.min(bounds.max_x);
    let min_y = aabb.min.y.max(bounds.min_y);
    let max_y = aabb.max.y.min(bounds.max_y);

    if min_x >= max_x || min_y >= max_y {
        return;
    }

    let minor_color = Color::srgba(0.14, 0.85, 1.0, 0.14);
    let major_color = Color::srgba(0.22, 1.15, 1.35, 0.28);

    let start_gx = (min_x / TACTICAL_GRID_CELL_PX).ceil() as i32;
    let end_gx = (max_x / TACTICAL_GRID_CELL_PX).floor() as i32;
    for gx in start_gx..=end_gx {
        let x = gx as f32 * TACTICAL_GRID_CELL_PX;
        let color = if gx % 4 == 0 {
            major_color
        } else {
            minor_color
        };
        gizmos.line_2d(Vec2::new(x, min_y), Vec2::new(x, max_y), color);
    }

    let start_gy = (min_y / TACTICAL_GRID_CELL_PX).ceil() as i32;
    let end_gy = (max_y / TACTICAL_GRID_CELL_PX).floor() as i32;
    for gy in start_gy..=end_gy {
        let y = gy as f32 * TACTICAL_GRID_CELL_PX;
        let color = if gy % 4 == 0 {
            major_color
        } else {
            minor_color
        };
        gizmos.line_2d(Vec2::new(min_x, y), Vec2::new(max_x, y), color);
    }
}

fn draw_status_bars(
    gizmos: &mut Gizmos,
    origin: Vec2,
    y_offset: f32,
    health: &Health,
    shield: &Shield,
) {
    const BAR_WIDTH: f32 = 56.0;
    let half_w = BAR_WIDTH * 0.5;
    let hp_y = origin.y + y_offset;
    let sh_y = hp_y + 7.0;

    let hp_ratio = if health.max > 0.0 {
        (health.current / health.max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let sh_ratio = if shield.max > 0.0 {
        (shield.current / shield.max).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let bg = Color::srgba(0.08, 0.08, 0.12, 0.85);
    let hp_color = Color::srgb(0.2, 1.6, 0.45);
    let sh_color = Color::srgb(0.25, 0.9, 2.2);

    gizmos.line_2d(
        Vec2::new(origin.x - half_w, hp_y),
        Vec2::new(origin.x + half_w, hp_y),
        bg,
    );
    if hp_ratio > 0.0 {
        gizmos.line_2d(
            Vec2::new(origin.x - half_w, hp_y),
            Vec2::new(origin.x - half_w + BAR_WIDTH * hp_ratio, hp_y),
            hp_color,
        );
    }

    gizmos.line_2d(
        Vec2::new(origin.x - half_w, sh_y),
        Vec2::new(origin.x + half_w, sh_y),
        bg,
    );
    if sh_ratio > 0.0 {
        gizmos.line_2d(
            Vec2::new(origin.x - half_w, sh_y),
            Vec2::new(origin.x - half_w + BAR_WIDTH * sh_ratio, sh_y),
            sh_color,
        );
    }
}
