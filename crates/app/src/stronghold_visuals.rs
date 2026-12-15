//! Procedural 2D neon vector meshes, cached HDR materials, animations, and
//! viewport-culled barrier tether / perimeter / alien beam gizmos for Alien Strongholds.

use std::f32::consts::TAU;

use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::sector::SectorId;
use domain::stronghold::{AlienTurretKind, STRONGHOLD_EXCLUSION_RADIUS, stronghold_profile};
use sim::{AlienDefenseTurret, Health, Position2D, StrongholdCore, StrongholdShieldPylon};

use crate::meshes::build_2d_mesh;
use crate::vfx::HitFlash;
use crate::visuals::VectorAssets;

const CULL_MARGIN_PX: f32 = 340.0;

#[derive(Component)]
pub struct StrongholdCoreInner;

/// Pre-allocated procedural vector meshes and HDR materials for Alien Strongholds & Defense Turrets.
#[derive(Resource)]
pub struct StrongholdVectorAssets {
    pub core_hull_mesh: Handle<Mesh>,
    pub core_inner_mesh: Handle<Mesh>,
    pub pylon_mesh: Handle<Mesh>,
    pub turret_plasma_mesh: Handle<Mesh>,
    pub turret_beam_mesh: Handle<Mesh>,

    pub amber_core_mat: Handle<ColorMaterial>,
    pub crimson_core_mat: Handle<ColorMaterial>,
    pub inner_locked_mat: Handle<ColorMaterial>,
    pub inner_vulnerable_mat: Handle<ColorMaterial>,
    pub pylon_mat: Handle<ColorMaterial>,
    pub turret_plasma_mat: Handle<ColorMaterial>,
    pub turret_beam_mat: Handle<ColorMaterial>,
}

fn build_stronghold_core_hull_mesh() -> Mesh {
    // Octagonal armored citadel ring (~56px outer radius)
    let mut vertices = vec![[0.0, 0.0, 0.0]];
    let points = 8usize;
    for i in 0..points {
        let a = (i as f32 / points as f32) * TAU;
        let r = if i % 2 == 0 { 56.0 } else { 44.0 };
        vertices.push([a.cos() * r, a.sin() * r, 0.0]);
    }
    let mut indices = Vec::with_capacity(points * 3);
    for i in 0..points {
        let next = if i + 1 < points { i + 2 } else { 1 };
        indices.extend_from_slice(&[0, (i + 1) as u32, next as u32]);
    }
    build_2d_mesh(&vertices, &indices)
}

fn build_stronghold_core_inner_mesh() -> Mesh {
    let mut vertices = vec![[0.0, 0.0, 0.0]];
    for i in 0..4usize {
        let a = (i as f32 / 4.0) * TAU;
        vertices.push([a.cos() * 24.0, a.sin() * 24.0, 0.0]);
    }
    build_2d_mesh(&vertices, &[0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 1])
}

fn build_pylon_mesh() -> Mesh {
    let vertices = [
        [0.0, 24.0, 0.0],
        [18.0, 0.0, 0.0],
        [0.0, -24.0, 0.0],
        [-18.0, 0.0, 0.0],
    ];
    build_2d_mesh(&vertices, &[0, 1, 2, 0, 2, 3])
}

fn build_alien_plasma_turret_mesh() -> Mesh {
    // Heavy forward twin-mandible crimson battery (~24px)
    let vertices = [
        [0.0, 0.0, 0.0],
        [24.0, 10.0, 0.0],
        [6.0, 18.0, 0.0],
        [-18.0, 14.0, 0.0],
        [-22.0, 0.0, 0.0],
        [-18.0, -14.0, 0.0],
        [6.0, -18.0, 0.0],
        [24.0, -10.0, 0.0],
        [10.0, 0.0, 0.0],
    ];
    let indices = [
        0, 8, 1, 0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5, 0, 5, 6, 0, 6, 7, 0, 7, 8,
    ];
    build_2d_mesh(&vertices, &indices)
}

fn build_alien_beam_pylon_mesh() -> Mesh {
    // Sharp forward-pointing spire crystal (~26px)
    let vertices = [
        [26.0, 0.0, 0.0],
        [-6.0, 17.0, 0.0],
        [-22.0, 7.0, 0.0],
        [-22.0, -7.0, 0.0],
        [-6.0, -17.0, 0.0],
    ];
    build_2d_mesh(&vertices, &[0, 1, 2, 0, 2, 3, 0, 3, 4])
}

