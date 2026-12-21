//! Viewport-culled combat telegraph, boss barrier, sweeping beam, and status bar gizmos.

use bevy::prelude::*;
use domain::ai::{JUGGERNAUT_BARRAGE_BOLT_COUNT, JUGGERNAUT_BARRAGE_SPREAD_RAD};
use domain::boss::{
    BOSS_BEAM_ARC_RAD, BOSS_BEAM_HALF_WIDTH, BOSS_BEAM_SWEEP_SECS, BossPhase, boss_profile,
    calculate_sweeping_beam_angle,
};
use domain::projectile::calculate_spread_angle;
use sim::{
    Alien, Boss, BossShieldPylon, BossSweepingBeam, Health, JuggernautBarrage, Position2D, Shield,
    SimPaused, SwarmerLunge,
};

use crate::gizmos::compute_visible_aabb_with_margin;

const CULL_MARGIN_PX: f32 = 220.0;

type BossGizmoRow = (
    &'static Boss,
    &'static Position2D,
    &'static Health,
    &'static Shield,
    Option<&'static BossSweepingBeam>,
);

#[derive(bevy::ecs::system::SystemParam)]
pub struct BossGizmoQueries<'w, 's> {
    camera_q: Query<'w, 's, (&'static Transform, &'static Projection), With<Camera2d>>,
    lunge_q: Query<'w, 's, (&'static Position2D, &'static SwarmerLunge), With<Alien>>,
    barrage_q: Query<'w, 's, (&'static Position2D, &'static JuggernautBarrage), With<Alien>>,
    boss_q: Query<'w, 's, BossGizmoRow>,
    pylon_q: Query<
        'w,
        's,
        (
            &'static BossShieldPylon,
            &'static Position2D,
            &'static Health,
            &'static Shield,
        ),
    >,
}

