//! Per-frame particle, expanding-ring, beam, debris, and shield-ripple animation.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;
use sim::Position2D;

use super::{BeamVfx, DebrisShardVfx, ExpandingRingVfx, ParticleVfx, ShieldRippleVfx};

pub(super) fn tick_and_draw_vfx(
    mut commands: Commands,
    time: Res<Time>,
    mut gizmos: Gizmos,
    mut rings: Query<(Entity, &mut ExpandingRingVfx)>,
    mut beams: Query<(Entity, &mut BeamVfx)>,
    mut particles: Query<(Entity, &mut ParticleVfx, &mut Transform, &mut Sprite)>,
) {
    let dt = time.delta_secs();

    for (entity, mut ring) in &mut rings {
        ring.elapsed += dt;
        let t = (ring.elapsed / ring.duration).clamp(0.0, 1.0);
        let radius = ring.max_radius * t;
        let alpha = 1.0 - t;
        let color = ring.color.with_alpha(alpha);
        gizmos.circle_2d(Isometry2d::from_translation(ring.origin), radius, color);
        if ring.elapsed >= ring.duration {
            commands.entity(entity).despawn();
        }
    }

    for (entity, mut beam) in &mut beams {
        beam.elapsed += dt;
        let t = (beam.elapsed / beam.duration).clamp(0.0, 1.0);
        let color = beam.color.with_alpha(1.0 - t);
        if beam.jagged {
            // 3-segment jagged lightning bolt
            let dir = beam.end - beam.start;
            let perp = Vec2::new(-dir.y, dir.x).normalize_or_zero();
            let p1 = beam.start.lerp(beam.end, 0.33) + perp * 12.0;
            let p2 = beam.start.lerp(beam.end, 0.66) - perp * 12.0;
            gizmos.line_2d(beam.start, p1, color);
            gizmos.line_2d(p1, p2, color);
            gizmos.line_2d(p2, beam.end, color);
        } else {
            gizmos.line_2d(beam.start, beam.end, color);
        }
        if beam.elapsed >= beam.duration {
            commands.entity(entity).despawn();
        }
    }

    for (entity, mut particle, mut transform, mut sprite) in &mut particles {
        particle.elapsed += dt;
        let t = (particle.elapsed / particle.duration).clamp(0.0, 1.0);
        transform.translation.x += particle.velocity.x * dt;
        transform.translation.y += particle.velocity.y * dt;
        sprite.color = particle.base_color.with_alpha(1.0 - t);
        if particle.elapsed >= particle.duration {
            commands.entity(entity).despawn();
        }
    }
}

pub(super) fn tick_debris_shards_vfx(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(Entity, &mut DebrisShardVfx, &mut Transform)>,
) {
    let dt = time.delta_secs();
    let drag = (-3.5 * dt).exp();

    for (entity, mut shard, mut transform) in &mut q {
        shard.elapsed += dt;
        let t = (shard.elapsed / shard.duration).clamp(0.0, 1.0);

        shard.velocity *= drag;
        transform.translation.x += shard.velocity.x * dt;
        transform.translation.y += shard.velocity.y * dt;
        transform.rotate_z(shard.spin_speed * dt);

        let scale = (shard.initial_scale * (1.0 - 0.95 * t)).max(0.02);
        transform.scale = Vec3::splat(scale);

        if shard.elapsed >= shard.duration {
            commands.entity(entity).despawn();
        }
    }
}

pub(super) fn tick_and_draw_shield_ripples_vfx(
    mut commands: Commands,
    time: Res<Time>,
    mut gizmos: Gizmos,
    pos_q: Query<&Position2D>,
    mut ripples: Query<(Entity, &mut ShieldRippleVfx)>,
) {
    let dt = time.delta_secs();

    for (entity, mut ripple) in &mut ripples {
        ripple.elapsed += dt;
        let t = (ripple.elapsed / ripple.duration).clamp(0.0, 1.0);

        if let Some(target) = ripple.target
            && let Ok(pos) = pos_q.get(target)
        {
            ripple.origin = pos.0;
        }

        let radius = ripple.base_radius + ripple.expand_px * t;
        let alpha = 1.0 - t;
        // `Gizmos::arc_2d` centers its arc around +Y at identity rotation, so offset by -FRAC_PI_2.
        let iso = Isometry2d::new(
            ripple.origin,
            Rot2::radians(ripple.center_angle - FRAC_PI_2),
        );
        gizmos
            .arc_2d(
                iso,
                ripple.arc_angle,
                radius,
                ripple.color.with_alpha(alpha),
            )
            .resolution(20);
        // Subtle inner secondary ripple echo
        gizmos
            .arc_2d(
                iso,
                ripple.arc_angle * 0.72,
                (radius - 3.5).max(4.0),
                ripple.color.with_alpha(alpha * 0.55),
            )
            .resolution(16);

        if ripple.elapsed >= ripple.duration {
            commands.entity(entity).despawn();
        }
    }
}
