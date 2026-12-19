//! Articulated vector details: target-tracking recoil turrets, counter-spinning rings,
//! pseudo-3D turn banking squash, and velocity-scaled flickering plasma engine flame cones.

use bevy::prelude::*;
use domain::fleet::FleetUnitKind;
use domain::math::shortest_angle_diff;
use domain::models::AlienType;
use sim::{Alien, Boss, DashState, FireCooldown, FleetUnit, Player, Position2D, SimPaused};

use crate::settings::AppSettings;

/// Target-tracking dorsal/shoulder turret child with recoil kickback synced to `FireCooldown`.
#[derive(Component, Debug, Clone, Copy)]
pub struct ArticulatedTurret {
    pub rest_offset: Vec2,
    pub z: f32,
    pub recoil: f32,
    pub track_faction_is_player: bool,
    pub max_range: f32,
    pub last_aim_angle: f32,
    pub last_cooldown: f32,
}

impl ArticulatedTurret {
    #[must_use]
    pub const fn new(
        rest_offset: Vec2,
        z: f32,
        track_faction_is_player: bool,
        max_range: f32,
    ) -> Self {
        Self {
            rest_offset,
            z,
            recoil: 0.0,
            track_faction_is_player,
            max_range,
            last_aim_angle: 0.0,
            last_cooldown: 0.0,
        }
    }
}

/// Tag on inner concentric rings that smoothly counter-rotate opposite their parent hull/outer ring.
#[derive(Component, Debug, Clone, Copy)]
pub struct CounterSpinRing {
    pub speed_rad: f32,
}

/// Subtle Y-axis scale compression simulating wing banking during sharp turns.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct WingBankTracker {
    pub last_angle: f32,
    pub bank_squash: f32,
}

/// Pure helper returning local Y scale in `[0.78, 1.0]` from absolute angular turn rate (rad/s).
#[must_use]
pub fn compute_bank_squash_scale(angular_vel_abs: f32) -> f32 {
    if !angular_vel_abs.is_finite() || angular_vel_abs <= 0.0 {
        return 1.0;
    }
    let squash = (angular_vel_abs * 0.045).clamp(0.0, 0.22);
    (1.0 - squash).clamp(0.78, 1.0)
}

/// Velocity-scaled flickering plasma flame cone attached to a ship's rear thruster nozzle.
#[derive(Component, Debug, Clone, Copy)]
pub struct EngineFlameCone {
    pub base_offset: Vec2,
    pub base_scale: f32,
    pub last_parent_pos: Vec2,
    pub smoothed_speed: f32,
    pub initialized: bool,
}

impl EngineFlameCone {
    #[must_use]
    pub const fn new(base_offset: Vec2, base_scale: f32) -> Self {
        Self {
            base_offset,
            base_scale,
            last_parent_pos: Vec2::ZERO,
            smoothed_speed: 0.0,
            initialized: false,
        }
    }
}

type BankAttachQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        Option<&'static Player>,
        Option<&'static FleetUnit>,
        Option<&'static Alien>,
    ),
    (
        Without<WingBankTracker>,
        Or<(With<Player>, With<FleetUnit>, With<Alien>)>,
    ),
>;

pub fn attach_wing_bank_trackers_system(mut commands: Commands, q: BankAttachQuery<'_, '_>) {
    for (entity, tf, player, fleet, alien) in &q {
        let wants_bank = player.is_some()
            || fleet.is_some_and(|f| f.kind == FleetUnitKind::VanguardInterceptor)
            || alien.is_some_and(|a| {
                matches!(
                    a.alien_type,
                    AlienType::Swarmer | AlienType::Skirmisher | AlienType::Sniper
                )
            });
        if wants_bank {
            let (_, _, angle) = tf.rotation.to_euler(EulerRot::XYZ);
            commands.entity(entity).insert(WingBankTracker {
                last_angle: angle,
                bank_squash: 0.0,
            });
        }
    }
}

type TurretParentQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static Position2D,
        &'static Transform,
        Option<&'static FireCooldown>,
    ),
    Without<ArticulatedTurret>,