pub fn draw_boss_and_telegraph_gizmos(
    time: Res<Time>,
    paused: Res<SimPaused>,
    mut sim_time: Local<f32>,
    mut gizmos: Gizmos,
    q: BossGizmoQueries,
) {
    let BossGizmoQueries {
        camera_q,
        lunge_q,
        barrage_q,
        boss_q,
        pylon_q,
    } = q;
    if !paused.0 {
        *sim_time += time.delta_secs();
    }
    let t = *sim_time;
    let viewport = camera_q
        .single()
        .ok()
        .map(|(tf, proj)| compute_visible_aabb_with_margin(tf, proj, CULL_MARGIN_PX));
    let in_view = |p: Vec2| viewport.is_none_or(|v| v.contains(p));

    // 1. Swarmer Lunge Telegraph (bright orange line & charge halo)
    let orange_pulse = 0.65 + 0.35 * (t * 24.0).sin().abs();
    for (pos, lunge) in &lunge_q {
        if !in_view(pos.0) && !in_view(lunge.target_pos) {
            continue;
        }
        if lunge.telegraph_timer > 0.0 {
            let dir = Vec2::new(lunge.lunge_angle.cos(), lunge.lunge_angle.sin());
            gizmos.line_2d(
                pos.0,
                pos.0 + dir * 240.0,
                Color::srgba(3.4, 1.35 * orange_pulse, 0.15, 0.92),
            );
            gizmos.circle_2d(
                Isometry2d::from_translation(pos.0),
                26.0 + 6.0 * orange_pulse,
                Color::srgba(3.4, 1.4, 0.2, 0.85),
            );
        } else if lunge.lunge_timer > 0.0 {
            let back = Vec2::new(-lunge.lunge_angle.cos(), -lunge.lunge_angle.sin());
            gizmos.line_2d(
                pos.0,
                pos.0 + back * 54.0,
                Color::srgba(3.6, 1.7, 0.25, 0.95),
            );
        }
    }

    // 2. Juggernaut 5-Bolt Heavy Barrage Cone Telegraph
    for (pos, barrage) in &barrage_q {
        if barrage.telegraph_timer <= 0.0 || !in_view(pos.0) {
            continue;
        }
        let pulse = 0.6 + 0.4 * (t * 20.0).sin().abs();
        gizmos.circle_2d(
            Isometry2d::from_translation(pos.0),
            52.0 + 8.0 * pulse,
            Color::srgba(3.4, 0.75, 0.25, 0.85),
        );
        for i in 0..JUGGERNAUT_BARRAGE_BOLT_COUNT {
            let angle = calculate_spread_angle(
                barrage.aim_angle,
                i,
                JUGGERNAUT_BARRAGE_BOLT_COUNT,
                JUGGERNAUT_BARRAGE_SPREAD_RAD,
            );
            let dir = Vec2::new(angle.cos(), angle.sin());
            gizmos.line_2d(
                pos.0 + dir * 32.0,
                pos.0 + dir * 480.0,
                Color::srgba(3.2, 0.65, 0.20, 0.55 * pulse),
            );
        }
    }

    // 3. Boss Barrier, Overdrive Aura, World-Space Bars & Sweeping Beam
    for (boss, pos, hp, sh, beam_opt) in &boss_q {
        let prof = boss_profile(boss.profile);
        let vis = in_view(pos.0);
        if vis {
            draw_wide_status_bars(&mut gizmos, pos.0, prof.hit_radius + 22.0, hp, sh);
            if boss.is_invulnerable() {
                let shield_pulse = 1.0 + 0.06 * (t * 6.0).sin();
                gizmos.circle_2d(
                    Isometry2d::from_translation(pos.0),
                    (prof.hit_radius + 18.0) * shield_pulse,
                    Color::srgba(2.8, 2.4, 0.55, 0.92),
                );
                gizmos.circle_2d(
                    Isometry2d::from_translation(pos.0),
                    (prof.hit_radius + 25.0) * shield_pulse,
                    Color::srgba(0.45, 2.8, 3.4, 0.65),
                );
            } else if boss.phase == BossPhase::Phase3Overdrive {
                let pulse = 1.0 + 0.08 * (t * 9.0).sin();
                gizmos.circle_2d(
                    Isometry2d::from_translation(pos.0),
                    (prof.hit_radius + 15.0) * pulse,
                    Color::srgba(3.4, 0.35, 0.85, 0.78),
                );
            }
        }

        if let Some(beam) = beam_opt
            && (vis || viewport.is_none_or(|v| v.contains_with_margin(pos.0, prof.beam_range)))
        {
            let edge_a = beam.start_angle;
            let edge_b = calculate_sweeping_beam_angle(
                beam.start_angle,
                BOSS_BEAM_ARC_RAD,
                beam.sweep_direction,
                1.0,
            );
            let dir_a = Vec2::new(edge_a.cos(), edge_a.sin());
            let dir_b = Vec2::new(edge_b.cos(), edge_b.sin());
            let guide_color = Color::srgba(3.2, 0.55, 0.25, 0.42);
            gizmos.line_2d(pos.0, pos.0 + dir_a * prof.beam_range, guide_color);
            gizmos.line_2d(pos.0, pos.0 + dir_b * prof.beam_range, guide_color);

            if beam.telegraph_timer > 0.0 {
                let warn_pulse = 0.5 + 0.5 * (t * 22.0).sin().abs();
                gizmos.line_2d(
                    pos.0,
                    pos.0 + dir_a * prof.beam_range,
                    Color::srgba(3.6, 0.35, 0.25, 0.92 * warn_pulse),
                );
                gizmos.circle_2d(
                    Isometry2d::from_translation(pos.0),
                    prof.hit_radius + 12.0 + 10.0 * warn_pulse,
                    Color::srgba(3.4, 0.85, 0.25, 0.88),
                );
            } else {
                let progress = (beam.sweep_elapsed / BOSS_BEAM_SWEEP_SECS).clamp(0.0, 1.0);
                let active_angle = calculate_sweeping_beam_angle(
                    beam.start_angle,
                    BOSS_BEAM_ARC_RAD,
                    beam.sweep_direction,
                    progress,
                );
                let dir = Vec2::new(active_angle.cos(), active_angle.sin());
                let perp = Vec2::new(-dir.y, dir.x);
                let start = pos.0 + dir * prof.hit_radius;
                let end = pos.0 + dir * prof.beam_range;

                gizmos.line_2d(start, end, Color::srgb(3.8, 3.2, 2.2));
                for sign in [-1.0_f32, 1.0_f32] {
                    let off = perp * (BOSS_BEAM_HALF_WIDTH * 0.65 * sign);
                    gizmos.line_2d(start + off, end + off, Color::srgba(3.4, 0.55, 0.25, 0.88));
                }
                gizmos.circle_2d(
                    Isometry2d::from_translation(end),
                    24.0,
                    Color::srgba(3.6, 1.4, 0.35, 0.85),
                );
            }
        }
    }

    // 4. Orbiting Shield Pylons & Boss Energy Tethers
    for (pylon, pylon_pos, hp, sh) in &pylon_q {
        if let Ok((_, boss_pos, ..)) = boss_q.get(pylon.boss_entity)
            && (in_view(pylon_pos.0) || in_view(boss_pos.0))
        {
            let tether_pulse = 0.65 + 0.35 * (t * 8.0 + pylon.pylon_index as f32).sin();
            gizmos.line_2d(
                pylon_pos.0,
                boss_pos.0,
                Color::srgba(0.35, 2.8 * tether_pulse, 3.4, 0.90),
            );
            gizmos.line_2d(
                pylon_pos.0,
                boss_pos.0,
                Color::srgba(2.8, 2.4, 0.55, 0.45 * tether_pulse),
            );
        }
        if in_view(pylon_pos.0) {
            draw_wide_status_bars(&mut gizmos, pylon_pos.0, 34.0, hp, sh);
        }
    }
}

fn draw_wide_status_bars(
    gizmos: &mut Gizmos,
    origin: Vec2,
    y_offset: f32,
    health: &Health,
    shield: &Shield,
) {
    const BAR_WIDTH: f32 = 76.0;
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
    gizmos.line_2d(
        Vec2::new(origin.x - half_w, hp_y),
        Vec2::new(origin.x + half_w, hp_y),
        bg,
    );
    if hp_ratio > 0.0 {
        gizmos.line_2d(
            Vec2::new(origin.x - half_w, hp_y),
            Vec2::new(origin.x - half_w + BAR_WIDTH * hp_ratio, hp_y),
            Color::srgb(2.6, 0.35, 0.35),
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
            Color::srgb(0.35, 1.9, 3.0),
        );
    }
}
