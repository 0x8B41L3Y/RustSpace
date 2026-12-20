//! Shared opaque vertex-color hull tint shader (`HullTintMaterial`) keeping dark armored hulls
//! in Bevy's opaque 2D pass while rendering legible hit-flashes and elemental/boss status tints.

use bevy::asset::{AssetPath, embedded_asset, embedded_path};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dPlugin};

/// 16-byte-aligned uniforms for `hull_tint.wgsl`.
#[derive(ShaderType, Debug, Clone, Copy, PartialEq)]
pub struct HullTintUniforms {
    /// Linear HDR target tint color.
    pub tint_color: Vec4,
    /// `x = mix_strength (0..1)`, `y = additive_lift`, `zw = reserved`.
    pub params: Vec4,
}

/// Custom embedded WGSL opaque vertex-color material supporting uniform white hit-flashes
/// and vivid status tints over dark linear armor plates (`0.06..0.22`).
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct HullTintMaterial {
    #[uniform(0)]
    pub uniforms: HullTintUniforms,
}

impl Material2d for HullTintMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("hull_tint.wgsl")).with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Opaque
    }
}

/// Pre-allocated shared opaque [`HullTintMaterial`] handles created once at `Startup`.
#[derive(Resource)]
pub struct HullTintAssets {
    pub normal_mat: Handle<HullTintMaterial>,
    pub hit_flash_mat: Handle<HullTintMaterial>,
    pub chilled_mat: Handle<HullTintMaterial>,
    pub corroded_mat: Handle<HullTintMaterial>,
    pub invulnerable_mat: Handle<HullTintMaterial>,
    pub overdrive_mat: Handle<HullTintMaterial>,
}

fn make_hull_tint(rgb: [f32; 3], mix_strength: f32, lift: f32) -> HullTintMaterial {
    HullTintMaterial {
        uniforms: HullTintUniforms {
            tint_color: Vec4::new(rgb[0], rgb[1], rgb[2], 1.0),
            params: Vec4::new(mix_strength, lift, 0.0, 0.0),
        },
    }
}

pub(super) fn register_hull_tint_shader(app: &mut App) {
    embedded_asset!(app, "hull_tint.wgsl");
    app.add_plugins(Material2dPlugin::<HullTintMaterial>::default());
}

pub fn init_hull_tint_assets(
    mut commands: Commands,
    mut materials: ResMut<Assets<HullTintMaterial>>,
) {
    commands.insert_resource(HullTintAssets {
        normal_mat: materials.add(make_hull_tint([0.0, 0.0, 0.0], 0.0, 0.0)),
        hit_flash_mat: materials.add(make_hull_tint([2.7, 2.85, 3.1], 0.86, 0.25)),
        chilled_mat: materials.add(make_hull_tint([0.30, 1.55, 2.50], 0.54, 0.10)),
        corroded_mat: materials.add(make_hull_tint([0.35, 1.95, 0.28], 0.58, 0.12)),
        invulnerable_mat: materials.add(make_hull_tint([2.40, 1.95, 0.45], 0.62, 0.16)),
        overdrive_mat: materials.add(make_hull_tint([2.80, 0.32, 1.15], 0.58, 0.14)),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hull_tint_uniforms_are_16_byte_aligned_and_opaque() {
        assert_eq!(std::mem::size_of::<HullTintUniforms>() % 16, 0);
        let mat = make_hull_tint([2.7, 2.85, 3.1], 0.86, 0.25);
        assert_eq!(mat.alpha_mode(), AlphaMode2d::Opaque);
        let wgsl = include_str!("hull_tint.wgsl");
        assert!(wgsl.contains("@fragment"));
        assert!(wgsl.contains("@location(4) color: vec4<f32>"));
    }
}
