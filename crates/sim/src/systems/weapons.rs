//! Player primary weapons (Pulse, Flak, Railgun, Mortar) and secondary abilities (Rockets, EMP).

use bevy::prelude::*;
use domain::combat::{
    calculate_ammo_consumption, calculate_projectile_endpoint, calculate_total_damage, can_shoot,
    is_destroyed, line_segment_intersects_circle,
};
use domain::config::{alien_hit_radius, laser_ammo_stats};
use domain::models::{LaserAmmoType, Position, WeaponArchetype};
use domain::movement::clamp_to_world_bounds;
use domain::projectile::{EmpTarget, calculate_emp_effects, calculate_spread_angle};

use crate::components::{
    AbilityCooldowns, AimState, Alien, FireCooldown, Health, HomingRocket, LaserProjectile, Player,
    Position2D, Shield, StatusEffects,
};
use crate::messages::{
    AlienHitMessage, ChainLightningMessage, EmpBurstMessage, PlayerShotMessage,
    RailgunFiredMessage, ShieldDrainMessage,
};
use crate::resources::{AmmoStock, PlayerInput, PlayerLoadout, WorldConfig};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::combat::apply_player_hit_to_alien;

const FLAK_BOLT_COUNT: usize = 5;
const FLAK_SPREAD_DEG: f32 = 25.0;
const FLAK_RANGE_MULT: f32 = 0.65;
const FLAK_DAMAGE_MULT: f32 = 0.45;

const RAILGUN_EXTRA_RANGE: f32 = 80.0;
const RAILGUN_DAMAGE_MULT: f32 = 1.5;
const RAILGUN_RECOIL_PX: f32 = 12.0;

const MORTAR_SPEED_MULT: f32 = 0.75;
const MORTAR_SPLASH_RADIUS: f32 = 120.0;