>;

type HostileTargetQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static Position2D,
        Option<&'static Alien>,
        Option<&'static Boss>,
    ),
    Or<(With<Alien>, With<Boss>)>,
>;

type FriendlyTargetQuery<'w, 's> = Query<
    'w,
    's,
    &'static Position2D,
    (
        Or<(With<Player>, With<FleetUnit>)>,
        Without<Alien>,
        Without<Boss>,
    ),
>;

pub fn update_articulated_turrets_system(
    time: Res<Time>,
    paused: Res<SimPaused>,
    settings: Res<AppSettings>,
    parent_q: TurretParentQuery<'_, '_>,
    hostile_q: HostileTargetQuery<'_, '_>,
    friendly_q: FriendlyTargetQuery<'_, '_>,
    mut turrets_q: Query<(&ChildOf, &mut ArticulatedTurret, &mut Transform)>,
) {
    let enabled = settings.graphics.articulated_parts;
    if !enabled {
        for (_, mut turret, mut tf) in &mut turrets_q {
            turret.recoil = 0.0;
            turret.last_aim_angle = 0.0;
            tf.rotation = Quat::IDENTITY;
            tf.translation = Vec3::new(turret.rest_offset.x, turret.rest_offset.y, turret.z);
        }
        return;
    }
    if paused.0 {
        return;
    }

    let dt = time.delta_secs();
    let decay = (-11.0 * dt).exp();
    let turn_blend = 1.0 - (-9.5 * dt).exp();

    for (child_of, mut turret, mut tf) in &mut turrets_q {
        let Ok((parent_pos, parent_tf, cooldown_opt)) = parent_q.get(child_of.parent()) else {
            continue;
        };

        // Detect shot fired when `FireCooldown` jumps upward.
        if let Some(cd) = cooldown_opt {
            if cd.0 > turret.last_cooldown + 0.05 {
                turret.recoil = 1.0;
            }
            turret.last_cooldown = cd.0;
        }
        turret.recoil *= decay;

        let world_turret_pos = parent_pos.0 + turret.rest_offset;
        let max_range_sq = turret.max_range * turret.max_range;
        let mut best_target: Option<(f32, Vec2)> = None;

        if turret.track_faction_is_player {
            for (tpos, _, _) in &hostile_q {
                let d2 = world_turret_pos.distance_squared(tpos.0);
                if d2 <= max_range_sq && best_target.is_none_or(|(best, _)| d2 < best) {
                    best_target = Some((d2, tpos.0));
                }
            }
        } else {
            for tpos in &friendly_q {
                let d2 = world_turret_pos.distance_squared(tpos.0);
                if d2 <= max_range_sq && best_target.is_none_or(|(best, _)| d2 < best) {
                    best_target = Some((d2, tpos.0));
                }
            }
        }

        let (_, _, parent_angle) = parent_tf.rotation.to_euler(EulerRot::XYZ);
        let desired_local = if let Some((_, target_pos)) = best_target {
            let delta = target_pos - world_turret_pos;
            shortest_angle_diff(parent_angle, delta.y.atan2(delta.x))
        } else {
            0.0
        };

        let diff = shortest_angle_diff(turret.last_aim_angle, desired_local);
        turret.last_aim_angle += diff * turn_blend;
        tf.rotation = Quat::from_rotation_z(turret.last_aim_angle);

        let kick = -5.0 * turret.recoil;
        let local_back = Vec2::new(
            turret.last_aim_angle.cos() * kick,
            turret.last_aim_angle.sin() * kick,
        );
        tf.translation = Vec3::new(
            turret.rest_offset.x + local_back.x,
            turret.rest_offset.y + local_back.y,
            turret.z,
        );
    }
}

pub fn update_counter_spin_rings_system(
    time: Res<Time>,
    paused: Res<SimPaused>,
    settings: Res<AppSettings>,
    mut q: Query<(&CounterSpinRing, &mut Transform)>,
) {
    if !settings.graphics.articulated_parts || paused.0 {
        return;
    }
    let dt = time.delta_secs();
    for (ring, mut tf) in &mut q {
        tf.rotate_z(ring.speed_rad * dt);
    }
}

