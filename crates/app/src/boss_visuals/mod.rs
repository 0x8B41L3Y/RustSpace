//! Procedural 2D neon vector meshes, cached HDR materials, animations, and
//! viewport-culled combat telegraph gizmos for Bosses, Shield Pylons, Swarmer lunges,
//! and Juggernaut 5-bolt barrages.

use std::f32::consts::TAU;

use bevy::prelude::*;
use domain::boss::{BossPhase, BossProfileId, boss_profile};
use domain::status_effects::StatusEffectKind;
use sim::{Boss, BossShieldPylon, StatusEffects};

use crate::meshes::{ColorMeshBuilder, Z_ACCENT, Z_ARMOR, Z_BEVEL, Z_RECESS};
use crate::settings::AppSettings;
use crate::shaders::{PlasmaCoreAssets, spawn_plasma_core_child};
use crate::vfx::{HitFlash, spawn_ambient_light_pool_child};
use crate::visuals::{ArticulatedTurret, VectorAssets};

mod gizmos;

pub use gizmos::draw_boss_and_telegraph_gizmos;

#[derive(Component)]
pub struct BossInnerRing;

/// Pre-allocated procedural vector meshes and HDR materials for all 3 Boss profiles & Shield Pylons.
#[derive(Resource)]
pub struct BossVectorAssets {
    pub amber_overseer_mesh: Handle<Mesh>,
    pub crimson_leviathan_mesh: Handle<Mesh>,
    pub galaxy_warden_mesh: Handle<Mesh>,
    pub boss_inner_ring_mesh: Handle<Mesh>,
    pub boss_core_mesh: Handle<Mesh>,
    pub pylon_mesh: Handle<Mesh>,
    pub pylon_core_mesh: Handle<Mesh>,

    pub amber_hull_mat: Handle<ColorMaterial>,
    pub amber_accent_mat: Handle<ColorMaterial>,
    pub crimson_hull_mat: Handle<ColorMaterial>,
    pub crimson_accent_mat: Handle<ColorMaterial>,
    pub warden_hull_mat: Handle<ColorMaterial>,
    pub warden_accent_mat: Handle<ColorMaterial>,
    pub pylon_mat: Handle<ColorMaterial>,
    pub pylon_core_mat: Handle<ColorMaterial>,
    pub invulnerable_hull_mat: Handle<ColorMaterial>,
    pub overdrive_hull_mat: Handle<ColorMaterial>,
}

impl BossVectorAssets {
    #[must_use]
    pub fn hull_mesh(&self, profile: BossProfileId) -> Handle<Mesh> {
        match profile {
            BossProfileId::AmberOverseer => self.amber_overseer_mesh.clone(),
            BossProfileId::CrimsonLeviathan => self.crimson_leviathan_mesh.clone(),
            BossProfileId::GalaxyGateWarden => self.galaxy_warden_mesh.clone(),
        }
    }

    #[must_use]
    pub fn hull_mat(&self, profile: BossProfileId) -> Handle<ColorMaterial> {
        match profile {
            BossProfileId::AmberOverseer => self.amber_hull_mat.clone(),
            BossProfileId::CrimsonLeviathan => self.crimson_hull_mat.clone(),
            BossProfileId::GalaxyGateWarden => self.warden_hull_mat.clone(),
        }
    }

    #[must_use]
    pub fn accent_mat(&self, profile: BossProfileId) -> Handle<ColorMaterial> {
        match profile {
            BossProfileId::AmberOverseer => self.amber_accent_mat.clone(),
            BossProfileId::CrimsonLeviathan => self.crimson_accent_mat.clone(),
            BossProfileId::GalaxyGateWarden => self.warden_accent_mat.clone(),
        }
    }
}

