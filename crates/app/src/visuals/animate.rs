use bevy::prelude::*;
use domain::loot::LootKind;
use domain::models::AlienType;
use domain::status_effects::StatusEffectKind;
use sim::{
    AimState, Alien, JumpGate, LootPickup, Player, PlayerInput, Position2D, ProximityMine,
    StatusEffects,
};

use crate::vfx::{HitFlash, ParticleVfx};

use super::assets::VectorAssets;

const FIXED_TRAIL_INTERVAL_SECS: f32 = 1.0 / 60.0;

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

/// Syncs flagship heading and spawns thruster exhaust particles at a fixed 60 Hz cadence.
pub fn sync_player_orientation_and_thrusters(
    mut commands: Commands,
    time: Res<Time>,
    input: Res<PlayerInput>,
    mut exhaust_timer: Local<f32>,
    mut player_q: Query<(&Position2D, &AimState, &mut Transform), With<Player>>,
) {
    let Ok((pos, aim, mut transform)) = player_q.single_mut() else {
        return;
    };
    transform.rotation = Quat::from_rotation_z(aim.angle);

    if input.move_axis.length_squared() > 0.01 {
        *exhaust_timer += time.delta_secs();
        if *exhaust_timer >= FIXED_TRAIL_INTERVAL_SECS {
            *exhaust_timer =
                (*exhaust_timer - FIXED_TRAIL_INTERVAL_SECS).min(FIXED_TRAIL_INTERVAL_SECS);
            let back = Vec2::new(-aim.angle.cos(), -aim.angle.sin());
            let spawn = pos.0 + back * 18.0;
            commands.spawn((
                Sprite::from_color(Color::srgb(0.4, 2.2, 3.2), Vec2::splat(4.5)),
                Transform::from_xyz(spawn.x, spawn.y, 7.0),
                ParticleVfx {
                    velocity: back * 90.0,
                    elapsed: 0.0,
                    duration: 0.16,
                    base_color: Color::srgb(0.4, 2.2, 3.2),
                },
            ));
        }
    } else {
        *exhaust_timer = 0.0;
    }
}

/// Swaps shared `MeshMaterial2d<ColorMaterial>` handles on aliens for hit-flash and status effects.
#[allow(clippy::type_complexity)]
pub fn update_alien_materials_and_hit_flash(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<VectorAssets>,
    mut alien_q: Query<(
        Entity,
        &Alien,
        &mut MeshMaterial2d<ColorMaterial>,
        &StatusEffects,
        Option<&mut HitFlash>,
    )>,
) {
    let dt = time.delta_secs();
    for (entity, alien, mut mat_handle, status, hit_flash) in &mut alien_q {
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
            assets.hit_flash_mat.clone()
        } else if status
            .active
            .iter()
            .any(|e| e.kind == StatusEffectKind::Chill && e.remaining_ms > 0.0)
        {
            assets.chilled_mat.clone()
        } else if status
            .active
            .iter()
            .any(|e| e.kind == StatusEffectKind::Corrode && e.remaining_ms > 0.0)
        {
            assets.corroded_mat.clone()
        } else {
            assets.alien_base_mat(alien.alien_type)
        };

        if mat_handle.0 != desired {
            mat_handle.0 = desired;
        }
    }
}
