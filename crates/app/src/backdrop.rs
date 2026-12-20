//! 3-layer camera-relative parallax starfield and procedural sector-specific geometric backdrops.

use bevy::prelude::*;
use domain::sector::SectorId;
use domain::settings::BackdropQuality;
use sim::{ActiveSector, SectorChangedMessage, WorldConfig};

use crate::meshes::build_asteroid_silhouette_mesh;
use crate::settings::AppSettings;

const STAR_WRAP_W: f32 = 3_600.0;
const STAR_WRAP_H: f32 = 2_200.0;

#[derive(Component)]
pub struct ParallaxStar {
    base_offset: Vec2,
    parallax: f32,
}

#[derive(Component)]
pub struct SectorBackdropEntity;

#[derive(Component)]
pub struct DriftingBackdrop {
    velocity: Vec2,
    rot_speed: f32,
}

#[derive(Component)]
pub struct PulsingSingularity {
    base_scale: f32,
    phase: f32,
}

/// Pre-allocated GPU meshes and materials for all 4 sector backdrops, allocated once at `Startup`
/// so sector warps never leak assets via `meshes.add` / `materials.add` in `Update`.
#[derive(Resource)]
pub struct BackdropAssets {
    // Frontier Bay
    frontier_nebula_mesh: Handle<Mesh>,
    frontier_nebula_mats: [Handle<ColorMaterial>; 2],
    // Amber Belt
    amber_asteroid_mesh: Handle<Mesh>,
    amber_dust_ring_mesh: Handle<Mesh>,
    amber_rock_mats: [Handle<ColorMaterial>; 2],
    amber_dust_mat: Handle<ColorMaterial>,
    // Crimson Rift
    crimson_outer_ring: Handle<Mesh>,
    crimson_mid_ring: Handle<Mesh>,
    crimson_core_mesh: Handle<Mesh>,
    crimson_rift_shard: Handle<Mesh>,
    crimson_outer_mat: Handle<ColorMaterial>,
    crimson_mid_mat: Handle<ColorMaterial>,
    crimson_core_mat: Handle<ColorMaterial>,
    crimson_shard_mat: Handle<ColorMaterial>,
    // Defense Gate
    defense_outer_ring: Handle<Mesh>,
    defense_inner_ring: Handle<Mesh>,
    defense_hex_glyph: Handle<Mesh>,
    defense_gold_mat: Handle<ColorMaterial>,
    defense_indigo_mat: Handle<ColorMaterial>,
}

impl BackdropAssets {
    fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<ColorMaterial>) -> Self {
        Self {
            frontier_nebula_mesh: meshes.add(RegularPolygon::new(420.0, 6)),
            frontier_nebula_mats: [
                materials.add(ColorMaterial::from_color(Color::srgba(
                    0.08, 0.32, 0.58, 0.07,
                ))),
                materials.add(ColorMaterial::from_color(Color::srgba(
                    0.05, 0.45, 0.55, 0.06,
                ))),
            ],
            amber_asteroid_mesh: meshes.add(build_asteroid_silhouette_mesh(95.0)),
            amber_dust_ring_mesh: meshes.add(Annulus::new(220.0, 260.0)),
            amber_rock_mats: [
                materials.add(ColorMaterial::from_color(Color::srgba(
                    0.48, 0.30, 0.14, 0.14,
                ))),
                materials.add(ColorMaterial::from_color(Color::srgba(
                    0.36, 0.24, 0.12, 0.18,
                ))),
            ],
            amber_dust_mat: materials.add(ColorMaterial::from_color(Color::srgba(
                0.78, 0.48, 0.16, 0.06,
            ))),
            crimson_outer_ring: meshes.add(Annulus::new(520.0, 620.0)),
            crimson_mid_ring: meshes.add(Annulus::new(300.0, 360.0)),
            crimson_core_mesh: meshes.add(Circle::new(220.0)),
            crimson_rift_shard: meshes.add(RegularPolygon::new(260.0, 5)),
            crimson_outer_mat: materials.add(ColorMaterial::from_color(Color::srgba(
                1.4, 0.14, 0.55, 0.12,
            ))),
            crimson_mid_mat: materials.add(ColorMaterial::from_color(Color::srgba(
                1.8, 0.12, 0.35, 0.16,
            ))),
            crimson_core_mat: materials.add(ColorMaterial::from_color(Color::srgba(
                0.28, 0.02, 0.12, 0.35,
            ))),
            crimson_shard_mat: materials.add(ColorMaterial::from_color(Color::srgba(
                0.75, 0.08, 0.38, 0.07,
            ))),
            defense_outer_ring: meshes.add(Annulus::new(920.0, 955.0)),
            defense_inner_ring: meshes.add(Annulus::new(420.0, 445.0)),
            defense_hex_glyph: meshes.add(RegularPolygon::new(180.0, 6)),
            defense_gold_mat: materials.add(ColorMaterial::from_color(Color::srgba(
                0.85, 0.62, 0.16, 0.09,
            ))),
            defense_indigo_mat: materials.add(ColorMaterial::from_color(Color::srgba(
                0.38, 0.20, 0.78, 0.08,
            ))),
        }
    }
}

