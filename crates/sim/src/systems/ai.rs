//! Alien status effects, tactical AI movement/firing, heading updates, and respawn wave logic.

use std::f32::consts::TAU;

use bevy::prelude::*;
use domain::ai::{
    calculate_chase_velocity, calculate_strafe_velocity, determine_alien_behavior,
    should_alien_shoot,
};
use domain::combat::{distribute_damage, is_destroyed};
use domain::config::{SHIELD_DAMAGE_RATIO, alien_stats};
use domain::defense::WARP_CORE_POSITION;
use domain::math::calculate_angle;
use domain::models::{AlienBehavior, AlienType, Faction, LaserAmmoType, Position};
use domain::movement::clamp_to_world_bounds;
use domain::sector::{SectorId, determine_sector_alien_type_with_caps};
use domain::spawn::is_advanced_alien;
use domain::status_effects::{
    StatusEffectKind, calculate_corrosion_tick_damage, calculate_effective_enemy_speed,
    prune_expired_effects,
};

use crate::components::{
    Alien, AlienWander, CombatDamageTimer, Combatant, FireCooldown, Health, LaserProjectile,
    Position2D, RaiderTarget, SectorScoped, Shield, SniperTelegraph, StatusEffects,
};
use crate::messages::AlienHitMessage;
use crate::resources::{
    ActiveSector, NextAlienId, PendingAlienRespawns, SimRng, SpatialIndex, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::{pick_valid_alien_spawn, spawn_alien_entity};

const SNIPER_RANGE: f32 = 550.0;
const SNIPER_TELEGRAPH_SECS: f32 = 0.35;
const SNIPER_DAMAGE_MULT: f32 = 1.8;

const JUGGERNAUT_BOLT_DAMAGE_MULT: f32 = 0.75; // 2 parallel bolts = 1.5x total
const JUGGERNAUT_BOLT_OFFSET_PX: f32 = 14.0;

type AlienStatusQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Alien,
        &'static Position2D,
        &'static mut Health,
        &'static mut Shield,
        &'static mut StatusEffects,
        Option<&'static mut CombatDamageTimer>,
    ),
>;

/// Ticks alien status effects (`Chill`, `Corrode`), prunes expired ones, and applies 1.0s Acid DoT ticks.
pub fn tick_status_effects_system(
    time: Res<Time<Fixed>>,
    mut alien_hit_messages: MessageWriter<AlienHitMessage>,
    mut alien_q: AlienStatusQuery,
) {
    let dt = time.delta_secs();
    let dt_ms = dt * 1000.0;

    for (entity, alien, pos, mut health, mut shield, mut status, mut dmg_timer) in &mut alien_q {
        if status.active.is_empty() || is_destroyed(health.current) {
            status.corrosion_tick_timer = 0.0;
            continue;
        }

        let has_corrode = status
            .active
            .iter()
            .any(|e| e.kind == StatusEffectKind::Corrode && e.remaining_ms > 0.0);

        if has_corrode {
            status.corrosion_tick_timer += dt;
            if status.corrosion_tick_timer >= 1.0 {
                status.corrosion_tick_timer -= 1.0;
                let dot = calculate_corrosion_tick_damage(&status.active, 1.0);
                if dot > 0.0 {
                    let dmg =
                        distribute_damage(dot, shield.current, health.current, SHIELD_DAMAGE_RATIO);
                    shield.current = dmg.remaining_shield;
                    health.current = dmg.remaining_hp;
                    if (dmg.shield_damage > 0.0 || dmg.hp_damage > 0.0)
                        && let Some(ref mut timer) = dmg_timer
                    {
                        timer.secs_since_damage = 0.0;
                    }

                    alien_hit_messages.write(AlienHitMessage {
                        alien_entity: entity,
                        alien_id: alien.id,
                        position: pos.0,
                        damage: dmg.shield_damage + dmg.hp_damage,
                        shield_damage: dmg.shield_damage,
                        hp_damage: dmg.hp_damage,
                        ammo_type: LaserAmmoType::Acid,
                    });
                }
            }
        } else {
            status.corrosion_tick_timer = 0.0;
        }

        prune_expired_effects(&mut status.active, dt_ms);
    }
}