fn build_amber_overseer_mesh() -> Mesh {
    // Broad swept command hull with heavy forward mandible crests (~64px radius)
    let mut b = ColorMeshBuilder::new();
    let armor = [0.18, 0.11, 0.06, 1.0];
    let bevel = [0.34, 0.21, 0.10, 1.0];
    let recess = [0.05, 0.03, 0.02, 1.0];
    let neon = [3.6, 1.65, 0.30, 1.0];
    let bright = [4.4, 2.8, 0.90, 1.0];

    let hull = [
        [66.0, 10.0],
        [44.0, 26.0],
        [10.0, 58.0],
        [-34.0, 48.0],
        [-58.0, 18.0],
        [-48.0, 0.0],
        [-58.0, -18.0],
        [-34.0, -48.0],
        [10.0, -58.0],
        [44.0, -26.0],
        [66.0, -10.0],
        [34.0, 0.0],
    ];
    b.push_convex_poly(&hull, Z_ARMOR, armor);
    let deck = [
        [36.0, 14.0],
        [10.0, 40.0],
        [-28.0, 34.0],
        [-42.0, 0.0],
        [-28.0, -34.0],
        [10.0, -40.0],
        [36.0, -14.0],
    ];
    b.push_convex_poly(&deck, Z_BEVEL, bevel);
    // Recessed forward emitter mouth
    b.push_tri([30.0, 0.0], [56.0, -9.0], [56.0, 9.0], Z_RECESS, recess);

    // Blazing amber mandible trim & wing conduit ribs
    for sign in [-1.0_f32, 1.0_f32] {
        b.push_strip(
            [65.0, 10.0 * sign],
            [44.0, 25.5 * sign],
            1.8,
            Z_ACCENT,
            bright,
        );
        b.push_strip(
            [44.0, 25.5 * sign],
            [10.0, 57.0 * sign],
            1.6,
            Z_ACCENT,
            neon,
        );
        b.push_strip(
            [10.0, 57.0 * sign],
            [-33.0, 47.0 * sign],
            1.4,
            Z_ACCENT,
            neon,
        );
        b.push_strip(
            [28.0, 10.0 * sign],
            [-22.0, 30.0 * sign],
            1.3,
            Z_ACCENT,
            neon,
        );
        b.push_strip([64.0, 9.5 * sign], [34.0, 0.0], 1.5, Z_ACCENT, bright);
    }
    b.build()
}

fn build_crimson_leviathan_mesh() -> Mesh {
    // Razor-spined dreadnought silhouette (~72px radius)
    let mut b = ColorMeshBuilder::new();
    let armor = [0.16, 0.06, 0.11, 1.0];
    let bevel = [0.31, 0.12, 0.21, 1.0];
    let recess = [0.05, 0.02, 0.04, 1.0];
    let neon = [3.8, 0.35, 0.90, 1.0];
    let bright = [4.5, 0.95, 1.4, 1.0];

    let hull = [
        [74.0, 0.0],
        [42.0, 22.0],
        [24.0, 66.0],
        [-14.0, 44.0],
        [-48.0, 62.0],
        [-68.0, 16.0],
        [-52.0, 0.0],
        [-68.0, -16.0],
        [-48.0, -62.0],
        [-14.0, -44.0],
        [24.0, -66.0],
        [42.0, -22.0],
    ];
    b.push_convex_poly(&hull, Z_ARMOR, armor);
    let spine = [
        [56.0, 0.0],
        [28.0, 18.0],
        [-18.0, 26.0],
        [-44.0, 0.0],
        [-18.0, -26.0],
        [28.0, -18.0],
    ];
    b.push_convex_poly(&spine, Z_BEVEL, bevel);
    // Recessed stern exhaust bay
    b.push_quad(
        [-62.0, -14.0],
        [-48.0, -14.0],
        [-48.0, 14.0],
        [-62.0, 14.0],
        Z_RECESS,
        recess,
    );

    // Blazing crimson-magenta lance & spine ribs
    b.push_strip([73.0, 0.0], [20.0, 0.0], 1.8, Z_ACCENT, bright);
    for sign in [-1.0_f32, 1.0_f32] {
        b.push_strip([73.0, 0.0], [41.5, 21.5 * sign], 1.7, Z_ACCENT, bright);
        b.push_strip(
            [41.5, 21.5 * sign],
            [23.5, 65.0 * sign],
            1.6,
            Z_ACCENT,
            neon,
        );
        b.push_strip(
            [-14.0, 43.0 * sign],
            [-47.5, 61.0 * sign],
            1.5,
            Z_ACCENT,
            neon,
        );
        b.push_strip(
            [22.0, 14.0 * sign],
            [-16.0, 24.0 * sign],
            1.3,
            Z_ACCENT,
            neon,
        );
    }
    b.push_strip([-58.0, -12.0], [-58.0, 12.0], 1.8, Z_ACCENT, bright);
    b.build()
}

