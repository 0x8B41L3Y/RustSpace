use bevy::prelude::*;
use domain::loot::LootKind;
use domain::models::AlienType;
use domain::status_effects::StatusEffectKind;
use sim::{AimState, Alien, JumpGate, LootPickup, Player, ProximityMine, StatusEffects};

use crate::shaders::{HullTintAssets, HullTintMaterial};
use crate::vfx::HitFlash;

use super::assets::VectorAssets;

/// Spins mines/weavers, swaps mine material handle when armed, and pulses the single shared armed material.
pub fn animate_mines_and_weavers(
    time: Res<Time>,
    assets: Res<VectorAssets>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut mine_q: Query<(
        &ProximityMine,
        &mut MeshMaterial2d<ColorMaterial>,
        &mut Transform,
    )>,
    mut weaver_q: Query<(&Alien, &mut Transform), Without<ProximityMine>>,
) {
    let elapsed = time.elapsed_secs();
    let dt = time.delta_secs();

    // Pulse the single shared armed-mine ColorMaterial once per frame for full 2D batching
    if let Some(mut armed_mat) = materials.get_mut(&assets.mine_armed_mat) {
        let flash = 0.5 + 0.5 * (elapsed * 14.0).sin();
        armed_mat.color = Color::srgb(1.6 + 2.2 * flash, 0.12 + 0.25 * flash, 0.16 + 0.2 * flash);
    }

    for (mine, mut mat_handle, mut transform) in &mut mine_q {
        transform.rotate_z(1.4 * dt);
        let desired = if mine.arm_timer <= 0.0 {
            &assets.mine_armed_mat
        } else {
            &assets.mine_unarmed_mat
        };
        if mat_handle.0 != *desired {
            mat_handle.0 = desired.clone();
        }
    }

    for (alien, mut transform) in &mut weaver_q {
        if alien.alien_type == AlienType::AegisWeaver {
            transform.rotation = Quat::from_rotation_z(elapsed * 1.8);
        }
    }
}

pub fn animate_gates_and_loot_visuals(
    time: Res<Time>,
    mut loot_q: Query<(&LootPickup, &mut Transform), Without<JumpGate>>,
    mut gate_q: Query<&mut Transform, With<JumpGate>>,
) {
    let dt = time.delta_secs();
    let elapsed = time.elapsed_secs();

    for (pickup, mut transform) in &mut loot_q {
        let spin_speed = match pickup.kind {
            LootKind::BonusBox => 1.8,
            LootKind::CargoDrop => 2.6,
        };
        transform.rotate_z(spin_speed * dt);
        let pulse = 1.0 + 0.10 * (elapsed * 4.0).sin();
        transform.scale = Vec3::splat(pulse);
    }

    for mut transform in &mut gate_q {
        transform.rotate_z(0.55 * dt);
    }
}

/// Syncs flagship heading (trails and thruster flames are driven by `ribbons.rs` and `articulated.rs`).
pub fn sync_player_orientation_and_thrusters(
    mut player_q: Query<(&AimState, &mut Transform), With<Player>>,
) {
    let Ok((aim, mut transform)) = player_q.single_mut() else {
        return;
    };
    transform.rotation = Quat::from_rotation_z(aim.angle);
}

/// Swaps shared opaque `MeshMaterial2d<HullTintMaterial>` handles on aliens for hit-flash and status effects.
#[allow(clippy::type_complexity)]
pub fn update_alien_materials_and_hit_flash(
    mut commands: Commands,
    time: Res<Time>,
    hull_tint: Res<HullTintAssets>,
    mut alien_q: Query<
        (
            Entity,
            &mut MeshMaterial2d<HullTintMaterial>,
            &StatusEffects,
            Option<&mut HitFlash>,
        ),
        With<Alien>,
    >,
) {
    let dt = time.delta_secs();
    for (entity, mut mat_handle, status, hit_flash) in &mut alien_q {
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
            &hull_tint.hit_flash_mat
        } else if status
            .active
            .iter()
            .any(|e| e.kind == StatusEffectKind::Chill && e.remaining_ms > 0.0)
        {
            &hull_tint.chilled_mat
        } else if status
            .active
            .iter()
            .any(|e| e.kind == StatusEffectKind::Corrode && e.remaining_ms > 0.0)
        {
            &hull_tint.corroded_mat
        } else {
            &hull_tint.normal_mat
        };

        if mat_handle.0 != *desired {
            mat_handle.0 = desired.clone();
        }
    }
}