pub fn spawn_parallax_starfield(mut commands: Commands) {
    let mut seed: u64 = 0xDEAD_BEEF_CAFE_0020;
    let mut next_f32 = || {
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let bits = ((z ^ (z >> 31)) >> 40) as u32;
        (bits as f32) / ((1u32 << 24) as f32)
    };

    // (count, parallax_factor, size, z_depth, alpha)
    let layers = [
        (160usize, 0.15_f32, 1.5_f32, -26.0_f32, 0.35_f32),
        (120usize, 0.40_f32, 2.2_f32, -23.0_f32, 0.62_f32),
        (70usize, 0.75_f32, 3.2_f32, -20.0_f32, 0.90_f32),
    ];

    for (count, parallax, size, z, alpha) in layers {
        for i in 0..count {
            let base_x = next_f32() * STAR_WRAP_W;
            let base_y = next_f32() * STAR_WRAP_H;
            let color = if i % 9 == 0 {
                Color::srgba(0.65, 1.15, 1.45, alpha)
            } else if i % 13 == 0 {
                Color::srgba(1.30, 0.95, 0.65, alpha)
            } else {
                Color::srgba(0.95, 0.98, 1.05, alpha)
            };

            commands.spawn((
                ParallaxStar {
                    base_offset: Vec2::new(base_x, base_y),
                    parallax,
                },
                Sprite::from_color(color, Vec2::splat(size)),
                Transform::from_xyz(base_x, base_y, z),
            ));
        }
    }
}

pub fn update_parallax_starfield(
    active_sector: Res<ActiveSector>,
    camera_q: Query<&Transform, With<Camera2d>>,
    mut stars_q: Query<(&ParallaxStar, &mut Transform), Without<Camera2d>>,
    mut last_cam_pos: Local<Option<Vec2>>,
    mut last_sector: Local<Option<SectorId>>,
) {
    let Ok(cam) = camera_q.single() else {
        return;
    };
    let cam_pos = cam.translation.truncate();
    let sector = active_sector.current;
    if *last_sector == Some(sector)
        && let Some(prev) = *last_cam_pos
        && (cam_pos - prev).length_squared() <= 1e-4
    {
        return;
    }
    *last_cam_pos = Some(cam_pos);
    *last_sector = Some(sector);

    let half_w = STAR_WRAP_W * 0.5;
    let half_h = STAR_WRAP_H * 0.5;

    for (star, mut transform) in &mut stars_q {
        let raw_x =
            (star.base_offset.x - cam_pos.x * star.parallax).rem_euclid(STAR_WRAP_W) - half_w;
        let raw_y =
            (star.base_offset.y - cam_pos.y * star.parallax).rem_euclid(STAR_WRAP_H) - half_h;
        transform.translation.x = cam_pos.x + raw_x;
        transform.translation.y = cam_pos.y + raw_y;
    }
}

pub fn spawn_initial_sector_backdrop(
    mut commands: Commands,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    settings: Res<AppSettings>,
    mut clear_color: ResMut<ClearColor>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    let assets = BackdropAssets::new(&mut meshes, &mut materials);
    build_sector_backdrop(
        &mut commands,
        active_sector.current,
        &config,
        settings.graphics.backdrop_quality,
        &mut clear_color,
        &assets,
    );
    commands.insert_resource(assets);
}

#[allow(clippy::too_many_arguments)]
pub fn rebuild_backdrop_on_sector_change(
    mut commands: Commands,
    config: Res<WorldConfig>,
    settings: Res<AppSettings>,
    mut clear_color: ResMut<ClearColor>,
    assets: Res<BackdropAssets>,
    mut sector_msgs: MessageReader<SectorChangedMessage>,
    existing_q: Query<Entity, With<SectorBackdropEntity>>,
) {
    let Some(last_msg) = sector_msgs.read().last().copied() else {
        return;
    };

    for entity in &existing_q {
        commands.entity(entity).despawn();
    }

    build_sector_backdrop(
        &mut commands,
        last_msg.to,
        &config,
        settings.graphics.backdrop_quality,
        &mut clear_color,
        &assets,
    );
}

