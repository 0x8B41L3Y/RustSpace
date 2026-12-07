//! Projectile stepping, mortar AoE detonation, homing rocket guidance, and collision resolution.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;
use domain::combat::{check_circle_hit, distribute_damage, is_destroyed};
use domain::config::{
    ALIEN_HIT_RADIUS, LASER_HIT_RADIUS, PLAYER_HIT_RADIUS, SHIELD_DAMAGE_RATIO,
    THORNS_RETALIATION_RANGE,
};
use domain::math::distance;
use domain::models::LaserAmmoType;
use domain::projectile::{TargetCandidate, calculate_homing_step, find_nearest_target_in_cone};

use crate::components::{
    Alien, DashState, Health, HomingRocket, LaserProjectile, LastHitTime, Player, Position2D,
    Shield, StatusEffects,
};
use crate::messages::{
    AlienHitMessage, ChainLightningMessage, MortarExplodedMessage, PlayerHitMessage,
    RocketExplodedMessage, ShieldDrainMessage, ThornsArcMessage,
};
use crate::resources::{PlayerLoadout, WorldConfig};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::combat::apply_player_hit_to_alien;

const MORTAR_SPLASH_DAMAGE_MULT: f32 = 0.5;

/// Steps all laser/mortar projectiles and resolves direct, splash, elemental, and player hits.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn step_projectiles_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    loadout: Res<PlayerLoadout>,
    mut alien_hit_messages: MessageWriter<AlienHitMessage>,
    mut player_hit_messages: MessageWriter<PlayerHitMessage>,
    mut mortar_messages: MessageWriter<MortarExplodedMessage>,
    mut chain_messages: MessageWriter<ChainLightningMessage>,
    mut drain_messages: MessageWriter<ShieldDrainMessage>,
    mut thorns_messages: MessageWriter<ThornsArcMessage>,
    mut proj_q: Query<(Entity, &mut Position2D, &mut LaserProjectile)>,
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
    mut player_q: Query<
        (
            &Position2D,
            &DashState,
            &mut Health,
            &mut Shield,
            &mut LastHitTime,
        ),
        (
            With<Player>,
            Without<LaserProjectile>,
            Without<HomingRocket>,
        ),
    >,
) {
    let dt = time.delta_secs();
    let now_secs = time.elapsed_secs_f64();
    let bounds = config.world_bounds();
    let safe_zone = config.safe_zone_rect();

    for (proj_entity, mut proj_pos, mut proj) in &mut proj_q {
        let step = proj.speed * dt;
        let dir = Vec2::new(proj.angle.cos(), proj.angle.sin());
        proj_pos.0 += dir * step;
        proj.traveled += step;

        let mut hit_alien: Option<Entity> = None;
        let mut hit_player = false;

        if proj.owner_is_player {
            for (alien_entity, _, alien_pos, health, _, _) in &alien_q {
                if is_destroyed(health.current) {
                    continue;
                }
                if check_circle_hit(
                    from_bevy_vec2(proj_pos.0),
                    LASER_HIT_RADIUS,
                    from_bevy_vec2(alien_pos.0),
                    ALIEN_HIT_RADIUS,
                ) {
                    hit_alien = Some(alien_entity);
                    break;
                }
            }

            let expired = proj.traveled >= proj.max_range;
            if let Some(target_entity) = hit_alien
                && let Ok((p_pos, _, _, mut p_shield, _)) = player_q.single_mut()
            {
                apply_player_hit_to_alien(
                    target_entity,
                    proj.damage,
                    proj.ammo_type,
                    p_pos.0,
                    &mut p_shield,
                    &mut alien_q,
                    &mut alien_hit_messages,
                    &mut chain_messages,
                    &mut drain_messages,
                );
            }

            if proj.is_mortar && (hit_alien.is_some() || expired) {
                let det_pos = proj_pos.0;
                let splash_dmg = proj.damage * MORTAR_SPLASH_DAMAGE_MULT;
                let splash_targets: Vec<Entity> = alien_q
                    .iter()
                    .filter(|(e, _, apos, hp, _, _)| {
                        Some(*e) != hit_alien
                            && !is_destroyed(hp.current)
                            && distance(from_bevy_vec2(det_pos), from_bevy_vec2(apos.0))
                                <= proj.splash_radius
                    })
                    .map(|(e, ..)| e)
                    .collect();

                if let Ok((p_pos, _, _, mut p_shield, _)) = player_q.single_mut() {
                    for splash_entity in splash_targets {
                        apply_player_hit_to_alien(
                            splash_entity,
                            splash_dmg,
                            proj.ammo_type,
                            p_pos.0,
                            &mut p_shield,
                            &mut alien_q,
                            &mut alien_hit_messages,
                            &mut chain_messages,
                            &mut drain_messages,
                        );
                    }
                }
                mortar_messages.write(MortarExplodedMessage {
                    pos: det_pos,
                    radius: proj.splash_radius,
                });
            }
        } else if let Ok((player_pos, dash, mut health, mut shield, mut last_hit)) =
            player_q.single_mut()
            && check_circle_hit(
                from_bevy_vec2(proj_pos.0),
                LASER_HIT_RADIUS,
                from_bevy_vec2(player_pos.0),
                PLAYER_HIT_RADIUS,
            )
        {
            let in_safe_zone = safe_zone.contains(from_bevy_vec2(player_pos.0));
            if !dash.is_dashing() && !in_safe_zone {
                let had_shield = shield.current > 0.0;
                let dmg = distribute_damage(
                    proj.damage,
                    shield.current,
                    health.current,
                    SHIELD_DAMAGE_RATIO,
                );
                shield.current = dmg.remaining_shield;
                health.current = dmg.remaining_hp;
                last_hit.0 = now_secs;

                player_hit_messages.write(PlayerHitMessage {
                    position: player_pos.0,
                    damage: proj.damage,
                    shield_damage: dmg.shield_damage,
                    hp_damage: dmg.hp_damage,
                });

                // Reactive Shield Thorns retaliation against nearest live alien within 600px
                if had_shield && loadout.stats.thorns_damage_ratio > 0.0 {
                    let p_pos_vec = player_pos.0;
                    let nearest = alien_q
                        .iter()
                        .filter(|(_, _, apos, hp, _, _)| {
                            !is_destroyed(hp.current)
                                && distance(from_bevy_vec2(p_pos_vec), from_bevy_vec2(apos.0))
                                    <= THORNS_RETALIATION_RANGE
                        })
                        .min_by(|(_, _, a, _, _, _), (_, _, b, _, _, _)| {
                            a.0.distance_squared(p_pos_vec)
                                .total_cmp(&b.0.distance_squared(p_pos_vec))
                        })
                        .map(|(e, ..)| e);

                    if let Some(target_entity) = nearest
                        && let Ok((ae, alien, apos, mut ahp, mut ash, _)) =
                            alien_q.get_mut(target_entity)
                    {
                        let thorns_dmg = proj.damage * loadout.stats.thorns_damage_ratio;
                        let tdmg = distribute_damage(
                            thorns_dmg,
                            ash.current,
                            ahp.current,
                            SHIELD_DAMAGE_RATIO,
                        );
                        ash.current = tdmg.remaining_shield;
                        ahp.current = tdmg.remaining_hp;

                        thorns_messages.write(ThornsArcMessage {
                            from: p_pos_vec,
                            to: apos.0,
                        });
                        alien_hit_messages.write(AlienHitMessage {
                            alien_entity: ae,
                            alien_id: alien.id,
                            position: apos.0,
                            damage: tdmg.shield_damage + tdmg.hp_damage,
                            shield_damage: tdmg.shield_damage,
                            hp_damage: tdmg.hp_damage,
                            ammo_type: LaserAmmoType::Arc,
                        });
                    }
                }
            }
            hit_player = true;
        }

        if hit_alien.is_some()
            || hit_player
            || proj.traveled >= proj.max_range
            || !bounds.contains(from_bevy_vec2(proj_pos.0))
        {
            commands.entity(proj_entity).despawn();
        }
    }
}