fn build_galaxy_warden_mesh() -> Mesh {
    // Symmetrical 8-sided fortified gate citadel (~68px radius)
    let mut b = ColorMeshBuilder::new();
    let armor = [0.09, 0.14, 0.22, 1.0];
    let bevel = [0.22, 0.30, 0.42, 1.0];
    let neon = [0.45, 2.9, 4.0, 1.0];
    let gold = [3.6, 2.6, 0.55, 1.0];

    let outer: Vec<[f32; 2]> = (0..16)
        .map(|i| {
            let a = (i as f32 / 16.0) * TAU;
            let r = if i % 2 == 0 { 68.0 } else { 48.0 };
            [a.cos() * r, a.sin() * r]
        })
        .collect();
    b.push_convex_poly(&outer, Z_ARMOR, armor);
    let inner: Vec<[f32; 2]> = (0..16)
        .map(|i| {
            let a = (i as f32 / 16.0) * TAU;
            let r = if i % 2 == 0 { 52.0 } else { 38.0 };
            [a.cos() * r, a.sin() * r]
        })
        .collect();
    b.push_convex_poly(&inner, Z_BEVEL, bevel);

    for i in 0..16 {
        let p0 = outer[i];
        let p1 = outer[(i + 1) % 16];
        let color = if i % 2 == 0 { neon } else { gold };
        b.push_strip(p0, p1, 1.45, Z_ACCENT, color);
        if i % 2 == 0 {
            b.push_strip([p0[0] * 0.54, p0[1] * 0.54], p0, 1.35, Z_ACCENT, neon);
        }
    }
    b.build()
}

fn build_shield_pylon_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let armor = [0.08, 0.16, 0.23, 1.0];
    let bevel = [0.20, 0.34, 0.44, 1.0];
    let neon = [0.35, 3.0, 4.0, 1.0];

    let outer: Vec<[f32; 2]> = (0..12)
        .map(|i| {
            let a = (i as f32 / 12.0) * TAU;
            let r = if i % 2 == 0 { 24.0 } else { 14.0 };
            [a.cos() * r, a.sin() * r]
        })
        .collect();
    b.push_convex_poly(&outer, Z_ARMOR, armor);
    let inner: Vec<[f32; 2]> = (0..6)
        .map(|i| {
            let a = (i as f32 / 6.0) * TAU;
            [a.cos() * 11.5, a.sin() * 11.5]
        })
        .collect();
    b.push_convex_poly(&inner, Z_BEVEL, bevel);
    for i in 0..12 {
        b.push_strip(outer[i], outer[(i + 1) % 12], 1.1, Z_ACCENT, neon);
    }
    b.build()
}