fn build_sector_backdrop(
    commands: &mut Commands,
    sector: SectorId,
    config: &WorldConfig,
    backdrop_quality: BackdropQuality,
    clear_color: &mut ClearColor,
    assets: &BackdropAssets,
) {
    let static_vis = if backdrop_quality == BackdropQuality::Off {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    let mut seed: u64 = match sector {
        SectorId::FrontierBay => 0xF001_BA77_0001,
        SectorId::AmberBelt => 0xA8BE_4B31_0002,
        SectorId::CrimsonRift => 0xC815_0A4F_0003,
        SectorId::DefenseGate => 0xDEF0_6A7E_0004,
    };
    let mut next_f32 = || {
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let bits = ((z ^ (z >> 31)) >> 40) as u32;
        (bits as f32) / ((1u32 << 24) as f32)
    };

    match sector {
        SectorId::FrontierBay => {
            clear_color.0 = Color::srgb(0.014, 0.024, 0.055);
            for i in 0..14 {
                let x = next_f32() * config.width;
                let y = next_f32() * config.height;
                let scale = 0.7 + next_f32() * 1.4;
                let rot = next_f32() * std::f32::consts::TAU;
                commands.spawn((
                    SectorBackdropEntity,
                    Mesh2d(assets.frontier_nebula_mesh.clone()),
                    MeshMaterial2d(
                        assets.frontier_nebula_mats[i % assets.frontier_nebula_mats.len()].clone(),
                    ),
                    Transform::from_xyz(x, y, -16.0)
                        .with_rotation(Quat::from_rotation_z(rot))
                        .with_scale(Vec3::splat(scale)),
                    static_vis,
                ));
            }
        }
        SectorId::AmberBelt => {
            clear_color.0 = Color::srgb(0.046, 0.032, 0.020);
            for i in 0..28 {
                let x = next_f32() * config.width;
                let y = next_f32() * config.height;
                let scale = 0.55 + next_f32() * 1.5;
                let vx = (next_f32() - 0.5) * 14.0;
                let vy = (next_f32() - 0.5) * 14.0;
                let rot_speed = (next_f32() - 0.5) * 0.25;
                commands.spawn((
                    SectorBackdropEntity,
                    DriftingBackdrop {
                        velocity: Vec2::new(vx, vy),
                        rot_speed,
                    },
                    Mesh2d(assets.amber_asteroid_mesh.clone()),
                    MeshMaterial2d(
                        assets.amber_rock_mats[i % assets.amber_rock_mats.len()].clone(),
                    ),
                    Transform::from_xyz(x, y, -15.0)
                        .with_rotation(Quat::from_rotation_z(next_f32() * std::f32::consts::TAU))
                        .with_scale(Vec3::splat(scale)),
                ));
            }

            for _ in 0..8 {
                let x = next_f32() * config.width;
                let y = next_f32() * config.height;
                let scale = 0.9 + next_f32() * 1.6;
                commands.spawn((
                    SectorBackdropEntity,
                    Mesh2d(assets.amber_dust_ring_mesh.clone()),
                    MeshMaterial2d(assets.amber_dust_mat.clone()),
                    Transform::from_xyz(x, y, -17.0).with_scale(Vec3::splat(scale)),
                    static_vis,
                ));
            }
        }
        SectorId::CrimsonRift => {
            clear_color.0 = Color::srgb(0.048, 0.014, 0.036);
            let center = Vec2::new(config.width * 0.5, config.height * 0.5);

            commands.spawn((
                SectorBackdropEntity,
                PulsingSingularity {
                    base_scale: 1.0,
                    phase: 0.0,
                },
                Mesh2d(assets.crimson_outer_ring.clone()),
                MeshMaterial2d(assets.crimson_outer_mat.clone()),
                Transform::from_xyz(center.x, center.y, -17.0),
                static_vis,
            ));
            commands.spawn((
                SectorBackdropEntity,
                PulsingSingularity {
                    base_scale: 1.0,
                    phase: 1.4,
                },
                Mesh2d(assets.crimson_mid_ring.clone()),
                MeshMaterial2d(assets.crimson_mid_mat.clone()),
                Transform::from_xyz(center.x, center.y, -16.0),
                static_vis,
            ));
            commands.spawn((
                SectorBackdropEntity,
                PulsingSingularity {
                    base_scale: 1.0,
                    phase: 2.6,
                },
                Mesh2d(assets.crimson_core_mesh.clone()),
                MeshMaterial2d(assets.crimson_core_mat.clone()),
                Transform::from_xyz(center.x, center.y, -15.0),
                static_vis,
            ));

            for _ in 0..12 {
                let x = next_f32() * config.width;
                let y = next_f32() * config.height;
                let scale = 0.6 + next_f32() * 1.3;
                commands.spawn((
                    SectorBackdropEntity,
                    Mesh2d(assets.crimson_rift_shard.clone()),
                    MeshMaterial2d(assets.crimson_shard_mat.clone()),
                    Transform::from_xyz(x, y, -18.0)
                        .with_rotation(Quat::from_rotation_z(next_f32() * std::f32::consts::TAU))
                        .with_scale(Vec3::splat(scale)),
                    static_vis,
                ));
            }
        }
        SectorId::DefenseGate => {
            clear_color.0 = Color::srgb(0.022, 0.016, 0.055);
            let cx = config.width * 0.5;
            let cy = config.height * 0.5;
            commands.spawn((
                SectorBackdropEntity,
                Mesh2d(assets.defense_outer_ring.clone()),
                MeshMaterial2d(assets.defense_gold_mat.clone()),
                Transform::from_xyz(cx, cy, -16.0),
                static_vis,
            ));
            commands.spawn((
                SectorBackdropEntity,
                Mesh2d(assets.defense_inner_ring.clone()),
                MeshMaterial2d(assets.defense_indigo_mat.clone()),
                Transform::from_xyz(cx, cy, -16.5),
                static_vis,
            ));
            for i in 0..6 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_3;
                commands.spawn((
                    SectorBackdropEntity,
                    Mesh2d(assets.defense_hex_glyph.clone()),
                    MeshMaterial2d(if i % 2 == 0 {
                        assets.defense_gold_mat.clone()
                    } else {
                        assets.defense_indigo_mat.clone()
                    }),
                    Transform::from_xyz(cx + a.cos() * 720.0, cy + a.sin() * 720.0, -17.0)
                        .with_rotation(Quat::from_rotation_z(a)),
                    static_vis,
                ));
            }
        }
    }
}