pub fn update_wing_banking_system(
    time: Res<Time>,
    paused: Res<SimPaused>,
    settings: Res<AppSettings>,
    mut q: Query<(&mut WingBankTracker, &mut Transform)>,
) {
    if !settings.graphics.articulated_parts {
        for (mut bank, mut tf) in &mut q {
            bank.bank_squash = 0.0;
            tf.scale.x = 1.0;
            tf.scale.y = 1.0;
        }
        return;
    }
    if paused.0 {
        return;
    }

    let dt = time.delta_secs().max(1e-4);
    let smooth = 1.0 - (-12.0 * dt).exp();

    for (mut bank, mut tf) in &mut q {
        let (_, _, angle) = tf.rotation.to_euler(EulerRot::XYZ);
        let d_angle = shortest_angle_diff(bank.last_angle, angle).abs();
        bank.last_angle = angle;
        let target_scale_y = compute_bank_squash_scale(d_angle / dt);
        let target_squash = 1.0 - target_scale_y;
        bank.bank_squash += (target_squash - bank.bank_squash) * smooth;
        tf.scale.x = 1.0;
        tf.scale.y = (1.0 - bank.bank_squash).clamp(0.78, 1.0);
    }
}

pub fn update_engine_flame_cones_system(
    time: Res<Time>,
    paused: Res<SimPaused>,
    settings: Res<AppSettings>,
    parent_q: Query<(&Position2D, Option<&DashState>), Without<EngineFlameCone>>,
    mut flames_q: Query<(
        &ChildOf,
        &mut EngineFlameCone,
        &mut Visibility,
        &mut Transform,
    )>,
) {
    let enabled = settings.graphics.articulated_parts;
    if !enabled {
        for (_, _, mut vis, _) in &mut flames_q {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
        }
        return;
    }

    let dt = time.delta_secs().max(1e-4);
    let elapsed = time.elapsed_secs();
    let playing = !paused.0;
    let smooth = 1.0 - (-10.0 * dt).exp();

    for (child_of, mut flame, mut vis, mut tf) in &mut flames_q {
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
        if !playing {
            continue;
        }
        let Ok((pos, dash_opt)) = parent_q.get(child_of.parent()) else {
            continue;
        };

        let raw_speed = if flame.initialized {
            let delta = pos.0.distance(flame.last_parent_pos);
            if delta > 180.0 { 0.0 } else { delta / dt }
        } else {
            flame.initialized = true;
            0.0
        };
        flame.last_parent_pos = pos.0;
        flame.smoothed_speed += (raw_speed - flame.smoothed_speed) * smooth;

        let is_dashing = dash_opt.is_some_and(DashState::is_dashing);
        let speed_factor = if is_dashing {
            2.4
        } else {
            let norm = (flame.smoothed_speed / 320.0).clamp(0.0, 1.0);
            0.25 + 1.10 * norm
        };
        let flicker = 0.88 + 0.14 * (elapsed * 42.0).sin();
        tf.translation = Vec3::new(flame.base_offset.x, flame.base_offset.y, -0.2);
        tf.scale = Vec3::new(
            flame.base_scale * speed_factor * flicker,
            flame.base_scale * (0.85 + 0.15 * flicker),
            1.0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_bank_squash_scale_clamps_cleanly() {
        assert!((compute_bank_squash_scale(0.0) - 1.0).abs() < 1e-6);
        assert!((compute_bank_squash_scale(-3.0) - 1.0).abs() < 1e-6);
        assert!((compute_bank_squash_scale(f32::NAN) - 1.0).abs() < 1e-6);
        let mid = compute_bank_squash_scale(2.0);
        assert!(mid > 0.78 && mid < 1.0);
        assert!((compute_bank_squash_scale(100.0) - 0.78).abs() < 1e-6);
        assert!((compute_bank_squash_scale(f32::INFINITY) - 1.0).abs() < 1e-6);
    }
}
