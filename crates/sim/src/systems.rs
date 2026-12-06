//! Headless gameplay systems for `SimPlugin`, delegating all math & rules to `crates/domain`.

use std::f32::consts::TAU;

use bevy::prelude::*;
use domain::ai::{
    calculate_chase_velocity, calculate_strafe_velocity, determine_alien_behavior,
    should_alien_shoot,
};
use domain::combat::{
    calculate_ammo_consumption, calculate_reward_healing, calculate_shield_drain,
    calculate_total_damage, can_shoot, check_circle_hit, distribute_damage, is_destroyed,
};
use domain::config::{
    ALIEN_HIT_RADIUS, KILL_REWARD_HP_GAIN, KILL_REWARD_SHIELD_GAIN, LASER_HIT_RADIUS,
    PLAYER_HIT_RADIUS, PLAYER_MAX_HP, PLAYER_MAX_SHIELD, PLAYER_SPAWN_POSITION,
    SHIELD_DAMAGE_RATIO, alien_stats, laser_ammo_stats,
};
use domain::math::calculate_angle;
use domain::models::{AlienBehavior, AlienType, LaserAmmoType, Position};
use domain::movement::{
    calculate_dash_endpoint, calculate_keyboard_movement, can_use_dash, clamp_to_world_bounds,
    is_facing_left,
};
use domain::repair::{apply_repair, calculate_repair_tick, should_start_repair};
use domain::spawn::{
    determine_alien_type, generate_random_position, is_advanced_alien, validate_spawn_position,
};