/// Handles all 4 primary weapon archetypes (`Pulse`, `Flak`, `Railgun`, `Mortar`),
/// plus Homing Rocket Salvo (`4.0s` cooldown) and EMP Shockwave (`8.0s` cooldown).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn player_weapons_and_abilities_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    loadout: Res<PlayerLoadout>,
    mut input: ResMut<PlayerInput>,
    mut ammo: ResMut<AmmoStock>,
    mut shot_messages: MessageWriter<PlayerShotMessage>,
    mut railgun_messages: MessageWriter<RailgunFiredMessage>,
    mut emp_messages: MessageWriter<EmpBurstMessage>,
    mut alien_hit_messages: MessageWriter<AlienHitMessage>,
    mut chain_messages: MessageWriter<ChainLightningMessage>,
    mut drain_messages: MessageWriter<ShieldDrainMessage>,
    mut player_q: Query<
        (
            &mut Position2D,
            &AimState,
            &mut FireCooldown,
            &mut AbilityCooldowns,
            &mut Shield,
        ),
        With<Player>,
    >,
    mut alien_q: Query<
        (
            Entity,
            &Alien,
            &Position2D,
            &mut Health,
            &mut Shield,
            &mut StatusEffects,
        ),
        (
            Without<LaserProjectile>,
            Without<HomingRocket>,
            Without<Player>,
        ),
    >,
) {
    let Ok((mut player_pos, aim, mut cooldown, mut abilities, mut player_shield)) =
        player_q.single_mut()
    else {
        return;
    };

    let dt = time.delta_secs();
    cooldown.0 = (cooldown.0 - dt).max(0.0);
    abilities.rocket_remaining = (abilities.rocket_remaining - dt).max(0.0);
    abilities.emp_remaining = (abilities.emp_remaining - dt).max(0.0);

    // --- 1. Primary Weapon Fire (Pulse / Flak / Railgun / Mortar) ---
    if input.fire_primary && cooldown.0 <= 0.0 {
        let selected = input.selected_ammo;
        let cost = calculate_ammo_consumption(loadout.stats.ammo_consumption as usize);
        if can_shoot(ammo.quantity(selected), cost) && ammo.consume(selected, cost) {
            let stats = laser_ammo_stats(selected);
            let base_dmg = calculate_total_damage(
                config.base_player_damage,
                stats.damage_multiplier,
                loadout.stats.total_damage_bonus,
            ) * loadout.weapon_damage_mult();
            let archetype = input
                .weapon_archetype_override
                .unwrap_or(loadout.stats.dominant_weapon_archetype);

            let origin = player_pos.0 + Vec2::new(aim.angle.cos(), aim.angle.sin()) * 24.0;

            match archetype {
                WeaponArchetype::Pulse => {
                    commands.spawn((
                        LaserProjectile {
                            owner_is_player: true,
                            ammo_type: selected,
                            angle: aim.angle,
                            speed: config.laser_speed,
                            traveled: 0.0,
                            max_range: config.shooting_range,
                            damage: base_dmg,
                            is_mortar: false,
                            splash_radius: 0.0,
                        },
                        Position2D(origin),
                        Transform::from_xyz(origin.x, origin.y, 8.0)
                            .with_rotation(Quat::from_rotation_z(aim.angle)),
                    ));
                }
                WeaponArchetype::Flak => {
                    let spread_rad = FLAK_SPREAD_DEG.to_radians();
                    for i in 0..FLAK_BOLT_COUNT {
                        let angle =
                            calculate_spread_angle(aim.angle, i, FLAK_BOLT_COUNT, spread_rad);
                        commands.spawn((
                            LaserProjectile {
                                owner_is_player: true,
                                ammo_type: selected,
                                angle,
                                speed: config.laser_speed,
                                traveled: 0.0,
                                max_range: config.shooting_range * FLAK_RANGE_MULT,
                                damage: base_dmg * FLAK_DAMAGE_MULT,
                                is_mortar: false,
                                splash_radius: 0.0,
                            },
                            Position2D(origin),
                            Transform::from_xyz(origin.x, origin.y, 8.0)
                                .with_rotation(Quat::from_rotation_z(angle)),
                        ));
                    }
                }
                WeaponArchetype::Railgun => {
                    let beam_range = config.shooting_range + RAILGUN_EXTRA_RANGE;
                    let beam_end_domain = calculate_projectile_endpoint(
                        from_bevy_vec2(origin),
                        aim.angle,
                        beam_range,
                    );
                    let beam_end = to_bevy_vec2(beam_end_domain);
                    let rail_dmg = base_dmg * RAILGUN_DAMAGE_MULT;

                    // Collect every alien intersecting the piercing line segment
                    let hit_entities: Vec<Entity> = alien_q
                        .iter()
                        .filter(|(_, alien, apos, hp, _, _)| {
                            !is_destroyed(hp.current)
                                && line_segment_intersects_circle(
                                    from_bevy_vec2(origin),
                                    beam_end_domain,
                                    from_bevy_vec2(apos.0),
                                    alien_hit_radius(alien.alien_type),
                                )
                        })
                        .map(|(e, ..)| e)
                        .collect();

                    for alien_entity in hit_entities {
                        apply_player_hit_to_alien(
                            alien_entity,
                            rail_dmg,
                            selected,
                            player_pos.0,
                            &mut player_shield,
                            &mut alien_q,
                            &mut alien_hit_messages,
                            &mut chain_messages,
                            &mut drain_messages,
                        );
                    }

                    // Apply 12px backward recoil, clamped to world bounds
                    let recoil_pos = clamp_to_world_bounds(
                        Position::new(
                            player_pos.0.x - aim.angle.cos() * RAILGUN_RECOIL_PX,
                            player_pos.0.y - aim.angle.sin() * RAILGUN_RECOIL_PX,
                        ),
                        config.world_bounds(),
                    );
                    player_pos.0 = to_bevy_vec2(recoil_pos);

                    railgun_messages.write(RailgunFiredMessage {
                        start: origin,
                        end: beam_end,
                    });
                }
                WeaponArchetype::Mortar => {
                    commands.spawn((
                        LaserProjectile {
                            owner_is_player: true,
                            ammo_type: selected,
                            angle: aim.angle,
                            speed: config.laser_speed * MORTAR_SPEED_MULT,
                            traveled: 0.0,
                            max_range: config.shooting_range,
                            damage: base_dmg,
                            is_mortar: true,
                            splash_radius: MORTAR_SPLASH_RADIUS,
                        },
                        Position2D(origin),
                        Transform::from_xyz(origin.x, origin.y, 8.0)
                            .with_rotation(Quat::from_rotation_z(aim.angle)),
                    ));
                }
            }

            cooldown.0 = config.player_shoot_delay_secs;
            shot_messages.write(PlayerShotMessage {
                origin,
                angle: aim.angle,
                ammo_type: selected,
            });
        }
    }

    // --- 2. Homing Rocket Salvo (3 rockets default, 5 on AegisTitan) ---
    if input.launch_rockets_pressed {
        input.launch_rockets_pressed = false;
        if abilities.rocket_remaining <= 0.0 {
            let salvo_cap = loadout.rocket_salvo_count();
            let count = ammo.consume_rockets_up_to(salvo_cap) as usize;
            if count > 0 {
                let spread_rad = if count > 3 {
                    52_f32.to_radians()
                } else {
                    36_f32.to_radians()
                };
                for i in 0..count {
                    let angle = calculate_spread_angle(aim.angle, i, count, spread_rad);
                    let spawn_pos = player_pos.0 + Vec2::new(angle.cos(), angle.sin()) * 22.0;
                    commands.spawn((
                        HomingRocket {
                            angle,
                            speed: config.rocket_speed,
                            turn_rate: config.rocket_turn_rate,
                            damage: config.rocket_damage,
                            remaining_lifetime: config.rocket_lifetime_secs,
                            impact_radius: config.rocket_impact_radius,
                        },
                        Position2D(spawn_pos),
                        Transform::from_xyz(spawn_pos.x, spawn_pos.y, 9.0)
                            .with_rotation(Quat::from_rotation_z(angle)),
                    ));
                }
                abilities.rocket_remaining =
                    config.rocket_cooldown_secs * loadout.rocket_cooldown_mult();
            }
        }
    }

    // --- 3. EMP Shockwave (8.0s cooldown, 450px radius, 35% shield strip) ---
    if input.emp_pressed {
        input.emp_pressed = false;
        if abilities.emp_remaining <= 0.0 {
            let targets: Vec<EmpTarget> = alien_q
                .iter()
                .filter(|(_, _, _, hp, _, _)| !is_destroyed(hp.current))
                .map(|(_, a, p, _, sh, _)| EmpTarget {
                    id: a.id,
                    position: from_bevy_vec2(p.0),
                    shield: sh.current,
                })
                .collect();

            let effects = calculate_emp_effects(
                from_bevy_vec2(player_pos.0),
                config.emp_radius,
                config.emp_strip_ratio,
                &targets,
            );

            for effect in effects {
                for (entity, alien, pos, _, mut shield, _) in &mut alien_q {
                    if alien.id == effect.id {
                        shield.current = effect.remaining_shield;
                        if effect.shield_stripped > 0.0 {
                            alien_hit_messages.write(AlienHitMessage {
                                alien_entity: entity,
                                alien_id: alien.id,
                                position: pos.0,
                                damage: effect.shield_stripped,
                                shield_damage: effect.shield_stripped,
                                hp_damage: 0.0,
                                ammo_type: LaserAmmoType::Arc,
                            });
                        }
                        break;
                    }
                }
            }

            abilities.emp_remaining = config.emp_cooldown_secs;
            emp_messages.write(EmpBurstMessage {
                pos: player_pos.0,
                radius: config.emp_radius,
            });
        }
    }
}
