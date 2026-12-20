//! Animated plasma reactor core and swirling jump-gate portal `Material2d` shader.

use bevy::asset::{AssetPath, embedded_asset, embedded_path};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dPlugin};
use domain::settings::BackdropQuality;

use crate::settings::AppSettings;

/// 16-byte-aligned uniforms for `plasma_core.wgsl`.
#[derive(ShaderType, Debug, Clone, Copy, PartialEq)]
pub struct PlasmaCoreUniforms {
    /// `x = elapsed_secs`, `y = swirl_speed`, `z = mode (0 = reactor orb, 1 = portal vortex)`, `w = hdr_intensity`.
    pub params: Vec4,
    pub core_color: Vec4,
    pub rim_color: Vec4,
}

/// Custom embedded WGSL material for animated reactor cores and jump-gate vortices.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct PlasmaCoreMaterial {
    #[uniform(0)]
    pub uniforms: PlasmaCoreUniforms,
}

impl Material2d for PlasmaCoreMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("plasma_core.wgsl")).with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

/// Marker on animated plasma reactor core and jump-gate portal child quads.
#[derive(Component)]
pub struct PlasmaCoreVisual;

/// Pre-allocated shared unit quad and 6 [`PlasmaCoreMaterial`] handles created once at `Startup`.
#[derive(Resource)]
pub struct PlasmaCoreAssets {
    pub unit_quad_mesh: Handle<Mesh>,
    pub gate_portal_mat: Handle<PlasmaCoreMaterial>,
    pub defense_gate_portal_mat: Handle<PlasmaCoreMaterial>,
    pub warp_core_mat: Handle<PlasmaCoreMaterial>,
    pub stronghold_amber_mat: Handle<PlasmaCoreMaterial>,
    pub stronghold_crimson_mat: Handle<PlasmaCoreMaterial>,
    pub boss_core_mat: Handle<PlasmaCoreMaterial>,
}

impl PlasmaCoreAssets {
    fn all_handles(&self) -> [&Handle<PlasmaCoreMaterial>; 6] {
        [
            &self.gate_portal_mat,
            &self.defense_gate_portal_mat,
            &self.warp_core_mat,
            &self.stronghold_amber_mat,
            &self.stronghold_crimson_mat,
            &self.boss_core_mat,
        ]
    }
}

pub(super) fn register_plasma_core_shader(app: &mut App) {
    embedded_asset!(app, "plasma_core.wgsl");
    app.add_plugins(Material2dPlugin::<PlasmaCoreMaterial>::default());
}

pub fn init_plasma_core_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<PlasmaCoreMaterial>>,
) {
    let make = |swirl_speed: f32, mode: f32, hdr_intensity: f32, core: [f32; 3], rim: [f32; 3]| {
        PlasmaCoreMaterial {
            uniforms: PlasmaCoreUniforms {
                params: Vec4::new(0.0, swirl_speed, mode, hdr_intensity),
                core_color: Vec4::new(core[0], core[1], core[2], 1.0),
                rim_color: Vec4::new(rim[0], rim[1], rim[2], 1.0),
            },
        }
    };

    commands.insert_resource(PlasmaCoreAssets {
        unit_quad_mesh: meshes.add(Rectangle::new(1.0, 1.0)),
        gate_portal_mat: materials.add(make(1.0, 1.0, 1.8, [0.35, 2.2, 3.2], [1.9, 0.45, 3.0])),
        defense_gate_portal_mat: materials.add(make(
            1.15,
            1.0,
            1.9,
            [3.0, 2.1, 0.45],
            [0.55, 0.40, 2.2],
        )),
        warp_core_mat: materials.add(make(1.1, 0.0, 1.9, [0.55, 2.8, 3.6], [3.0, 2.1, 0.45])),
        stronghold_amber_mat: materials.add(make(
            1.2,
            0.0,
            1.9,
            [3.4, 1.45, 0.30],
            [3.2, 0.38, 0.25],
        )),
        stronghold_crimson_mat: materials.add(make(
            1.3,
            0.0,
            2.0,
            [3.4, 0.45, 1.25],
            [2.4, 0.18, 1.85],
        )),
        boss_core_mat: materials.add(make(1.45, 0.0, 2.1, [2.2, 3.0, 3.6], [3.2, 0.55, 1.4])),
    });
}

/// Attaches a [`PlasmaCoreVisual`] child quad initialized to match `BackdropQuality`.
pub(crate) fn spawn_plasma_core_child(
    parent: &mut ChildSpawnerCommands,
    assets: &PlasmaCoreAssets,
    mat: Handle<PlasmaCoreMaterial>,
    size: f32,
    z: f32,
    quality: BackdropQuality,
) {
    let vis = if quality == BackdropQuality::Off {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    parent.spawn((
        PlasmaCoreVisual,
        Mesh2d(assets.unit_quad_mesh.clone()),
        MeshMaterial2d(mat),
        Transform::from_xyz(0.0, 0.0, z).with_scale(Vec3::new(size, size, 1.0)),
        vis,
    ));
}

/// Advances animation time on all 6 shared plasma materials once per frame (O(1)).
pub fn tick_plasma_core_time_system(
    time: Res<Time>,
    settings: Res<AppSettings>,
    assets: Res<PlasmaCoreAssets>,
    mut materials: ResMut<Assets<PlasmaCoreMaterial>>,
) {
    if settings.graphics.backdrop_quality == BackdropQuality::Off {
        return;
    }
    let dt = time.delta_secs();
    for handle in assets.all_handles() {
        if let Some(mut mat) = materials.get_mut(handle) {
            mat.uniforms.params.x += dt;
        }
    }
}

/// Syncs [`PlasmaCoreVisual`] visibility live even while paused when `BackdropQuality` changes.
pub fn sync_plasma_core_visibility_system(
    settings: Res<AppSettings>,
    mut q: Query<&mut Visibility, With<PlasmaCoreVisual>>,
) {
    let desired = if settings.graphics.backdrop_quality == BackdropQuality::Off {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut vis in &mut q {
        if *vis != desired {
            *vis = desired;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plasma_core_uniforms_are_16_byte_aligned_and_shader_exists() {
        assert_eq!(std::mem::size_of::<PlasmaCoreUniforms>() % 16, 0);
        let wgsl = include_str!("plasma_core.wgsl");
        assert!(!wgsl.is_empty());
        assert!(wgsl.contains("@fragment"));
    }
}
