//! Articulated vector details: target-tracking recoil turrets, counter-spinning rings,
//! pseudo-3D turn banking squash, and velocity-scaled flickering plasma engine flame cones.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::fleet::FleetUnitKind;
use domain::math::shortest_angle_diff;
use domain::models::AlienType;
use sim::{
    Alien, Boss, DashState, FireCooldown, FleetUnit, Player, Position2D, SimPaused, SpatialIndex,
};

use crate::settings::AppSettings;

/// Computes the world-space mount origin of a child turret from its rotated parent transform.
#[must_use]
pub fn compute_turret_world_origin(
    parent_pos: Vec2,
    parent_rotation: Quat,
    rest_offset: Vec2,
) -> Vec2 {
    parent_pos + (parent_rotation * rest_offset.extend(0.0)).truncate()
}

/// Target-tracking dorsal/shoulder turret child with recoil kickback synced to weapon cooldowns.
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

/// Skip marker on non-banking entities so `attach_wing_bank_trackers_system` does not re-scan them.
#[derive(Component)]
pub struct NoWingBank;

/// Subtle Y-axis scale compression simulating wing banking during sharp turns.
#[derive(Component, Debug, Clone, Copy)]
pub struct WingBankTracker {
    pub base_scale: Vec2,
    pub last_angle: f32,
    pub bank_squash: f32,
}

impl Default for WingBankTracker {
    fn default() -> Self {
        Self {
            base_scale: Vec2::ONE,
            last_angle: 0.0,
            bank_squash: 0.0,
        }
    }
}

/// Pure helper returning local Y scale factor in `[0.78, 1.0]` from absolute angular turn rate (rad/s).
#[must_use]
pub fn compute_bank_squash_scale(angular_vel_abs: f32) -> f32 {
    if !angular_vel_abs.is_finite() || angular_vel_abs <= 0.0 {
        return 1.0;
    }
    let squash = (angular_vel_abs * 0.045).clamp(0.0, 0.22);
    (1.0 - squash).clamp(0.78, 1.0)
}

/// Pure helper combining an entity's captured `base_scale` with its smoothed `bank_squash` factor.
#[must_use]
pub fn compute_banked_scale(base_scale: Vec2, bank_squash: f32) -> Vec2 {
    let factor = (1.0 - bank_squash).clamp(0.78, 1.0);
    Vec2::new(base_scale.x, base_scale.y * factor)
}

/// Velocity-scaled flickering plasma flame cone attached to a ship's rear thruster nozzle.
#[derive(Component, Debug, Clone, Copy)]
pub struct EngineFlameCone {
    pub base_offset: Vec2,
    pub base_scale: f32,
    pub is_player_flagship: bool,
    pub last_parent_pos: Vec2,
    pub smoothed_speed: f32,
    pub initialized: bool,
}

impl EngineFlameCone {
    #[must_use]
    pub const fn new(base_offset: Vec2, base_scale: f32, is_player_flagship: bool) -> Self {
        Self {
            base_offset,
            base_scale,
            is_player_flagship,
            last_parent_pos: Vec2::ZERO,
            smoothed_speed: 0.0,
            initialized: false,
        }
    }

    /// Crisp resting/minimal flame scale preserving per-hull `base_scale` on spawn, pause, or Performance mode.
    #[must_use]
    pub fn resting_scale(base_scale: f32) -> Vec3 {
        Vec3::new(base_scale * 0.65, base_scale * 0.85, 1.0)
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
        Without<NoWingBank>,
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
                base_scale: tf.scale.truncate(),
                last_angle: angle,
                bank_squash: 0.0,
            });
        } else {
            commands.entity(entity).insert(NoWingBank);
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
        Option<&'static Boss>,
    ),
    Without<ArticulatedTurret>,
>;

type HostileTargetQuery<'w, 's> = Query<'w, 's, &'static Position2D, Or<(With<Alien>, With<Boss>)>>;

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

#[derive(SystemParam)]
pub struct TurretTargetLookup<'w, 's> {
    spatial_index: Res<'w, SpatialIndex>,
    hostile_q: HostileTargetQuery<'w, 's>,
    friendly_q: FriendlyTargetQuery<'w, 's>,
    nearby_scratch: Local<'s, Vec<Entity>>,
}