pub fn init_boss_vector_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    let amber = boss_profile(BossProfileId::AmberOverseer);
    let crimson = boss_profile(BossProfileId::CrimsonLeviathan);
    let warden = boss_profile(BossProfileId::GalaxyGateWarden);

    let to_hdr = |rgb: [f32; 3]| Color::srgb(rgb[0], rgb[1], rgb[2]);

    commands.insert_resource(BossVectorAssets {
        amber_overseer_mesh: meshes.add(build_amber_overseer_mesh()),
        crimson_leviathan_mesh: meshes.add(build_crimson_leviathan_mesh()),
        galaxy_warden_mesh: meshes.add(build_galaxy_warden_mesh()),
        boss_inner_ring_mesh: meshes.add(Annulus::new(26.0, 34.0)),
        boss_core_mesh: meshes.add(Circle::new(15.0)),
        pylon_mesh: meshes.add(build_shield_pylon_mesh()),
        pylon_core_mesh: meshes.add(Circle::new(7.5)),

        amber_hull_mat: materials.add(ColorMaterial::from_color(Color::WHITE)),
        amber_accent_mat: materials.add(ColorMaterial::from_color(to_hdr(amber.accent_color_rgb))),
        crimson_hull_mat: materials.add(ColorMaterial::from_color(Color::WHITE)),
        crimson_accent_mat: materials
            .add(ColorMaterial::from_color(to_hdr(crimson.accent_color_rgb))),
        warden_hull_mat: materials.add(ColorMaterial::from_color(Color::WHITE)),
        warden_accent_mat: materials
            .add(ColorMaterial::from_color(to_hdr(warden.accent_color_rgb))),
        pylon_mat: materials.add(ColorMaterial::from_color(Color::WHITE)),
        pylon_core_mat: materials.add(ColorMaterial::from_color(Color::srgb(2.6, 3.2, 3.8))),
        invulnerable_hull_mat: materials
            .add(ColorMaterial::from_color(Color::linear_rgb(2.6, 2.2, 0.75))),
        overdrive_hull_mat: materials
            .add(ColorMaterial::from_color(Color::linear_rgb(3.2, 0.45, 1.2))),
    });
}

pub fn attach_boss_and_pylon_visuals(
    mut commands: Commands,
    boss_assets: Res<BossVectorAssets>,
    vector_assets: Res<VectorAssets>,
    plasma_assets: Res<PlasmaCoreAssets>,
    settings: Res<AppSettings>,
    boss_q: Query<(Entity, &Boss), Without<Mesh2d>>,
    pylon_q: Query<Entity, (With<BossShieldPylon>, Without<Mesh2d>)>,
) {
    let light_mode = settings.graphics.light_pools;
    let bg_quality = settings.graphics.backdrop_quality;
    for (entity, boss) in &boss_q {
        let pool_mat = match boss.profile {
            BossProfileId::AmberOverseer => vector_assets.light_pool_amber_mat.clone(),
            BossProfileId::CrimsonLeviathan => vector_assets.light_pool_crimson_mat.clone(),
            BossProfileId::GalaxyGateWarden => vector_assets.light_pool_purple_mat.clone(),
        };
        commands
            .entity(entity)
            .insert((
                Mesh2d(boss_assets.hull_mesh(boss.profile)),
                MeshMaterial2d(boss_assets.hull_mat(boss.profile)),
            ))
            .with_children(|parent| {
                parent.spawn((
                    BossInnerRing,
                    Mesh2d(boss_assets.boss_inner_ring_mesh.clone()),
                    MeshMaterial2d(boss_assets.accent_mat(boss.profile)),
                    Transform::from_xyz(0.0, 0.0, 0.4),
                ));
                parent.spawn((
                    Mesh2d(boss_assets.boss_core_mesh.clone()),
                    MeshMaterial2d(boss_assets.pylon_core_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.8),
                ));
                for y in [-26.0_f32, 26.0_f32] {
                    parent.spawn((
                        ArticulatedTurret::new(Vec2::new(14.0, y), 0.95, false, 700.0),
                        Mesh2d(vector_assets.turret_heavy_alien_mesh.clone()),
                        MeshMaterial2d(vector_assets.vertex_color_mat.clone()),
                        Transform::from_xyz(14.0, y, 0.95),
                    ));
                }
                spawn_plasma_core_child(
                    parent,
                    &plasma_assets,
                    plasma_assets.boss_core_mat.clone(),
                    48.0,
                    0.9,
                    bg_quality,
                );
                spawn_ambient_light_pool_child(
                    parent,
                    &vector_assets,
                    pool_mat,
                    155.0,
                    2.0,
                    0.09,
                    light_mode,
                );
            });
    }

    for entity in &pylon_q {
        commands
            .entity(entity)
            .insert((
                Mesh2d(boss_assets.pylon_mesh.clone()),
                MeshMaterial2d(boss_assets.pylon_mat.clone()),
            ))
            .with_children(|parent| {
                parent.spawn((
                    Mesh2d(boss_assets.pylon_core_mesh.clone()),
                    MeshMaterial2d(boss_assets.pylon_core_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.5),
                ));
            });
    }
}