/// Initializes pre-allocated procedural meshes and HDR materials for Alien Strongholds at `Startup`.
pub fn init_stronghold_vector_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    let assets = StrongholdVectorAssets {
        core_hull_mesh: meshes.add(build_stronghold_core_hull_mesh()),
        core_inner_mesh: meshes.add(build_stronghold_core_inner_mesh()),
        pylon_mesh: meshes.add(build_pylon_mesh()),
        turret_plasma_mesh: meshes.add(build_alien_plasma_turret_mesh()),
        turret_beam_mesh: meshes.add(build_alien_beam_pylon_mesh()),

        amber_core_mat: materials.add(ColorMaterial::from(Color::srgb(3.2, 1.45, 0.35))),
        crimson_core_mat: materials.add(ColorMaterial::from(Color::srgb(3.4, 0.32, 0.85))),
        inner_locked_mat: materials.add(ColorMaterial::from(Color::srgb(0.45, 2.8, 3.6))),
        inner_vulnerable_mat: materials.add(ColorMaterial::from(Color::srgb(3.8, 0.55, 0.40))),
        pylon_mat: materials.add(ColorMaterial::from(Color::srgb(0.55, 2.9, 3.8))),
        turret_plasma_mat: materials.add(ColorMaterial::from(Color::srgb(3.3, 0.45, 0.90))),
        turret_beam_mat: materials.add(ColorMaterial::from(Color::srgb(3.6, 0.28, 0.52))),
    };
    commands.insert_resource(assets);
}

/// Attaches procedural meshes & materials to newly spawned Stronghold entities.
#[allow(clippy::type_complexity)]
pub fn attach_stronghold_visuals(
    mut commands: Commands,
    assets: Res<StrongholdVectorAssets>,
    cores_q: Query<(Entity, &StrongholdCore), Without<Mesh2d>>,
    pylons_q: Query<Entity, (With<StrongholdShieldPylon>, Without<Mesh2d>)>,
    turrets_q: Query<(Entity, &AlienDefenseTurret), Without<Mesh2d>>,
) {
    for (entity, core) in &cores_q {
        let hull_mat = match core.sector {
            SectorId::CrimsonRift => assets.crimson_core_mat.clone(),
            _ => assets.amber_core_mat.clone(),
        };
        let inner_mat = if core.barrier_active {
            assets.inner_locked_mat.clone()
        } else {
            assets.inner_vulnerable_mat.clone()
        };
        commands
            .entity(entity)
            .insert((
                Mesh2d(assets.core_hull_mesh.clone()),
                MeshMaterial2d(hull_mat),
                HitFlash(0.0),
            ))
            .with_children(|p| {
                p.spawn((
                    StrongholdCoreInner,
                    Mesh2d(assets.core_inner_mesh.clone()),
                    MeshMaterial2d(inner_mat),
                    Transform::from_xyz(0.0, 0.0, 0.2),
                ));
            });
    }

    for entity in &pylons_q {
        commands.entity(entity).insert((
            Mesh2d(assets.pylon_mesh.clone()),
            MeshMaterial2d(assets.pylon_mat.clone()),
            HitFlash(0.0),
        ));
    }

    for (entity, turret) in &turrets_q {
        let (mesh, mat) = match turret.kind {
            AlienTurretKind::PlasmaBattery => (
                assets.turret_plasma_mesh.clone(),
                assets.turret_plasma_mat.clone(),
            ),
            AlienTurretKind::BeamPylon => (
                assets.turret_beam_mesh.clone(),
                assets.turret_beam_mat.clone(),
            ),
        };
        commands
            .entity(entity)
            .insert((Mesh2d(mesh), MeshMaterial2d(mat), HitFlash(0.0)));
    }
}

