//! Procedural 2D combat VFX & "juice" systems:
//! - Floating world-space damage and loot pickup numbers (`FloatingTextVfx`)
//! - Directional hull-shatter debris shard bursts (`DebrisShardVfx`)
//! - Glowing directional shield-ripple impact arcs (`ShieldRippleVfx`)
//! - Expanding shockwave rings, laser/lightning beams, thruster/dash particles, and camera shake.

use bevy::prelude::*;
use domain::models::AlienType;

use crate::AppSet;
use crate::camera::CameraShake;

mod animate;
mod boss_vfx;
mod floating_text;
mod light_pools;
mod ribbons;
mod spawners;

use animate::{tick_and_draw_shield_ripples_vfx, tick_and_draw_vfx, tick_debris_shards_vfx};
use boss_vfx::spawn_boss_vfx_system;
use floating_text::{spawn_ore_deposit_vfx_system, tick_floating_text_vfx};
pub use light_pools::LightPoolVfx;
use light_pools::{
    MAX_ACTIVE_LIGHT_POOLS, spawn_impact_light_pool, tick_light_pools_and_muzzle_flashes_vfx,
};
pub(crate) use light_pools::{
    MAX_ACTIVE_MUZZLE_FLASHES, MuzzleFlashVfx, spawn_ambient_light_pool_child,
    sync_ambient_light_pools_system,
};
use ribbons::{
    attach_ribbon_trails_system, init_ribbon_batch_system, update_and_build_ribbon_mesh_system,
};
use spawners::spawn_combat_vfx_from_messages;

const MAX_ACTIVE_PARTICLES: usize = 240;
const MAX_ACTIVE_DEBRIS_SHARDS: usize = 180;
const MAX_ACTIVE_FLOATING_TEXT: usize = 64;

/// Cached procedural meshes for combat VFX (100% procedural geometry, zero external assets).
#[derive(Resource)]
struct VfxAssets {
    shard_diamond_mesh: Handle<Mesh>,
    shard_triangle_mesh: Handle<Mesh>,
}

/// Deterministic fast PRNG for VFX scatter, shard angles, and spin speeds.
#[derive(Resource)]
struct VfxRng(u32);

impl Default for VfxRng {
    fn default() -> Self {
        Self(0x5A17_BEEF)
    }
}

impl VfxRng {
    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    /// Returns a deterministic float in `[0.0, 1.0)`.
    fn next_unit(&mut self) -> f32 {
        (self.next_u32() as f32) / (u32::MAX as f32)
    }

    /// Returns a deterministic float in `[min, max]`.
    fn range(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.next_unit()
    }
}

/// Brief white HDR flash on aliens when struck.
#[derive(Component)]
pub struct HitFlash(pub f32);

/// Expanding 2D Gizmos shockwave ring.
#[derive(Component)]
#[require(sim::SectorScoped)]
pub struct ExpandingRingVfx {
    pub origin: Vec2,
    pub max_radius: f32,
    pub elapsed: f32,
    pub duration: f32,
    pub color: Color,
}

/// Fading straight or jagged lightning beam drawn via 2D Gizmos.
#[derive(Component)]
#[require(sim::SectorScoped)]
pub struct BeamVfx {
    pub start: Vec2,
    pub end: Vec2,
    pub elapsed: f32,
    pub duration: f32,
    pub color: Color,
    pub jagged: bool,
}

/// Short-lived glowing sprite particle (thruster exhaust, dash afterimages, rocket embers).
#[derive(Component)]
#[require(sim::SectorScoped)]
pub struct ParticleVfx {
    pub velocity: Vec2,
    pub elapsed: f32,
    pub duration: f32,
    pub base_color: Color,
}

/// World-space floating damage / loot pickup text with ease-out upward drift and alpha fade.
#[derive(Component)]
#[require(sim::SectorScoped)]
pub struct FloatingTextVfx {
    pub start_pos: Vec2,
    pub drift_x: f32,
    pub rise_distance: f32,
    pub elapsed: f32,
    pub duration: f32,
    pub base_color: Color,
}

/// Directional glowing hull-shatter shard with radial velocity, drag, spin, and scale shrink.
#[derive(Component)]
#[require(sim::SectorScoped)]
pub struct DebrisShardVfx {
    pub velocity: Vec2,
    pub spin_speed: f32,
    pub initial_scale: f32,
    pub elapsed: f32,
    pub duration: f32,
}

/// Curved HDR shield-ripple arc drawn via `Gizmos::arc_2d` on shield impacts.
#[derive(Component)]
#[require(sim::SectorScoped)]
pub struct ShieldRippleVfx {
    pub target: Option<Entity>,
    pub origin: Vec2,
    pub center_angle: f32,
    pub arc_angle: f32,
    pub base_radius: f32,
    pub expand_px: f32,
    pub elapsed: f32,
    pub duration: f32,
    pub color: Color,
}

/// Plugin managing all transient combat VFX and pausing them cleanly whenever `SimPaused` is active.
pub struct CombatVfxPlugin;