/// Updates alien AI state (chasing, strafing, wandering, safe-zone retreat, Cryo chill slow, heading)
/// by acquiring the nearest valid hostile [`Combatant`] via [`SpatialIndex`], and executes tactical
/// enemy attacks (`Sniper` 0.35s telegraph + `1.8x` shot, `Juggernaut` dual bolts).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn alien_ai_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    spatial_index: Res<SpatialIndex>,
    mut rng: ResMut<SimRng>,
    target_q: Query<(&Combatant, &Position2D, &Health), Without<Alien>>,
    mut alien_q: Query<(
        Entity,
        &Combatant,
        &mut Alien,
        &mut Position2D,
        &mut FireCooldown,
        &mut AlienWander,
        &StatusEffects,
        Option<&mut SniperTelegraph>,
        Option<&RaiderTarget>,
    )>,
) {
    let dt = time.delta_secs();
    let frame_scale = dt * 60.0;
    let active_safe_zone = config.active_safe_zone();
    let bounds = config.world_bounds();
    let search_radius = config
        .alien_detection_range
        .max(SNIPER_RANGE)
        .max(config.shooting_range);

    let mut candidates: Vec<Entity> = Vec::with_capacity(16);

    for (
        entity,
        alien_combatant,
        mut alien,
        mut alien_pos_comp,
        mut cooldown,
        mut wander,
        status,
        telegraph,
        raider_target,
    ) in &mut alien_q
    {
        cooldown.0 = (cooldown.0 - dt).max(0.0);

        let alien_pos = from_bevy_vec2(alien_pos_comp.0);

        // Acquire nearest valid hostile Combatant within detection/attack range via SpatialIndex
        spatial_index.query_radius(alien_pos_comp.0, search_radius, &mut candidates);
        let mut nearest_target: Option<Vec2> = candidates
            .iter()
            .filter_map(|&cand_entity| {
                let (cand_c, cand_pos, cand_hp) = target_q.get(cand_entity).ok()?;
                if !cand_c.is_targetable
                    || is_destroyed(cand_hp.current)
                    || !alien_combatant.faction.is_hostile_to(cand_c.faction)
                {
                    return None;
                }
                if cand_c.faction == Faction::Player
                    && active_safe_zone.is_some_and(|sz| sz.contains(from_bevy_vec2(cand_pos.0)))
                {
                    return None;
                }
                Some((cand_pos.0, cand_pos.0.distance_squared(alien_pos_comp.0)))
            })
            .min_by(|(_, da), (_, db)| da.total_cmp(db))
            .map(|(p, _)| p);

        let mut marching_to_core = false;
        if nearest_target.is_none() {
            if active_sector.current == SectorId::DefenseGate {
                nearest_target = Some(to_bevy_vec2(WARP_CORE_POSITION));
                marching_to_core = true;
            } else if let Some(raider) = raider_target {
                nearest_target = Some(raider.0);
                marching_to_core = true;
            }
        }

        if let Some(target_pos_bevy) = nearest_target {
            if marching_to_core || active_sector.current == SectorId::DefenseGate {
                alien.behavior = AlienBehavior::Chasing;
            } else {
                let target_pos = from_bevy_vec2(target_pos_bevy);
                let ai_res = determine_alien_behavior(
                    alien_pos,
                    target_pos,
                    config.alien_detection_range,
                    false,
                    alien.behavior,
                );
                alien.behavior = ai_res.behavior;
            }
        } else {
            alien.behavior = AlienBehavior::Wandering;
        }

        let stats = alien_stats(alien.alien_type);
        let slowed_chase_speed = calculate_effective_enemy_speed(stats.chase_speed, &status.active);
        let step_speed = slowed_chase_speed * frame_scale;

        let next_pos = match (alien.behavior, nearest_target) {
            (AlienBehavior::Chasing, Some(target_pos_bevy)) => {
                let target_pos = from_bevy_vec2(target_pos_bevy);
                let vel = match alien.alien_type {
                    AlienType::Skirmisher
                    | AlienType::Sniper
                    | AlienType::AegisWeaver
                    | AlienType::HiveCarrier
                    | AlienType::Sapper => calculate_strafe_velocity(
                        alien_pos,
                        target_pos,
                        stats.preferred_range,
                        step_speed,
                        alien.orbit_direction,
                        30.0,
                    ),
                    AlienType::Swarmer | AlienType::Juggernaut | AlienType::Mite => {
                        calculate_chase_velocity(alien_pos, target_pos, step_speed)
                    }
                };
                Position::new(alien_pos.x + vel.dx, alien_pos.y + vel.dy)
            }
            _ => {
                wander.retarget_timer -= dt;
                if wander.retarget_timer <= 0.0 {
                    wander.heading = rng.next_f32() * TAU;
                    wander.retarget_timer = 2.0 + rng.next_f32() * 4.0;
                }
                let wander_speed = step_speed * 0.45;
                Position::new(
                    alien_pos.x + wander.heading.cos() * wander_speed,
                    alien_pos.y + wander.heading.sin() * wander_speed,
                )
            }
        };

        let clamped = clamp_to_world_bounds(next_pos, bounds);
        if let Some(safe_zone) = active_safe_zone
            && safe_zone.contains(clamped)
        {
            let away_angle = calculate_angle(safe_zone.center(), alien_pos);
            wander.heading = away_angle;
            let pushed = clamp_to_world_bounds(
                Position::new(
                    alien_pos.x + away_angle.cos() * step_speed,
                    alien_pos.y + away_angle.sin() * step_speed,
                ),
                bounds,
            );
            alien_pos_comp.0 = to_bevy_vec2(pushed);
        } else {
            alien_pos_comp.0 = to_bevy_vec2(clamped);
        }

        let updated_alien_pos = from_bevy_vec2(alien_pos_comp.0);
        alien.heading = match (alien.behavior, nearest_target) {
            (AlienBehavior::Chasing, Some(target_pos_bevy)) => {
                calculate_angle(updated_alien_pos, from_bevy_vec2(target_pos_bevy))
            }
            _ => wander.heading,
        };

        let effective_range = if alien.alien_type == AlienType::Sniper {
            SNIPER_RANGE
        } else {
            config.shooting_range
        };

        // Handle active Sniper 0.35s charge telegraph
        if let Some(mut tele) = telegraph {
            let Some(target_pos_bevy) = nearest_target else {
                commands.entity(entity).remove::<SniperTelegraph>();
                continue;
            };
            let target_pos = from_bevy_vec2(target_pos_bevy);
            tele.target_pos = target_pos_bevy;
            tele.timer -= dt;
            if tele.timer <= 0.0 {
                let shot_angle = calculate_angle(updated_alien_pos, target_pos);
                let spawn_pos =
                    alien_pos_comp.0 + Vec2::new(shot_angle.cos(), shot_angle.sin()) * 24.0;
                commands.spawn((
                    SectorScoped,
                    LaserProjectile {
                        faction: alien_combatant.faction,
                        owner_entity: Some(entity),
                        ammo_type: LaserAmmoType::Plasma,
                        angle: shot_angle,
                        speed: config.laser_speed * 1.15,
                        traveled: 0.0,
                        max_range: SNIPER_RANGE * 1.15,
                        damage: config.alien_damage * SNIPER_DAMAGE_MULT,
                        is_mortar: false,
                        splash_radius: 0.0,
                    },
                    Position2D(spawn_pos),
                    Transform::from_xyz(spawn_pos.x, spawn_pos.y, 8.0)
                        .with_rotation(Quat::from_rotation_z(shot_angle)),
                ));
                cooldown.0 = config.alien_shoot_delay_secs;
                commands.entity(entity).remove::<SniperTelegraph>();
            }
            continue;
        }

        let Some(target_pos_bevy) = nearest_target else {
            continue;
        };
        let target_pos = from_bevy_vec2(target_pos_bevy);

        // Standard or tactical enemy firing
        if cooldown.0 <= 0.0
            && should_alien_shoot(updated_alien_pos, target_pos, effective_range, false)
        {
            match alien.alien_type {
                AlienType::Sniper => {
                    commands.entity(entity).insert(SniperTelegraph {
                        target_pos: target_pos_bevy,
                        timer: SNIPER_TELEGRAPH_SECS,
                    });
                }
                AlienType::Juggernaut | AlienType::HiveCarrier => {
                    let shot_angle = calculate_angle(updated_alien_pos, target_pos);
                    let forward = Vec2::new(shot_angle.cos(), shot_angle.sin());
                    let perp = Vec2::new(-forward.y, forward.x);
                    for sign in [-1.0_f32, 1.0_f32] {
                        let spawn_pos = alien_pos_comp.0
                            + forward * 28.0
                            + perp * (JUGGERNAUT_BOLT_OFFSET_PX * sign);
                        commands.spawn((
                            SectorScoped,
                            LaserProjectile {
                                faction: alien_combatant.faction,
                                owner_entity: Some(entity),
                                ammo_type: LaserAmmoType::Plasma,
                                angle: shot_angle,
                                speed: config.laser_speed * 0.7,
                                traveled: 0.0,
                                max_range: config.shooting_range * 1.1,
                                damage: config.alien_damage * JUGGERNAUT_BOLT_DAMAGE_MULT,
                                is_mortar: false,
                                splash_radius: 0.0,
                            },
                            Position2D(spawn_pos),
                            Transform::from_xyz(spawn_pos.x, spawn_pos.y, 8.0)
                                .with_rotation(Quat::from_rotation_z(shot_angle)),
                        ));
                    }
                    cooldown.0 = config.alien_shoot_delay_secs;
                }
                AlienType::Mite => {
                    let shot_angle = calculate_angle(updated_alien_pos, target_pos);
                    let spawn_pos =
                        alien_pos_comp.0 + Vec2::new(shot_angle.cos(), shot_angle.sin()) * 14.0;
                    commands.spawn((
                        SectorScoped,
                        LaserProjectile {
                            faction: alien_combatant.faction,
                            owner_entity: Some(entity),
                            ammo_type: LaserAmmoType::Plasma,
                            angle: shot_angle,
                            speed: config.laser_speed * 0.85,
                            traveled: 0.0,
                            max_range: 260.0,
                            damage: config.alien_damage * 0.35,
                            is_mortar: false,
                            splash_radius: 0.0,
                        },
                        Position2D(spawn_pos),
                        Transform::from_xyz(spawn_pos.x, spawn_pos.y, 8.0)
                            .with_rotation(Quat::from_rotation_z(shot_angle)),
                    ));
                    cooldown.0 = config.alien_shoot_delay_secs * 0.6;
                }
                AlienType::Swarmer
                | AlienType::Skirmisher
                | AlienType::AegisWeaver
                | AlienType::Sapper => {
                    let shot_angle = calculate_angle(updated_alien_pos, target_pos);
                    let spawn_pos =
                        alien_pos_comp.0 + Vec2::new(shot_angle.cos(), shot_angle.sin()) * 24.0;
                    commands.spawn((
                        SectorScoped,
                        LaserProjectile {
                            faction: alien_combatant.faction,
                            owner_entity: Some(entity),
                            ammo_type: LaserAmmoType::Plasma,
                            angle: shot_angle,
                            speed: config.laser_speed * 0.75,
                            traveled: 0.0,
                            max_range: config.shooting_range * 1.1,
                            damage: config.alien_damage,
                            is_mortar: false,
                            splash_radius: 0.0,
                        },
                        Position2D(spawn_pos),
                        Transform::from_xyz(spawn_pos.x, spawn_pos.y, 8.0)
                            .with_rotation(Quat::from_rotation_z(shot_angle)),
                    ));
                    cooldown.0 = config.alien_shoot_delay_secs;
                }
            }
        }
    }
}