/// Animates Stronghold meshes, ticks `HitFlash` material swaps, and draws viewport-culled
/// energy tethers, barrier rings, exclusion perimeter indicators, and hostile Beam Pylon flashes.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn animate_stronghold_and_draw_gizmos(
    time: Res<Time>,
    assets: Res<StrongholdVectorAssets>,
    vector_assets: Res<VectorAssets>,
    mut gizmos: Gizmos,
    camera_q: Query<(&Transform, &Projection), With<Camera2d>>,
    mut cores_q: Query<
        (
            &StrongholdCore,
            &Position2D,
            &Health,
            &mut Transform,
            &mut HitFlash,
            &mut MeshMaterial2d<ColorMaterial>,
        ),
        (
            Without<Camera2d>,
            Without<StrongholdCoreInner>,
            Without<StrongholdShieldPylon>,
            Without<AlienDefenseTurret>,
        ),
    >,
    mut inner_q: Query<
        (&ChildOf, &mut Transform, &mut MeshMaterial2d<ColorMaterial>),
        (
            With<StrongholdCoreInner>,
            Without<StrongholdCore>,
            Without<StrongholdShieldPylon>,
            Without<AlienDefenseTurret>,
            Without<Camera2d>,
        ),
    >,
    mut pylons_q: Query<
        (
            &StrongholdShieldPylon,
            &Position2D,
            &Health,
            &mut HitFlash,
            &mut MeshMaterial2d<ColorMaterial>,
        ),
        (
            Without<StrongholdCore>,
            Without<StrongholdCoreInner>,
            Without<AlienDefenseTurret>,
        ),
    >,
    mut turrets_q: Query<
        (
            &AlienDefenseTurret,
            &Position2D,
            &Health,
            &mut HitFlash,
            &mut MeshMaterial2d<ColorMaterial>,
        ),
        (
            Without<StrongholdCore>,
            Without<StrongholdCoreInner>,
            Without<StrongholdShieldPylon>,
        ),
    >,
) {
    let t = time.elapsed_secs();
    let dt = time.delta_secs();
    let visible = camera_q.single().ok().and_then(|(tf, proj)| {
        if let Projection::Orthographic(ortho) = proj {
            let half = (ortho.area.size() * 0.5) + Vec2::splat(CULL_MARGIN_PX);
            let center = tf.translation.truncate();
            Some(Rect::from_center_half_size(center, half))
        } else {
            None
        }
    });

    for (core, pos, hp, mut tf, mut flash, mut mat) in &mut cores_q {
        if flash.0 > 0.0 {
            flash.0 = (flash.0 - dt).max(0.0);
        }
        let target_mat = if flash.0 > 0.0 {
            &vector_assets.hit_flash_mat
        } else {
            match core.sector {
                SectorId::CrimsonRift => &assets.crimson_core_mat,
                _ => &assets.amber_core_mat,
            }
        };
        if mat.0 != *target_mat {
            mat.0 = target_mat.clone();
        }

        if is_destroyed(hp.current) {
            continue;
        }
        tf.rotation = Quat::from_rotation_z(t * 0.18);

        if visible.is_some_and(|r| !r.contains(pos.0)) {
            // Also check exclusion ring visibility before skipping perimeter ring
            let expanded = visible.map(|r| r.inflate(STRONGHOLD_EXCLUSION_RADIUS));
            if expanded.is_some_and(|r| !r.contains(pos.0)) {
                continue;
            }
        }

        let accent = stronghold_profile(core.sector).map_or_else(
            || Color::srgba(2.8, 0.8, 0.4, 0.24),
            |p| {
                Color::srgba(
                    p.primary_color_rgb[0] * 0.8,
                    p.primary_color_rgb[1] * 0.8,
                    p.primary_color_rgb[2] * 0.8,
                    0.22,
                )
            },
        );

        // Subtle exclusion / danger perimeter ring
        gizmos.circle_2d(
            Isometry2d::from_translation(pos.0),
            STRONGHOLD_EXCLUSION_RADIUS,
            accent,
        );

        // Glowing Core Barrier Ring when Shield Pylons keep Core invulnerable
        if core.barrier_active {
            let pulse = 0.5 + 0.5 * (t * 5.0).sin();
            gizmos.circle_2d(
                Isometry2d::from_translation(pos.0),
                74.0 + pulse * 5.0,
                Color::srgba(0.45, 2.8, 3.6, 0.85),
            );
            gizmos.circle_2d(
                Isometry2d::from_translation(pos.0),
                82.0 + pulse * 5.0,
                Color::srgba(3.4, 2.4, 0.5, 0.45),
            );
        }
    }

    for (child_of, mut inner_tf, mut mat) in &mut inner_q {
        if let Ok((core, ..)) = cores_q.get(child_of.parent()) {
            inner_tf.rotation = Quat::from_rotation_z(-t * 0.9);
            let target_mat = if core.barrier_active {
                &assets.inner_locked_mat
            } else {
                &assets.inner_vulnerable_mat
            };
            if mat.0 != *target_mat {
                mat.0 = target_mat.clone();
            }
        }
    }

    for (pylon, pos, hp, mut flash, mut mat) in &mut pylons_q {
        if flash.0 > 0.0 {
            flash.0 = (flash.0 - dt).max(0.0);
        }
        let target_mat = if flash.0 > 0.0 {
            &vector_assets.hit_flash_mat
        } else {
            &assets.pylon_mat
        };
        if mat.0 != *target_mat {
            mat.0 = target_mat.clone();
        }
        if is_destroyed(hp.current) {
            continue;
        }
        if visible.is_some_and(|r| !r.contains(pos.0) && !r.contains(pylon.core_pos)) {
            continue;
        }
        let pulse = 0.65 + 0.35 * (t * 6.5 + pylon.orbit_angle).sin();
        gizmos.line_2d(
            pylon.core_pos,
            pos.0,
            Color::srgba(0.45 * pulse, 2.9 * pulse, 3.8 * pulse, 0.85),
        );
    }

    for (turret, pos, hp, mut flash, mut mat) in &mut turrets_q {
        if flash.0 > 0.0 {
            flash.0 = (flash.0 - dt).max(0.0);
        }
        let target_mat = if flash.0 > 0.0 {
            &vector_assets.hit_flash_mat
        } else {
            match turret.kind {
                AlienTurretKind::PlasmaBattery => &assets.turret_plasma_mat,
                AlienTurretKind::BeamPylon => &assets.turret_beam_mat,
            }
        };
        if mat.0 != *target_mat {
            mat.0 = target_mat.clone();
        }
        if is_destroyed(hp.current) || turret.beam_flash_timer <= 0.0 {
            continue;
        }
        if let Some(target_pos) = turret.beam_target {
            if visible.is_some_and(|r| !r.contains(pos.0) && !r.contains(target_pos)) {
                continue;
            }
            let alpha = (turret.beam_flash_timer / 0.22).clamp(0.0, 1.0);
            gizmos.line_2d(
                pos.0,
                target_pos,
                Color::srgba(3.8 * alpha, 0.35 * alpha, 0.95 * alpha, 0.95),
            );
        }
    }
}