impl Plugin for CombatVfxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CameraShake>()
            .init_resource::<VfxRng>()
            .add_systems(
                Startup,
                (
                    init_vfx_assets,
                    init_ribbon_batch_system.after(crate::visuals::init_vector_assets),
                ),
            )
            .add_systems(
                Update,
                (
                    spawn_combat_vfx_from_messages,
                    spawn_boss_vfx_system,
                    spawn_ore_deposit_vfx_system,
                    attach_ribbon_trails_system,
                    update_and_build_ribbon_mesh_system,
                    tick_and_draw_vfx.run_if(sim::systems::sim_is_playing),
                    tick_floating_text_vfx.run_if(sim::systems::sim_is_playing),
                    tick_debris_shards_vfx.run_if(sim::systems::sim_is_playing),
                    tick_and_draw_shield_ripples_vfx.run_if(sim::systems::sim_is_playing),
                    tick_light_pools_and_muzzle_flashes_vfx.run_if(sim::systems::sim_is_playing),
                )
                    .chain()
                    .in_set(AppSet::Vfx),
            );
    }
}

/// Returns the canonical HDR neon color for each alien class (used for ships and hull-shatter shards).
#[must_use]
pub const fn alien_class_hdr_color(alien_type: AlienType) -> Color {
    match alien_type {
        AlienType::Swarmer => Color::srgb(2.6, 0.75, 0.25),
        AlienType::Skirmisher => Color::srgb(2.5, 2.0, 0.35),
        AlienType::Sniper => Color::srgb(2.8, 0.25, 0.45),
        AlienType::Juggernaut => Color::srgb(2.2, 0.35, 2.6),
        AlienType::AegisWeaver => Color::srgb(0.25, 2.6, 2.5),
        AlienType::HiveCarrier => Color::srgb(2.3, 0.35, 2.4),
        AlienType::Mite => Color::srgb(3.0, 0.55, 0.20),
        AlienType::Sapper => Color::srgb(2.8, 1.35, 0.25),
    }
}

fn init_vfx_assets(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    commands.insert_resource(VfxAssets {
        shard_diamond_mesh: meshes.add(build_diamond_shard_mesh()),
        shard_triangle_mesh: meshes.add(build_triangle_shard_mesh()),
    });
}

fn build_diamond_shard_mesh() -> Mesh {
    crate::meshes::build_2d_mesh(
        &[
            [9.0, 0.0, 0.0],
            [0.0, 4.0, 0.0],
            [-7.0, 0.0, 0.0],
            [0.0, -4.0, 0.0],
        ],
        &[0, 1, 2, 0, 2, 3],
    )
}

fn build_triangle_shard_mesh() -> Mesh {
    crate::meshes::build_2d_mesh(
        &[[8.5, 0.0, 0.0], [-5.5, 4.5, 0.0], [-4.0, -4.0, 0.0]],
        &[0, 1, 2],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::SectorScoped;

    #[test]
    fn transient_vfx_components_require_sector_scoped() {
        let mut world = World::new();
        let entities = [
            world
                .spawn(ExpandingRingVfx {
                    origin: Vec2::ZERO,
                    max_radius: 10.0,
                    elapsed: 0.0,
                    duration: 0.2,
                    color: Color::WHITE,
                })
                .id(),
            world
                .spawn(BeamVfx {
                    start: Vec2::ZERO,
                    end: Vec2::X,
                    elapsed: 0.0,
                    duration: 0.2,
                    color: Color::WHITE,
                    jagged: false,
                })
                .id(),
            world
                .spawn(ParticleVfx {
                    velocity: Vec2::ZERO,
                    elapsed: 0.0,
                    duration: 0.2,
                    base_color: Color::WHITE,
                })
                .id(),
            world
                .spawn(FloatingTextVfx {
                    start_pos: Vec2::ZERO,
                    drift_x: 0.0,
                    rise_distance: 20.0,
                    elapsed: 0.0,
                    duration: 0.5,
                    base_color: Color::WHITE,
                })
                .id(),
            world
                .spawn(DebrisShardVfx {
                    velocity: Vec2::ZERO,
                    spin_speed: 1.0,
                    initial_scale: 1.0,
                    elapsed: 0.0,
                    duration: 0.5,
                })
                .id(),
            world
                .spawn(ShieldRippleVfx {
                    target: None,
                    origin: Vec2::ZERO,
                    center_angle: 0.0,
                    arc_angle: 1.0,
                    base_radius: 20.0,
                    expand_px: 5.0,
                    elapsed: 0.0,
                    duration: 0.2,
                    color: Color::WHITE,
                })
                .id(),
            world
                .spawn(LightPoolVfx {
                    max_radius: 50.0,
                    elapsed: 0.0,
                    duration: 0.3,
                })
                .id(),
            world
                .spawn(MuzzleFlashVfx {
                    initial_scale: 1.0,
                    elapsed: 0.0,
                    duration: 0.05,
                })
                .id(),
        ];

        for entity in entities {
            assert!(
                world.get::<SectorScoped>(entity).is_some(),
                "transient VFX entity must carry SectorScoped for warp/reset cleanup"
            );
        }
    }
}