/// Steers active homing rockets toward the best enemy in cone and detonates on impact or expiry.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn step_homing_rockets_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    mut rocket_messages: MessageWriter<RocketExplodedMessage>,
    mut alien_hit_messages: MessageWriter<AlienHitMessage>,
    mut rocket_q: Query<(Entity, &mut Position2D, &mut Transform, &mut HomingRocket)>,
    mut alien_q: Query<
        (Entity, &Alien, &Position2D, &mut Health, &mut Shield),
        (
            Without<HomingRocket>,
            Without<LaserProjectile>,
            Without<Player>,
        ),
    >,
) {
    let dt = time.delta_secs();
    let bounds = config.world_bounds();

    let candidates: Vec<(Entity, TargetCandidate)> = alien_q
        .iter()
        .filter(|(_, _, _, hp, _)| !is_destroyed(hp.current))
        .map(|(e, a, p, _, _)| {
            (
                e,
                TargetCandidate {
                    id: a.id,
                    position: from_bevy_vec2(p.0),
                },
            )
        })
        .collect();
    let domain_candidates: Vec<TargetCandidate> = candidates.iter().map(|(_, c)| *c).collect();

    for (rocket_entity, mut pos, mut transform, mut rocket) in &mut rocket_q {
        rocket.remaining_lifetime -= dt;

        let target_pos = find_nearest_target_in_cone(
            from_bevy_vec2(pos.0),
            rocket.angle,
            FRAC_PI_2,
            1200.0,
            &domain_candidates,
        )
        .and_then(|id| domain_candidates.iter().find(|c| c.id == id))
        .map(|c| c.position);

        if let Some(t_pos) = target_pos {
            let step = calculate_homing_step(
                from_bevy_vec2(pos.0),
                rocket.angle,
                t_pos,
                rocket.speed,
                rocket.turn_rate,
                dt,
            );
            pos.0 = to_bevy_vec2(step.position);
            rocket.angle = step.angle;
        } else {
            pos.0 += Vec2::new(rocket.angle.cos(), rocket.angle.sin()) * (rocket.speed * dt);
        }
        transform.rotation = Quat::from_rotation_z(rocket.angle);

        let mut detonated = false;
        for (alien_entity, alien, alien_pos, mut health, mut shield) in &mut alien_q {
            if is_destroyed(health.current) {
                continue;
            }
            if check_circle_hit(
                from_bevy_vec2(pos.0),
                rocket.impact_radius,
                from_bevy_vec2(alien_pos.0),
                ALIEN_HIT_RADIUS,
            ) {
                let dmg = distribute_damage(
                    rocket.damage,
                    shield.current,
                    health.current,
                    SHIELD_DAMAGE_RATIO,
                );
                shield.current = dmg.remaining_shield;
                health.current = dmg.remaining_hp;

                alien_hit_messages.write(AlienHitMessage {
                    alien_entity,
                    alien_id: alien.id,
                    position: alien_pos.0,
                    damage: dmg.shield_damage + dmg.hp_damage,
                    shield_damage: dmg.shield_damage,
                    hp_damage: dmg.hp_damage,
                    ammo_type: LaserAmmoType::Plasma,
                });
                detonated = true;
                break;
            }
        }

        if detonated || rocket.remaining_lifetime <= 0.0 || !bounds.contains(from_bevy_vec2(pos.0))
        {
            rocket_messages.write(RocketExplodedMessage { pos: pos.0 });
            commands.entity(rocket_entity).despawn();
        }
    }
}
