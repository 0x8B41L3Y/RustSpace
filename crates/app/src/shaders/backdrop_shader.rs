//! Procedural 4-sector nebula backdrop `Material2d` and live `BackdropQuality` switcher.

use bevy::asset::{AssetPath, embedded_asset, embedded_path};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dPlugin};
use domain::sector::SectorId;
use domain::settings::BackdropQuality;
use sim::{ActiveSector, SimPaused, WorldConfig};

use crate::backdrop::{DriftingBackdrop, SectorBackdropEntity};
use crate::settings::AppSettings;

/// 16-byte-aligned uniforms for `nebula_backdrop.wgsl`.
#[derive(ShaderType, Debug, Clone, Copy, PartialEq)]
pub struct NebulaUniforms {
    /// `x = elapsed_secs`, `y = sector_id (0..3)`, `z = detail_level (0 = Simplified, 1 = Full)`, `w = camera_scale`.
    pub time_and_mode: Vec4,
    /// `xy = camera_world_pos`, `zw = sector_size`.
    pub camera_and_sector: Vec4,
    pub color_primary: Vec4,
    pub color_secondary: Vec4,
    pub color_accent: Vec4,
}

/// Custom embedded WGSL backdrop material rendering procedural clouds, vortices, and lattices.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct NebulaBackdropMaterial {
    #[uniform(0)]
    pub uniforms: NebulaUniforms,
}

impl Material2d for NebulaBackdropMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("nebula_backdrop.wgsl"))
                .with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

/// Marker on the single camera-following fullscreen shader backdrop quad.
#[derive(Component)]
pub struct SectorShaderBackdrop;

/// Cached handle to the single shared [`NebulaBackdropMaterial`] instance.
#[derive(Resource)]
pub struct NebulaBackdropHandle(pub Handle<NebulaBackdropMaterial>);

/// Embedded WGSL palette `(sector_id_f32, primary, secondary, accent)` in linear RGBA.
#[must_use]
pub fn sector_nebula_palette(sector: SectorId) -> (f32, Vec4, Vec4, Vec4) {
    match sector {
        SectorId::FrontierBay => (
            0.0,
            Vec4::new(0.025, 0.075, 0.165, 1.0),
            Vec4::new(0.020, 0.175, 0.245, 1.0),
            Vec4::new(0.045, 0.260, 0.340, 1.0),
        ),
        SectorId::AmberBelt => (
            1.0,
            Vec4::new(0.095, 0.052, 0.022, 1.0),
            Vec4::new(0.240, 0.115, 0.032, 1.0),
            Vec4::new(0.360, 0.205, 0.055, 1.0),
        ),
        SectorId::CrimsonRift => (
            2.0,
            Vec4::new(0.090, 0.018, 0.075, 1.0),
            Vec4::new(0.285, 0.032, 0.130, 1.0),
            Vec4::new(0.420, 0.085, 0.220, 1.0),
        ),
        SectorId::DefenseGate => (
            3.0,
            Vec4::new(0.038, 0.026, 0.115, 1.0),
            Vec4::new(0.290, 0.205, 0.055, 1.0),
            Vec4::new(0.180, 0.155, 0.380, 1.0),
        ),
    }
}

pub(super) fn register_backdrop_shader(app: &mut App) {
    embedded_asset!(app, "nebula_backdrop.wgsl");
    app.add_plugins(Material2dPlugin::<NebulaBackdropMaterial>::default());
}

pub fn spawn_shader_backdrop_system(
    mut commands: Commands,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    settings: Res<AppSettings>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<NebulaBackdropMaterial>>,
) {
    let (sector_id, primary, secondary, accent) = sector_nebula_palette(active_sector.current);
    let detail_level = if settings.graphics.backdrop_quality == BackdropQuality::Full {
        1.0
    } else {
        0.0
    };
    let mat_handle = materials.add(NebulaBackdropMaterial {
        uniforms: NebulaUniforms {
            time_and_mode: Vec4::new(0.0, sector_id, detail_level, 1.0),
            camera_and_sector: Vec4::new(0.0, 0.0, config.width, config.height),
            color_primary: primary,
            color_secondary: secondary,
            color_accent: accent,
        },
    });
    let vis = if settings.graphics.backdrop_quality == BackdropQuality::Off {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };

    commands.spawn((
        SectorShaderBackdrop,
        Mesh2d(meshes.add(Rectangle::new(1.0, 1.0))),
        MeshMaterial2d(mat_handle.clone()),
        Transform::from_xyz(0.0, 0.0, -28.0).with_scale(Vec3::new(2400.0, 1500.0, 1.0)),
        vis,
    ));
    commands.insert_resource(NebulaBackdropHandle(mat_handle));
}

type BackdropCameraQuery<'w, 's> = Query<
    'w,
    's,
    (&'static Transform, &'static Projection),
    (With<Camera2d>, Without<SectorShaderBackdrop>),