/// Ticks pending alien respawn timers and spawns replacements outside any active Base Safe Zone.
#[allow(clippy::too_many_arguments)]
pub fn alien_respawn_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    mut respawns: ResMut<PendingAlienRespawns>,
    mut rng: ResMut<SimRng>,
    mut next_id: ResMut<NextAlienId>,
    aliens_q: Query<&Alien>,
) {
    if respawns.timers.is_empty() {
        return;
    }

    let dt = time.delta_secs();
    let mut ready_count = 0usize;
    respawns.timers.retain_mut(|timer| {
        *timer -= dt;
        if *timer <= 0.0 {
            ready_count += 1;
            false
        } else {
            true
        }
    });

    if ready_count == 0 {
        return;
    }

    let mut juggernauts = aliens_q
        .iter()
        .filter(|a| is_advanced_alien(a.alien_type))
        .count();
    let mut carriers = aliens_q
        .iter()
        .filter(|a| a.alien_type == AlienType::HiveCarrier)
        .count();

    for _ in 0..ready_count {
        let alien_type = determine_sector_alien_type_with_caps(
            active_sector.current,
            juggernauts,
            carriers,
            rng.next_f32(),
        );
        if is_advanced_alien(alien_type) {
            juggernauts += 1;
        }
        if alien_type == AlienType::HiveCarrier {
            carriers += 1;
        }
        let pos = pick_valid_alien_spawn(&config, &mut rng);
        spawn_alien_entity(&mut commands, alien_type, pos, &mut next_id, &mut rng);
    }
}