use crate::components::{
    AimState, Alien, AlienWander, BaseSafeZone, DashState, FireCooldown, Health, LaserProjectile,
    LastHitTime, Player, Position2D, Shield,
};
use crate::messages::{
    AlienDestroyedMessage, AlienHitMessage, PlayerDashMessage, PlayerHitMessage, PlayerShotMessage,
};
use crate::resources::{
    AmmoStock, NextAlienId, PendingAlienRespawns, PlayerInput, PlayerProgression, SimRng,
    SimTickCounter, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

/// Ordered simulation phases executed inside `FixedUpdate` (60 Hz).
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimSet {
    Input,
    Movement,
    Aiming,
    Weapons,
    Projectiles,
    Ai,
    Combat,
    Repair,
    Cleanup,
}

/// Spawns the Base Safe Zone, Player ship, and initial wave of aliens at `Startup`.
pub fn spawn_initial_world(
    mut commands: Commands,
    config: Res<WorldConfig>,
    mut rng: ResMut<SimRng>,
    mut next_alien_id: ResMut<NextAlienId>,
) {
    let safe_zone = config.safe_zone_rect();
    let safe_center = to_bevy_vec2(safe_zone.center());

    // Base Safe Zone marker entity
    commands.spawn((
        BaseSafeZone,
        Position2D(safe_center),
        Transform::from_xyz(safe_center.x, safe_center.y, -10.0),
    ));

    // Player entity spawned inside Base Safe Zone
    let spawn_pos = to_bevy_vec2(PLAYER_SPAWN_POSITION);
    commands.spawn((
        Player,
        Position2D(spawn_pos),
        Transform::from_xyz(spawn_pos.x, spawn_pos.y, 10.0),
        AimState {
            angle: 0.0,
            facing_left: false,
            target_world: spawn_pos + Vec2::X * 100.0,
        },
        Health {
            current: PLAYER_MAX_HP,
            max: PLAYER_MAX_HP,
        },
        Shield {
            current: PLAYER_MAX_SHIELD,
            max: PLAYER_MAX_SHIELD,
        },
        LastHitTime(-100.0),
        DashState::default(),
        FireCooldown(0.0),
    ));

    // Initial wave of aliens spawned outside Base Safe Zone
    let mut juggernaut_count = 0usize;
    for _ in 0..config.alien_initial_count {
        let alien_type = determine_alien_type(
            juggernaut_count,
            config.alien_max_juggernauts,
            true,
            rng.next_f32(),
        );
        if is_advanced_alien(alien_type) {
            juggernaut_count += 1;
        }
        let pos = pick_valid_alien_spawn(&config, &mut rng);
        spawn_alien_entity(&mut commands, alien_type, pos, &mut next_alien_id, &mut rng);
    }
}

fn pick_valid_alien_spawn(config: &WorldConfig, rng: &mut SimRng) -> Vec2 {
    let bounds = config.world_bounds();
    let excluded = [config.safe_zone_rect()];
    for _ in 0..64 {
        let candidate = generate_random_position(bounds, rng.next_f32(), rng.next_f32());
        let validated = validate_spawn_position(candidate, bounds, &excluded);
        if validated.is_valid {
            return to_bevy_vec2(validated.pos);
        }
    }
    // Deterministic fallback outside bottom-right safe zone
    Vec2::new(bounds.max_x * 0.25, bounds.max_y * 0.5)
}

fn spawn_alien_entity(
    commands: &mut Commands,
    alien_type: AlienType,
    pos: Vec2,
    next_id: &mut NextAlienId,
    rng: &mut SimRng,
) {
    let stats = alien_stats(alien_type);
    let id = next_id.allocate();
    let orbit_direction = if rng.next_f32() < 0.5 { 1.0 } else { -1.0 };
    let heading = rng.next_f32() * TAU;

    commands.spawn((
        Alien {
            id,
            alien_type,
            behavior: AlienBehavior::Wandering,
            orbit_direction,
        },
        Position2D(pos),
        Transform::from_xyz(pos.x, pos.y, 5.0),
        Health {
            current: stats.hp,
            max: stats.hp,
        },
        Shield {
            current: stats.shield,
            max: stats.shield,
        },
        FireCooldown(rng.next_f32() * 2.0),
        AlienWander {
            heading,
            retarget_timer: 2.0 + rng.next_f32() * 4.0,
        },
    ));
}

/// Increments the fixed-step simulation tick counter.
pub fn increment_sim_tick(mut counter: ResMut<SimTickCounter>) {
    counter.ticks += 1;
}

/// Handles WASD keyboard movement and Micro-Warp Dash (300px, 120ms travel, 3s cooldown).
pub fn player_movement_and_dash_system(
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    mut input: ResMut<PlayerInput>,
    mut dash_messages: MessageWriter<PlayerDashMessage>,
    mut player_q: Query<(&mut Position2D, &mut DashState, &AimState), With<Player>>,
) {
    let Ok((mut pos, mut dash, aim)) = player_q.single_mut() else {
        return;
    };

    let dt = time.delta_secs();
    let now_secs = time.elapsed_secs_f64();

    // 1. Continue active Micro-Warp Dash interpolation
    if dash.is_dashing() {
        dash.active_timer = (dash.active_timer - dt).max(0.0);
        let progress = if config.dash_duration_secs > 0.0 {
            1.0 - (dash.active_timer / config.dash_duration_secs).clamp(0.0, 1.0)
        } else {
            1.0
        };
        pos.0 = dash.start.lerp(dash.end, progress);
        input.dash_pressed = false;
        return;
    }

    // 2. Check for new Micro-Warp Dash trigger
    if input.dash_pressed {
        input.dash_pressed = false;
        let now_ms = (now_secs * 1000.0) as f32;
        let last_ms = (dash.last_dash_time * 1000.0) as f32;
        let cooldown_ms = config.dash_cooldown_secs * 1000.0;

        if can_use_dash(now_ms, last_ms, cooldown_ms) {
            let dir_angle = if input.move_axis.length_squared() > 1e-4 {
                input.move_axis.y.atan2(input.move_axis.x)
            } else {
                aim.angle
            };
            let end_domain = calculate_dash_endpoint(
                from_bevy_vec2(pos.0),
                dir_angle,
                config.dash_distance,
                Some(config.world_bounds()),
            );
            let start = pos.0;
            let end = to_bevy_vec2(end_domain);

            dash.last_dash_time = now_secs;
            dash.active_timer = config.dash_duration_secs;
            dash.start = start;
            dash.end = end;

            // Advance immediately by this tick's slice of the dash
            dash.active_timer = (dash.active_timer - dt).max(0.0);
            let progress = if config.dash_duration_secs > 0.0 {
                1.0 - (dash.active_timer / config.dash_duration_secs).clamp(0.0, 1.0)
            } else {
                1.0
            };
            pos.0 = start.lerp(end, progress);

            dash_messages.write(PlayerDashMessage { start, end });
            return;
        }
    }

    // 3. Standard normalized keyboard movement
    let step_speed = config.player_speed_per_60hz * (dt * 60.0);
    let move_res = calculate_keyboard_movement(
        from_bevy_vec2(pos.0),
        input.move_axis.y > 0.0,
        input.move_axis.y < 0.0,
        input.move_axis.x < 0.0,
        input.move_axis.x > 0.0,
        step_speed,
        Some(config.world_bounds()),
    );
    pos.0 = to_bevy_vec2(move_res.new_pos);
}

/// Computes 360° aim angle and hemisphere-flip state from player position to cursor world pos.
pub fn player_aiming_system(
    input: Res<PlayerInput>,
    mut player_q: Query<(&Position2D, &mut AimState), With<Player>>,
) {
    let Ok((pos, mut aim)) = player_q.single_mut() else {
        return;
    };

    aim.target_world = input.aim_world_pos;
    let delta = input.aim_world_pos - pos.0;
    if delta.length_squared() > 1e-4 {
        aim.angle = calculate_angle(from_bevy_vec2(pos.0), from_bevy_vec2(input.aim_world_pos));
        aim.facing_left = is_facing_left(aim.angle);
    }
}

/// Fires primary laser projectiles while `PlayerInput.fire_primary` is held and cooldown is ready.
pub fn player_weapons_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    input: Res<PlayerInput>,
    mut ammo: ResMut<AmmoStock>,
    mut shot_messages: MessageWriter<PlayerShotMessage>,
    mut player_q: Query<(&Position2D, &AimState, &mut FireCooldown), With<Player>>,
) {
    let Ok((pos, aim, mut cooldown)) = player_q.single_mut() else {
        return;
    };

    let dt = time.delta_secs();
    cooldown.0 = (cooldown.0 - dt).max(0.0);

    if !input.fire_primary || cooldown.0 > 0.0 {
        return;
    }

    let selected = input.selected_ammo;
    let cost = calculate_ammo_consumption(1);
    if !can_shoot(ammo.quantity(selected), cost) || !ammo.consume(selected, cost) {
        return;
    }

    let stats = laser_ammo_stats(selected);
    let damage = calculate_total_damage(config.base_player_damage, stats.damage_multiplier, 0.0);
    let spawn_pos = pos.0 + Vec2::new(aim.angle.cos(), aim.angle.sin()) * 24.0;

    commands.spawn((
        LaserProjectile {
            owner_is_player: true,
            ammo_type: selected,
            angle: aim.angle,
            speed: config.laser_speed,
            traveled: 0.0,
            max_range: config.shooting_range,
            damage,
        },
        Position2D(spawn_pos),
        Transform::from_xyz(spawn_pos.x, spawn_pos.y, 8.0)
            .with_rotation(Quat::from_rotation_z(aim.angle)),
    ));

    cooldown.0 = config.player_shoot_delay_secs;
    shot_messages.write(PlayerShotMessage {
        origin: spawn_pos,
        angle: aim.angle,
        ammo_type: selected,
    });
}