#[allow(clippy::type_complexity)]
pub fn animate_boss_and_pylons_and_hit_flash(
    mut commands: Commands,
    time: Res<Time>,
    vector_assets: Res<VectorAssets>,
    boss_assets: Res<BossVectorAssets>,
    mut boss_q: Query<(
        Entity,
        &Boss,
        &mut MeshMaterial2d<ColorMaterial>,
        &StatusEffects,
        Option<&mut HitFlash>,
    )>,
    mut ring_q: Query<&mut Transform, (With<BossInnerRing>, Without<BossShieldPylon>)>,
    mut pylon_q: Query<
        (
            Entity,
            &mut MeshMaterial2d<ColorMaterial>,
            &mut Transform,
            Option<&mut HitFlash>,
        ),
        (With<BossShieldPylon>, Without<Boss>),
    >,
) {
    let dt = time.delta_secs();
    let elapsed = time.elapsed_secs();

    for mut tf in &mut ring_q {
        tf.rotate_z(1.2 * dt);
    }

    for (entity, boss, mut mat_handle, status, hit_flash) in &mut boss_q {
        let mut is_flashing = false;
        if let Some(mut flash) = hit_flash {
            flash.0 -= dt;
            if flash.0 <= 0.0 {
                commands.entity(entity).remove::<HitFlash>();
            } else {
                is_flashing = true;
            }
        }

        let desired = if is_flashing {
            vector_assets.hit_flash_mat.clone()
        } else if boss.is_invulnerable() {
            boss_assets.invulnerable_hull_mat.clone()
        } else if status
            .active
            .iter()
            .any(|e| e.kind == StatusEffectKind::Chill && e.remaining_ms > 0.0)
        {
            vector_assets.chilled_mat.clone()
        } else if status
            .active
            .iter()
            .any(|e| e.kind == StatusEffectKind::Corrode && e.remaining_ms > 0.0)
        {
            vector_assets.corroded_mat.clone()
        } else if boss.phase == BossPhase::Phase3Overdrive && (elapsed * 6.0).sin() > 0.2 {
            boss_assets.overdrive_hull_mat.clone()
        } else {
            boss_assets.hull_mat(boss.profile)
        };

        if mat_handle.0 != desired {
            mat_handle.0 = desired;
        }
    }

    for (entity, mut mat_handle, mut tf, hit_flash) in &mut pylon_q {
        tf.rotate_z(-2.4 * dt);
        let mut is_flashing = false;
        if let Some(mut flash) = hit_flash {
            flash.0 -= dt;
            if flash.0 <= 0.0 {
                commands.entity(entity).remove::<HitFlash>();
            } else {
                is_flashing = true;
            }
        }
        let desired = if is_flashing {
            vector_assets.hit_flash_mat.clone()
        } else {
            boss_assets.pylon_mat.clone()
        };
        if mat_handle.0 != desired {
            mat_handle.0 = desired;
        }
    }
}