pub fn animate_sector_backdrops(
    time: Res<Time>,
    config: Res<WorldConfig>,
    mut drifting_q: Query<(&DriftingBackdrop, &mut Transform), Without<PulsingSingularity>>,
    mut singularity_q: Query<(&PulsingSingularity, &mut Transform), Without<DriftingBackdrop>>,
) {
    let dt = time.delta_secs();
    let elapsed = time.elapsed_secs();

    for (drift, mut transform) in &mut drifting_q {
        transform.translation.x =
            (transform.translation.x + drift.velocity.x * dt).rem_euclid(config.width);
        transform.translation.y =
            (transform.translation.y + drift.velocity.y * dt).rem_euclid(config.height);
        transform.rotate_z(drift.rot_speed * dt);
    }

    for (sing, mut transform) in &mut singularity_q {
        let pulse = 1.0 + 0.06 * (elapsed * 1.2 + sing.phase).sin();
        transform.scale = Vec3::splat(sing.base_scale * pulse);
    }
}

pub fn draw_sector_grid_gizmos(
    active_sector: Res<ActiveSector>,
    camera_q: Query<(&Transform, &Projection), With<Camera2d>>,
    mut gizmos: Gizmos,
) {
    let grid_color = match active_sector.current {
        SectorId::FrontierBay => Color::srgba(0.15, 0.55, 0.85, 0.07),
        SectorId::AmberBelt => return,
        SectorId::CrimsonRift => Color::srgba(0.95, 0.12, 0.35, 0.08),
        SectorId::DefenseGate => Color::srgba(0.85, 0.65, 0.22, 0.09),
    };

    let Ok((cam_tf, proj)) = camera_q.single() else {
        return;
    };
    let aabb = crate::gizmos::compute_visible_aabb(cam_tf, proj);
    let spacing = 320.0_f32;
    let start_x = (aabb.min.x / spacing).floor() * spacing;
    let end_x = aabb.max.x;
    let start_y = (aabb.min.y / spacing).floor() * spacing;
    let end_y = aabb.max.y;

    let mut x = start_x;
    while x <= end_x {
        gizmos.line_2d(Vec2::new(x, start_y), Vec2::new(x, end_y), grid_color);
        x += spacing;
    }

    let mut y = start_y;
    while y <= end_y {
        gizmos.line_2d(Vec2::new(start_x, y), Vec2::new(end_x, y), grid_color);
        y += spacing;
    }
}