/// Advances all active laser projectiles and resolves circle hits against aliens and the player.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn step_projectiles_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    mut alien_hit_messages: MessageWriter<AlienHitMessage>,
    mut player_hit_messages: MessageWriter<PlayerHitMessage>,
    mut proj_q: Query<(Entity, &mut Position2D, &mut LaserProjectile)>,
    mut alien_q: Query<
        (Entity, &Alien, &Position2D, &mut Health, &mut Shield),
        (Without<LaserProjectile>, Without<Player>),
    >,
    mut player_q: Query<
        (
            &Position2D,
            &DashState,
            &mut Health,
            &mut Shield,
            &mut LastHitTime,
        ),
        (With<Player>, Without<LaserProjectile>),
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

        let mut hit = false;

        if proj.owner_is_player {
            for (alien_entity, alien, alien_pos, mut health, mut shield) in &mut alien_q {
                if is_destroyed(health.current) {
                    continue;
                }
                if check_circle_hit(
                    from_bevy_vec2(proj_pos.0),
                    LASER_HIT_RADIUS,
                    from_bevy_vec2(alien_pos.0),
                    ALIEN_HIT_RADIUS,
                ) {
                    let ammo_stats = laser_ammo_stats(proj.ammo_type);
                    let (shield_damage, hp_damage) = if ammo_stats.shield_drain {
                        if let Ok((_, _, _, mut player_shield, _)) = player_q.single_mut() {
                            let drain = calculate_shield_drain(
                                shield.current,
                                player_shield.current,
                                player_shield.max,
                                proj.damage,
                            );
                            shield.current = drain.remaining_target_shield;
                            player_shield.current = drain.new_player_shield;
                            (drain.drained_amount, 0.0)
                        } else {
                            (0.0, 0.0)
                        }
                    } else {
                        let dmg = distribute_damage(
                            proj.damage,
                            shield.current,
                            health.current,
                            SHIELD_DAMAGE_RATIO,
                        );
                        shield.current = dmg.remaining_shield;
                        health.current = dmg.remaining_hp;
                        (dmg.shield_damage, dmg.hp_damage)
                    };

                    alien_hit_messages.write(AlienHitMessage {
                        alien_entity,
                        alien_id: alien.id,
                        position: alien_pos.0,
                        damage: shield_damage + hp_damage,
                        shield_damage,
                        hp_damage,
                        ammo_type: proj.ammo_type,
                    });
                    hit = true;
                    break;
                }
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
            }
            hit = true;
        }

        if hit || proj.traveled >= proj.max_range || !bounds.contains(from_bevy_vec2(proj_pos.0)) {
            commands.entity(proj_entity).despawn();
        }
    }
}

