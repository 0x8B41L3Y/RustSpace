//! Soft radial light pools (`LightPoolVfx`, `AmbientLightPool`) and crisp 1-frame muzzle star flashes.

use bevy::prelude::*;
use domain::settings::LightPoolMode;
use sim::{SectorScoped, SimPaused};

use crate::settings::AppSettings;
use crate::visuals::VectorAssets;

/// Maximum base active transient impact light pools before `VfxDensity` scaling.
pub(super) const MAX_ACTIVE_LIGHT_POOLS: usize = 36;
/// Maximum base active muzzle star flashes before `VfxDensity` scaling.
pub(crate) const MAX_ACTIVE_MUZZLE_FLASHES: usize = 48;

/// Transient radial-falloff glow spawned underneath impacts, explosions, and boss transitions.
#[derive(Component)]
#[require(SectorScoped)]
pub struct LightPoolVfx {
    pub max_radius: f32,
    pub elapsed: f32,
    pub duration: f32,
}

/// Crisp brief 4-point vector star spawned at a projectile's origin and heading.
#[derive(Component)]
#[require(SectorScoped)]
pub struct MuzzleFlashVfx {
    pub initial_scale: f32,
    pub elapsed: f32,
    pub duration: f32,
}

/// Persistent subtle radial glow child attached underneath major landmarks and capital ships.
#[derive(Component)]
pub struct AmbientLightPool {
    pub base_radius: f32,
    pub pulse_speed: f32,
    pub pulse_amp: f32,
}

/// Spawns a transient impact [`LightPoolVfx`] entity when budget remains.
pub(super) fn spawn_impact_light_pool(
    commands: &mut Commands,
    vector_assets: &VectorAssets,
    mat: Handle<ColorMaterial>,
    origin: Vec2,
    max_radius: f32,
    duration: f32,
    budget: &mut usize,
) {
    if *budget == 0 {
        return;
    }
    *budget -= 1;
    let start_radius = max_radius * 0.45;
    commands.spawn((
        SectorScoped,
        LightPoolVfx {
            max_radius,
            elapsed: 0.0,
            duration,
        },
        Mesh2d(vector_assets.radial_light_pool_mesh.clone()),
        MeshMaterial2d(mat),
        Transform::from_xyz(origin.x, origin.y, 2.0).with_scale(Vec3::splat(start_radius)),
    ));
}

/// Builds an [`AmbientLightPool`] child bundle initialized to match `light_pools` mode immediately.
pub(crate) fn spawn_ambient_light_pool_child(
    parent: &mut ChildSpawnerCommands,
    assets: &VectorAssets,
    mat: Handle<ColorMaterial>,
    base_radius: f32,
    pulse_speed: f32,
    pulse_amp: f32,
    mode: LightPoolMode,
) {
    let visibility = if mode == LightPoolMode::All {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    parent.spawn((
        AmbientLightPool {
            base_radius,
            pulse_speed,
            pulse_amp,
        },
        Mesh2d(assets.radial_light_pool_mesh.clone()),
        MeshMaterial2d(mat),
        Transform::from_xyz(0.0, 0.0, -1.5).with_scale(Vec3::splat(base_radius)),
        visibility,
    ));
}

/// Animates and despawns transient [`LightPoolVfx`] and [`MuzzleFlashVfx`] entities.
pub(super) fn tick_light_pools_and_muzzle_flashes_vfx(
    mut commands: Commands,
    time: Res<Time>,
    mut pools_q: Query<(Entity, &mut LightPoolVfx, &mut Transform), Without<MuzzleFlashVfx>>,
    mut flashes_q: Query<(Entity, &mut MuzzleFlashVfx, &mut Transform), Without<LightPoolVfx>>,
) {
    let dt = time.delta_secs();

    for (entity, mut pool, mut tf) in &mut pools_q {
        pool.elapsed += dt;
        let t = (pool.elapsed / pool.duration).clamp(0.0, 1.0);
        // Expand quickly over the first half, then smoothly shrink out so there is no pop without per-entity material clones.
        let radius = if t < 0.45 {
            let k = t / 0.45;
            pool.max_radius * (0.45 + 0.55 * (1.0 - (1.0 - k) * (1.0 - k)))
        } else {
            let k = (t - 0.45) / 0.55;
            pool.max_radius * (1.0 - k * k).max(0.02)
        };
        tf.scale = Vec3::splat(radius);
        if pool.elapsed >= pool.duration {
            commands.entity(entity).despawn();
        }
    }

    for (entity, mut flash, mut tf) in &mut flashes_q {
        flash.elapsed += dt;
        let t = (flash.elapsed / flash.duration).clamp(0.0, 1.0);
        let scale = (flash.initial_scale * (1.0 - 0.85 * t)).max(0.05);
        tf.scale = Vec3::splat(scale);
        if flash.elapsed >= flash.duration {
            commands.entity(entity).despawn();
        }
    }
}

/// Updates persistent [`AmbientLightPool`] visibility live and breathing pulse while unpaused.
pub(crate) fn sync_ambient_light_pools_system(
    time: Res<Time>,
    paused: Res<SimPaused>,
    settings: Res<AppSettings>,
    mut sim_time: Local<f32>,
    mut pools_q: Query<(&AmbientLightPool, &mut Visibility, &mut Transform)>,
) {
    let show = settings.graphics.light_pools == LightPoolMode::All;
    let desired_vis = if show {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    let playing = !paused.0;
    if playing {
        *sim_time += time.delta_secs();
    }
    let t = *sim_time;

    for (pool, mut vis, mut tf) in &mut pools_q {
        if *vis != desired_vis {
            *vis = desired_vis;
        }
        if show && playing {
            let pulse = 1.0 + pool.pulse_amp * (t * pool.pulse_speed).sin();
            tf.scale = Vec3::splat(pool.base_radius * pulse);
        }
    }
}
