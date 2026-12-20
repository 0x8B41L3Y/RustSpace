//! Embedded WGSL `Material2d` shaders for procedural sector backdrops, plasma reactor cores,
//! translucent Fresnel hex shields, and opaque vertex-colored hull tinting.

use bevy::prelude::*;

use crate::AppSet;

mod backdrop_shader;
mod hex_shield;
mod hull_tint;
mod plasma_core;

pub(crate) use hex_shield::{HexShieldAssets, HexShieldMaterial};
pub use hull_tint::{HullTintAssets, HullTintMaterial};
pub use plasma_core::PlasmaCoreAssets;
pub(crate) use plasma_core::spawn_plasma_core_child;

/// Registers embedded WGSL `Material2d` shaders, startup allocations, and live visual sync systems.
pub struct CustomShadersPlugin;

impl Plugin for CustomShadersPlugin {
    fn build(&self, app: &mut App) {
        backdrop_shader::register_backdrop_shader(app);
        plasma_core::register_plasma_core_shader(app);
        hex_shield::register_hex_shield_shader(app);
        hull_tint::register_hull_tint_shader(app);

        app.add_systems(
            Startup,
            (
                backdrop_shader::spawn_shader_backdrop_system,
                plasma_core::init_plasma_core_assets,
                hex_shield::init_hex_shield_assets,
                hull_tint::init_hull_tint_assets,
            ),
        )
        .add_systems(
            Update,
            (
                backdrop_shader::sync_nebula_backdrop_system
                    .after(crate::backdrop::rebuild_backdrop_on_sector_change),
                plasma_core::sync_plasma_core_visibility_system,
                plasma_core::tick_plasma_core_time_system.run_if(sim::systems::sim_is_playing),
                (
                    hex_shield::reclaim_hex_shield_slots_system,
                    hex_shield::attach_hex_shields_system,
                    hex_shield::trigger_hex_shield_flares_system,
                    hex_shield::sync_hex_shields_system,
                )
                    .chain()
                    .after(crate::visuals::update_wing_banking_system),
            )
                .in_set(AppSet::VisualSync),
        );
    }
}