/// Updates alien AI state (chasing, strafing, wandering, safe-zone retreat) and fires alien lasers.
pub fn alien_ai_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    mut rng: ResMut<SimRng>,
    player_q: Query<&Position2D, With<Player>>,
    mut alien_q: Query<
        (
            &mut Alien,
            &mut Position2D,
            &mut FireCooldown,
            &mut AlienWander,
        ),
        Without<Player>,
    >,
) {
    let Ok(player_pos_comp) = player_q.single() else {
        return;
    };

    let dt = time.delta_secs();
    let frame_scale = dt * 60.0;
    let player_pos = from_bevy_vec2(player_pos_comp.0);
    let safe_zone = config.safe_zone_rect();
    let bounds = config.world_bounds();
    let player_in_base = safe_zone.contains(player_pos);

    for (mut alien, mut alien_pos_comp, mut cooldown, mut wander) in &mut alien_q {
        cooldown.0 = (cooldown.0 - dt).max(0.0);

        let alien_pos = from_bevy_vec2(alien_pos_comp.0);
        let ai_res = determine_alien_behavior(
            alien_pos,
            player_pos,
            config.alien_detection_range,
            player_in_base,
            alien.behavior,
        );
        alien.behavior = ai_res.behavior;

        let stats = alien_stats(alien.alien_type);
        let step_speed = stats.chase_speed * frame_scale;

        let next_pos = match alien.behavior {
            AlienBehavior::Chasing => {
                let vel = match alien.alien_type {
                    AlienType::Skirmisher | AlienType::Sniper => calculate_strafe_velocity(
                        alien_pos,
                        player_pos,
                        stats.preferred_range,
                        step_speed,
                        alien.orbit_direction,
                        30.0,
                    ),
                    AlienType::Swarmer | AlienType::Juggernaut => {
                        calculate_chase_velocity(alien_pos, player_pos, step_speed)
                    }
                };
                Position::new(alien_pos.x + vel.dx, alien_pos.y + vel.dy)
            }
            AlienBehavior::Wandering => {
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
        // Keep aliens outside the base safe zone
        if !safe_zone.contains(clamped) {
            alien_pos_comp.0 = to_bevy_vec2(clamped);
        } else {
            // Bounce heading away from safe zone center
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
        }

        // Fire back if within shooting range and player is not in base
        let updated_alien_pos = from_bevy_vec2(alien_pos_comp.0);
        if cooldown.0 <= 0.0
            && should_alien_shoot(
                updated_alien_pos,
                player_pos,
                config.shooting_range,
                player_in_base,
            )
        {
            let shot_angle = calculate_angle(updated_alien_pos, player_pos);
            let spawn_pos = alien_pos_comp.0 + Vec2::new(shot_angle.cos(), shot_angle.sin()) * 24.0;
            commands.spawn((
                LaserProjectile {
                    owner_is_player: false,
                    ammo_type: LaserAmmoType::Acid,
                    angle: shot_angle,
                    speed: config.laser_speed * 0.75,
                    traveled: 0.0,
                    max_range: config.shooting_range * 1.1,
                    damage: config.alien_damage,
                },
                Position2D(spawn_pos),
                Transform::from_xyz(spawn_pos.x, spawn_pos.y, 8.0)
                    .with_rotation(Quat::from_rotation_z(shot_angle)),
            ));
            cooldown.0 = config.alien_shoot_delay_secs;
        }
    }
}

/// Processes destroyed aliens: awards XP/Credits/Scrap, applies kill-heal, schedules respawn, and despawns.
#[allow(clippy::too_many_arguments)]
pub fn alien_destruction_system(
    mut commands: Commands,
    config: Res<WorldConfig>,
    mut progression: ResMut<PlayerProgression>,
    mut respawns: ResMut<PendingAlienRespawns>,
    mut destroyed_messages: MessageWriter<AlienDestroyedMessage>,
    alien_q: Query<(Entity, &Alien, &Position2D, &Health), Without<Player>>,
    mut player_q: Query<(&mut Health, &mut Shield), With<Player>>,
) {
    for (entity, alien, pos, health) in &alien_q {
        if !is_destroyed(health.current) {
            continue;
        }

        let stats = alien_stats(alien.alien_type);
        progression.aliens_defeated += 1;
        progression.xp = progression.xp.saturating_add(stats.experience_reward);
        progression.credits = progression.credits.saturating_add(stats.credits_reward);
        progression.scrap = progression.scrap.saturating_add(stats.scrap_reward);

        if let Ok((mut player_hp, mut player_shield)) = player_q.single_mut() {
            let healed = calculate_reward_healing(
                player_hp.current,
                player_shield.current,
                player_hp.max,
                player_shield.max,
                KILL_REWARD_HP_GAIN,
                KILL_REWARD_SHIELD_GAIN,
            );
            player_hp.current = healed.new_hp;
            player_shield.current = healed.new_shield;
        }

        destroyed_messages.write(AlienDestroyedMessage {
            alien_entity: entity,
            alien_id: alien.id,
            alien_type: alien.alien_type,
            position: pos.0,
        });
        respawns.timers.push(config.alien_respawn_delay_secs);
        commands.entity(entity).despawn();
    }
}

/// Regenerates player HP and shield after `auto_repair_delay_secs` have elapsed since `LastHitTime`.
pub fn player_auto_repair_system(
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    mut player_q: Query<(&mut Health, &mut Shield, &LastHitTime), With<Player>>,
) {
    let Ok((mut health, mut shield, last_hit)) = player_q.single_mut() else {
        return;
    };

    let dt = time.delta_secs();
    let now_ms = (time.elapsed_secs_f64() * 1000.0) as f32;
    let last_hit_ms = (last_hit.0 * 1000.0) as f32;
    let delay_ms = config.auto_repair_delay_secs * 1000.0;

    let repairing = should_start_repair(
        health.current,
        health.max,
        now_ms,
        last_hit_ms,
        delay_ms,
        Some((shield.current, shield.max)),
    );
    if !repairing {
        return;
    }

    let tick = calculate_repair_tick(
        health.current,
        shield.current,
        health.max,
        shield.max,
        config.auto_repair_hp_per_tick * dt,
        config.auto_repair_shield_rate * dt,
        true,
    );
    let repaired = apply_repair(
        health.current,
        shield.current,
        health.max,
        shield.max,
        tick.hp_gain,
        tick.shield_gain,
    );
    health.current = repaired.new_hp;
    shield.current = repaired.new_shield;
}

/// Ticks pending alien respawn timers and spawns replacements outside the Base Safe Zone.
pub fn alien_respawn_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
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

    for _ in 0..ready_count {
        let alien_type = determine_alien_type(
            juggernauts,
            config.alien_max_juggernauts,
            false,
            rng.next_f32(),
        );
        if is_advanced_alien(alien_type) {
            juggernauts += 1;
        }
        let pos = pick_valid_alien_spawn(&config, &mut rng);
        spawn_alien_entity(&mut commands, alien_type, pos, &mut next_id, &mut rng);
    }
}

/// Synchronizes authoritative `Position2D` coordinates to Bevy `Transform` translations.
pub fn sync_position_to_transform_system(mut query: Query<(&Position2D, &mut Transform)>) {
    for (pos, mut transform) in &mut query {
        transform.translation.x = pos.0.x;
        transform.translation.y = pos.0.y;
    }
}