pub fn update_articulated_turrets_system(
    time: Res<Time>,
    paused: Res<SimPaused>,
    settings: Res<AppSettings>,
    parent_q: TurretParentQuery<'_, '_>,
    mut targets: TurretTargetLookup<'_, '_>,
    mut turrets_q: Query<(&ChildOf, &mut ArticulatedTurret, &mut Transform)>,
) {
    let enabled = settings.graphics.articulated_parts;
    if !enabled {
        for (_, mut turret, mut tf) in &mut turrets_q {
            turret.recoil = 0.0;
            turret.last_aim_angle = 0.0;
            let rest_pos = Vec3::new(turret.rest_offset.x, turret.rest_offset.y, turret.z);
            if !tf.as_ref().rotation.abs_diff_eq(Quat::IDENTITY, 1e-4) {
                tf.rotation = Quat::IDENTITY;
            }
            if tf.as_ref().translation.distance_squared(rest_pos) > 1e-6 {
                tf.translation = rest_pos;
            }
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
        let Ok((parent_pos, parent_tf, cooldown_opt, boss_opt)) = parent_q.get(child_of.parent())
        else {
            continue;
        };

        // Detect shot fired when `FireCooldown` (or `Boss::volley_cooldown`) jumps upward.
        let active_cooldown = cooldown_opt
            .map(|cd| cd.0)
            .or_else(|| boss_opt.map(|b| b.volley_cooldown));
        if let Some(cd) = active_cooldown {
            if cd > turret.last_cooldown + 0.05 {
                turret.recoil = 1.0;
            }
            turret.last_cooldown = cd;
        }
        turret.recoil *= decay;

        let world_turret_pos =
            compute_turret_world_origin(parent_pos.0, parent_tf.rotation, turret.rest_offset);
        let max_range_sq = turret.max_range * turret.max_range;
        let mut best_target: Option<(f32, Vec2)> = None;

        targets.nearby_scratch.clear();
        targets.spatial_index.query_radius(
            world_turret_pos,
            turret.max_range,
            &mut targets.nearby_scratch,
        );

        if turret.track_faction_is_player {
            for &cand in targets.nearby_scratch.iter() {
                if let Ok(tpos) = targets.hostile_q.get(cand) {
                    let d2 = world_turret_pos.distance_squared(tpos.0);
                    if d2 <= max_range_sq && best_target.is_none_or(|(best, _)| d2 < best) {
                        best_target = Some((d2, tpos.0));
                    }
                }
            }
        } else {
            for &cand in targets.nearby_scratch.iter() {
                if let Ok(tpos) = targets.friendly_q.get(cand) {
                    let d2 = world_turret_pos.distance_squared(tpos.0);
                    if d2 <= max_range_sq && best_target.is_none_or(|(best, _)| d2 < best) {
                        best_target = Some((d2, tpos.0));
                    }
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
            let (_, _, angle) = tf.as_ref().rotation.to_euler(EulerRot::XYZ);
            bank.last_angle = angle;
            bank.bank_squash = 0.0;
            let cur = tf.as_ref().scale;
            if (cur.x - bank.base_scale.x).abs() > 1e-4 || (cur.y - bank.base_scale.y).abs() > 1e-4
            {
                tf.scale.x = bank.base_scale.x;
                tf.scale.y = bank.base_scale.y;
            }
        }
        return;
    }
    if paused.0 {
        for (mut bank, tf) in &mut q {
            let (_, _, angle) = tf.as_ref().rotation.to_euler(EulerRot::XYZ);
            bank.last_angle = angle;
        }
        return;
    }

    let dt = time.delta_secs().max(1e-4);
    let smooth = 1.0 - (-12.0 * dt).exp();

    for (mut bank, mut tf) in &mut q {
        let (_, _, angle) = tf.as_ref().rotation.to_euler(EulerRot::XYZ);
        let d_angle = shortest_angle_diff(bank.last_angle, angle).abs();
        bank.last_angle = angle;
        let target_scale_y = compute_bank_squash_scale(d_angle / dt);
        let target_squash = 1.0 - target_scale_y;
        bank.bank_squash += (target_squash - bank.bank_squash) * smooth;
        let desired = compute_banked_scale(bank.base_scale, bank.bank_squash);
        let cur = tf.as_ref().scale;
        if (cur.x - desired.x).abs() > 1e-4 || (cur.y - desired.y).abs() > 1e-4 {
            tf.scale.x = desired.x;
            tf.scale.y = desired.y;
        }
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
        // Performance mode hides non-player cones & animated flicker, while keeping a static
        // minimal plume on the player flagship for clear thrust feedback without dirtying Transforms.
        for (_, mut flame, mut vis, mut tf) in &mut flames_q {
            if flame.is_player_flagship {
                if *vis != Visibility::Inherited {
                    *vis = Visibility::Inherited;
                }
                let rest = EngineFlameCone::resting_scale(flame.base_scale);
                if tf.as_ref().scale.distance_squared(rest) > 1e-4 {
                    tf.scale = rest;
                }
            } else if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            flame.initialized = false;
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
            if !flame.initialized {
                let rest = EngineFlameCone::resting_scale(flame.base_scale);
                if tf.as_ref().scale.distance_squared(rest) > 1e-4 {
                    tf.scale = rest;
                }
            }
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

    #[test]
    fn compute_turret_world_origin_rotates_hardpoint_with_parent() {
        let parent_pos = Vec2::new(100.0, 200.0);
        let rest_offset = Vec2::new(14.0, 26.0);

        // Unrotated (0 rad): exact translation offset
        let unrotated = compute_turret_world_origin(parent_pos, Quat::IDENTITY, rest_offset);
        assert!((unrotated - Vec2::new(114.0, 226.0)).length() < 1e-4);

        // Rotated +90 deg CCW: (14, 26) -> (-26, 14)
        let rot90 = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let rotated = compute_turret_world_origin(parent_pos, rot90, rest_offset);
        assert!((rotated - Vec2::new(74.0, 214.0)).length() < 1e-4);

        // Rotated 180 deg: (14, 26) -> (-14, -26)
        let rot180 = Quat::from_rotation_z(std::f32::consts::PI);
        let flipped = compute_turret_world_origin(parent_pos, rot180, rest_offset);
        assert!((flipped - Vec2::new(86.0, 174.0)).length() < 1e-4);
    }

    #[test]
    fn wing_bank_tracker_preserves_non_unit_base_scale() {
        let base = Vec2::new(1.4, 1.8);
        let rest = compute_banked_scale(base, 0.0);
        assert!((rest.x - 1.4).abs() < 1e-5);
        assert!((rest.y - 1.8).abs() < 1e-5);

        let banked = compute_banked_scale(base, 0.20);
        assert!((banked.x - 1.4).abs() < 1e-5);
        assert!((banked.y - 1.8 * 0.80).abs() < 1e-5);

        // Extreme squash clamps to 0.78 * base_scale.y
        let clamped = compute_banked_scale(base, 0.90);
        assert!((clamped.y - 1.8 * 0.78).abs() < 1e-5);
    }
}