>;

type StaticBackdropQuery<'w, 's> = Query<
    'w,
    's,
    &'static mut Visibility,
    (
        With<SectorBackdropEntity>,
        Without<SectorShaderBackdrop>,
        Without<DriftingBackdrop>,
    ),
>;

type DriftingBackdropQuery<'w, 's> = Query<
    'w,
    's,
    &'static mut Visibility,
    (
        With<SectorBackdropEntity>,
        With<DriftingBackdrop>,
        Without<SectorShaderBackdrop>,
    ),
>;

#[derive(bevy::ecs::system::SystemParam)]
pub struct BackdropSyncResources<'w> {
    time: Res<'w, Time>,
    active_sector: Res<'w, ActiveSector>,
    config: Res<'w, WorldConfig>,
    paused: Res<'w, SimPaused>,
    settings: Res<'w, AppSettings>,
    handle: Res<'w, NebulaBackdropHandle>,
}

pub fn sync_nebula_backdrop_system(
    res: BackdropSyncResources,
    mut sim_time: Local<f32>,
    mut materials: ResMut<Assets<NebulaBackdropMaterial>>,
    camera_q: BackdropCameraQuery<'_, '_>,
    mut backdrop_q: Query<(&mut Transform, &mut Visibility), With<SectorShaderBackdrop>>,
    mut static_bg_q: StaticBackdropQuery<'_, '_>,
    mut drifting_bg_q: DriftingBackdropQuery<'_, '_>,
) {
    if !res.paused.0 {
        *sim_time += res.time.delta_secs();
    }
    let quality = res.settings.graphics.backdrop_quality;
    let shader_on = quality != BackdropQuality::Off;

    let desired_shader_vis = if shader_on {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    let desired_static_vis = if shader_on {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };

    for mut vis in &mut static_bg_q {
        if *vis != desired_static_vis {
            *vis = desired_static_vis;
        }
    }
    // Keep drifting Amber Belt asteroid silhouettes visible in both shader and fallback modes.
    for mut vis in &mut drifting_bg_q {
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
    }

    let (cam_pos, cam_size, cam_scale) = camera_q.single().ok().map_or(
        (Vec2::ZERO, Vec2::new(2400.0, 1500.0), 1.0),
        |(tf, proj)| {
            let (size, scale) = match proj {
                Projection::Orthographic(ortho)
                    if ortho.area.width() > 1.0 && ortho.area.height() > 1.0 =>
                {
                    (ortho.area.size(), ortho.scale)
                }
                _ => (Vec2::new(2400.0, 1500.0), 1.0),
            };
            (tf.translation.truncate(), size, scale)
        },
    );

    if let Ok((mut tf, mut vis)) = backdrop_q.single_mut() {
        if *vis != desired_shader_vis {
            *vis = desired_shader_vis;
        }
        tf.translation.x = cam_pos.x;
        tf.translation.y = cam_pos.y;
        tf.translation.z = -28.0;
        let scaled = cam_size * 1.15;
        tf.scale = Vec3::new(scaled.x, scaled.y, 1.0);
    }

    if shader_on {
        let (sector_id, primary, secondary, accent) =
            sector_nebula_palette(res.active_sector.current);
        let detail_level = if quality == BackdropQuality::Full {
            1.0
        } else {
            0.0
        };
        let next_uniforms = NebulaUniforms {
            time_and_mode: Vec4::new(*sim_time, sector_id, detail_level, cam_scale),
            camera_and_sector: Vec4::new(cam_pos.x, cam_pos.y, res.config.width, res.config.height),
            color_primary: primary,
            color_secondary: secondary,
            color_accent: accent,
        };
        let needs_update = materials
            .get(&res.handle.0)
            .is_none_or(|m| m.uniforms != next_uniforms);
        if needs_update && let Some(mut mat) = materials.get_mut(&res.handle.0) {
            mat.uniforms = next_uniforms;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nebula_uniforms_are_16_byte_aligned_and_shader_exists() {
        assert_eq!(std::mem::size_of::<NebulaUniforms>() % 16, 0);
        let wgsl = include_str!("nebula_backdrop.wgsl");
        assert!(!wgsl.is_empty());
        assert!(wgsl.contains("@fragment"));
    }

    #[test]
    fn sector_palette_covers_all_four_sectors_distinctly() {
        let sectors = [
            SectorId::FrontierBay,
            SectorId::AmberBelt,
            SectorId::CrimsonRift,
            SectorId::DefenseGate,
        ];
        for (idx, sector) in sectors.iter().enumerate() {
            let (id, primary, secondary, accent) = sector_nebula_palette(*sector);
            assert!((id - idx as f32).abs() < 1e-5);
            assert!(primary.length() > 0.0);
            assert!(secondary.length() > 0.0);
            assert!(accent.length() > 0.0);
        }
    }
}
