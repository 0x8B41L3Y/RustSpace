//! Headless gameplay systems for `SimPlugin`, delegating all math & rules to `crates/domain`.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::prelude::*;
use domain::ai::{
    calculate_chase_velocity, calculate_strafe_velocity, determine_alien_behavior,
    should_alien_shoot,
};
use domain::combat::{
    calculate_ammo_consumption, calculate_projectile_endpoint, calculate_reward_healing,
    calculate_shield_drain, calculate_total_damage, can_shoot, check_circle_hit, distribute_damage,
    is_destroyed, line_segment_intersects_circle,
};
use domain::config::{
    ALIEN_HIT_RADIUS, CHAIN_LIGHTNING_DAMAGE_FALLOFF, CHAIN_LIGHTNING_MAX_JUMPS,
    CHAIN_LIGHTNING_RADIUS, KILL_REWARD_HP_GAIN, KILL_REWARD_SHIELD_GAIN, LASER_HIT_RADIUS,
    MAX_GENERATOR_SLOTS, MAX_LASER_SLOTS, PLAYER_HIT_RADIUS, PLAYER_MAX_HP, PLAYER_MAX_SHIELD,
    PLAYER_SPAWN_POSITION, SHIELD_DAMAGE_RATIO, THORNS_RETALIATION_RANGE, alien_stats,
    ammo_pack_for, item_catalog, laser_ammo_stats, reactor_core_catalog,
};
use domain::economy::{
    calculate_upgrade_cost, calculate_upgraded_item, can_afford, can_purchase_item,
    can_upgrade_item, process_purchase,
};
use domain::equipment::{can_equip_item, update_shield_with_bonus};
use domain::math::{calculate_angle, distance};
use domain::models::{
    AlienBehavior, AlienType, AmmoPackKind, InventoryItem, ItemType, LaserAmmoType, Position,
    WeaponArchetype,
};
use domain::movement::{
    calculate_dash_endpoint, calculate_keyboard_movement, can_use_dash, clamp_to_world_bounds,
    is_facing_left,
};
use domain::projectile::{
    EmpTarget, TargetCandidate, calculate_emp_effects, calculate_homing_step,
    calculate_spread_angle, find_nearest_target_in_cone,
};
use domain::repair::{apply_repair, calculate_repair_tick, should_start_repair};
use domain::spawn::{
    determine_alien_type, generate_random_position, is_advanced_alien, validate_spawn_position,
};
use domain::status_effects::{
    ChainLightningCandidate, StatusEffectKind, apply_ammo_status_effect,
    calculate_corrosion_tick_damage, calculate_effective_enemy_speed, find_chain_lightning_targets,
    prune_expired_effects,
};

use crate::components::{
    AbilityCooldowns, AimState, Alien, AlienWander, BaseSafeZone, DashState, FireCooldown, Health,
    HomingRocket, LaserProjectile, LastHitTime, Player, Position2D, Shield, SniperTelegraph,
    StatusEffects,
};
use crate::messages::{
    AlienDestroyedMessage, AlienHitMessage, ChainLightningMessage, DevCommandMessage,
    EmpBurstMessage, MortarExplodedMessage, PlayerDashMessage, PlayerHitMessage, PlayerShotMessage,
    PurchaseAmmoPackMessage, PurchaseItemMessage, PurchaseReactorMessage, RailgunFiredMessage,
    RocketExplodedMessage, ShieldDrainMessage, ThornsArcMessage, ToggleEquipMessage,
    UpgradeItemMessage,
};
use crate::resources::{
    AmmoStock, NextAlienId, PendingAlienRespawns, PlayerInput, PlayerLoadout, PlayerProgression,
    SimPaused, SimRng, SimTickCounter, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

const FLAK_BOLT_COUNT: usize = 5;
const FLAK_SPREAD_DEG: f32 = 25.0;
const FLAK_RANGE_MULT: f32 = 0.65;
const FLAK_DAMAGE_MULT: f32 = 0.45;

const RAILGUN_EXTRA_RANGE: f32 = 80.0;
const RAILGUN_DAMAGE_MULT: f32 = 1.5;
const RAILGUN_RECOIL_PX: f32 = 12.0;

const MORTAR_SPEED_MULT: f32 = 0.75;
const MORTAR_SPLASH_RADIUS: f32 = 120.0;
const MORTAR_SPLASH_DAMAGE_MULT: f32 = 0.5;

const SNIPER_RANGE: f32 = 550.0;
const SNIPER_TELEGRAPH_SECS: f32 = 0.35;
const SNIPER_DAMAGE_MULT: f32 = 1.8;

const JUGGERNAUT_BOLT_DAMAGE_MULT: f32 = 0.75; // 2 parallel bolts = 1.5x total
const JUGGERNAUT_BOLT_OFFSET_PX: f32 = 14.0;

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

    commands.spawn((
        BaseSafeZone,
        Position2D(safe_center),
        Transform::from_xyz(safe_center.x, safe_center.y, -10.0),
    ));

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
        AbilityCooldowns::default(),
    ));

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
        StatusEffects::default(),
        AlienWander {
            heading,
            retarget_timer: 2.0 + rng.next_f32() * 4.0,
        },
    ));
}

/// Run condition: returns `true` when the simulation is not paused by a modal.
#[must_use]
pub fn sim_is_playing(paused: Res<SimPaused>) -> bool {
    !paused.0
}

/// Processes Shop purchases, Hangar equip/unequip & upgrades, and Dev Bar commands.
/// Runs even while [`SimPaused`] is `true` so UI modals respond immediately.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn process_economy_and_loadout_system(
    mut commands: Commands,
    config: Res<WorldConfig>,
    mut progression: ResMut<PlayerProgression>,
    mut loadout: ResMut<PlayerLoadout>,
    mut ammo: ResMut<AmmoStock>,
    mut rng: ResMut<SimRng>,
    mut next_alien_id: ResMut<NextAlienId>,
    mut purchase_item_msgs: MessageReader<PurchaseItemMessage>,
    mut purchase_reactor_msgs: MessageReader<PurchaseReactorMessage>,
    mut purchase_ammo_msgs: MessageReader<PurchaseAmmoPackMessage>,
    mut toggle_equip_msgs: MessageReader<ToggleEquipMessage>,
    mut upgrade_msgs: MessageReader<UpgradeItemMessage>,
    mut dev_msgs: MessageReader<DevCommandMessage>,
    mut player_q: Query<(&Position2D, &mut Health, &mut Shield), With<Player>>,
) {
    let mut loadout_changed = false;

    // 1. Purchase Equipment (auto-equips immediately if slot & Reactor MW allow)
    let catalog = item_catalog();
    for msg in purchase_item_msgs.read() {
        let Some(shop_item) = catalog.iter().find(|i| i.id == msg.item_id) else {
            continue;
        };
        let owned_ids: Vec<String> = loadout.inventory.iter().map(|i| i.id.clone()).collect();
        if !can_purchase_item(progression.credits, shop_item, &owned_ids) {
            continue;
        }
        let Some(remaining) = process_purchase(progression.credits, shop_item.price) else {
            continue;
        };
        progression.credits = remaining;

        let inv_item = InventoryItem::from(shop_item.clone());
        let item_type = inv_item.item_type;
        let item_id = inv_item.id.clone();
        loadout.inventory.push(inv_item);

        // Auto-equip if slot and Reactor MW capacity permit
        if let Some(added) = loadout.inventory.iter().find(|i| i.id == item_id).cloned()
            && can_equip_item(
                &added,
                &loadout.inventory,
                &loadout.equipped_lasers,
                &loadout.equipped_generators,
                MAX_LASER_SLOTS,
                MAX_GENERATOR_SLOTS,
                loadout.max_power_capacity(),
            )
        {
            match item_type {
                ItemType::Laser => loadout.equipped_lasers.push(item_id),
                ItemType::ShieldGenerator | ItemType::SpeedGenerator => {
                    loadout.equipped_generators.push(item_id);
                }
            }
        }
        loadout_changed = true;
    }

    // 2. Purchase Reactor Core Upgrades
    let reactors = reactor_core_catalog();
    for msg in purchase_reactor_msgs.read() {
        let Some(core) = reactors.iter().find(|r| r.id == msg.reactor_id) else {
            continue;
        };
        if loadout.purchased_reactors.contains(&core.id)
            || !can_afford(progression.credits, core.price)
        {
            continue;
        }
        if let Some(remaining) = process_purchase(progression.credits, core.price) {
            progression.credits = remaining;
            loadout.purchased_reactors.push(core.id.clone());
            loadout.reactor_bonus_mw += core.bonus_mw;
            loadout_changed = true;
        }
    }

    // 3. Purchase Repeatable Ammo & Rocket Packs
    for msg in purchase_ammo_msgs.read() {
        if ammo.is_pack_full(msg.pack) {
            continue;
        }
        let pack = ammo_pack_for(msg.pack);
        if let Some(remaining) = process_purchase(progression.credits, pack.price) {
            progression.credits = remaining;
            match msg.pack {
                AmmoPackKind::Plasma => ammo.add(LaserAmmoType::Plasma, pack.amount),
                AmmoPackKind::Cryo => ammo.add(LaserAmmoType::Cryo, pack.amount),
                AmmoPackKind::Acid => ammo.add(LaserAmmoType::Acid, pack.amount),
                AmmoPackKind::Arc => ammo.add(LaserAmmoType::Arc, pack.amount),
                AmmoPackKind::Sab => ammo.add(LaserAmmoType::Sab, pack.amount),
                AmmoPackKind::Rockets => ammo.add_rockets(pack.amount),
            }
        }
    }

    // 4. Toggle Equip / Unequip
    for msg in toggle_equip_msgs.read() {
        if let Some(pos) = loadout
            .equipped_lasers
            .iter()
            .position(|id| id == &msg.item_id)
        {
            loadout.equipped_lasers.remove(pos);
            loadout_changed = true;
            continue;
        }
        if let Some(pos) = loadout
            .equipped_generators
            .iter()
            .position(|id| id == &msg.item_id)
        {
            loadout.equipped_generators.remove(pos);
            loadout_changed = true;
            continue;
        }

        if let Some(item) = loadout
            .inventory
            .iter()
            .find(|i| i.id == msg.item_id)
            .cloned()
            && can_equip_item(
                &item,
                &loadout.inventory,
                &loadout.equipped_lasers,
                &loadout.equipped_generators,
                MAX_LASER_SLOTS,
                MAX_GENERATOR_SLOTS,
                loadout.max_power_capacity(),
            )
        {
            match item.item_type {
                ItemType::Laser => loadout.equipped_lasers.push(item.id),
                ItemType::ShieldGenerator | ItemType::SpeedGenerator => {
                    loadout.equipped_generators.push(item.id);
                }
            }
            loadout_changed = true;
        }
    }

    // 5. Scrap + Credits Upgrade (+15% stats, up to Tier 5)
    for msg in upgrade_msgs.read() {
        let Some(idx) = loadout.inventory.iter().position(|i| i.id == msg.item_id) else {
            continue;
        };
        let current_item = &loadout.inventory[idx];
        if !can_upgrade_item(current_item, progression.credits, progression.scrap) {
            continue;
        }
        let cost = calculate_upgrade_cost(current_item);
        if let Some(upgraded) = calculate_upgraded_item(current_item) {
            progression.credits -= cost.credits;
            progression.scrap -= cost.scrap;
            loadout.inventory[idx] = upgraded;
            loadout_changed = true;
        }
    }

    // Recompute stats & sync Player max shield when loadout changed
    if loadout_changed {
        let old_shield_bonus = loadout.stats.total_shield_bonus;
        loadout.recalculate_stats();
        let new_shield_bonus = loadout.stats.total_shield_bonus;

        if let Ok((_, _, mut player_shield)) = player_q.single_mut() {
            let bonus_delta = (new_shield_bonus - old_shield_bonus).max(0.0);
            let updated = update_shield_with_bonus(
                PLAYER_MAX_SHIELD,
                new_shield_bonus,
                player_shield.current + bonus_delta,
            );
            player_shield.max = updated.max_shield;
            player_shield.current = updated.current_shield;
        }
    }

    // 6. Developer Debug Commands
    for cmd in dev_msgs.read() {
        match *cmd {
            DevCommandMessage::AddResources { credits, scrap } => {
                progression.credits = progression.credits.saturating_add(credits);
                progression.scrap = progression.scrap.saturating_add(scrap);
            }
            DevCommandMessage::RefillAllAmmo => {
                ammo.refill_all();
            }
            DevCommandMessage::FullHeal => {
                if let Ok((_, mut hp, mut shield)) = player_q.single_mut() {
                    hp.current = hp.max;
                    shield.current = shield.max;
                }
            }
            DevCommandMessage::SpawnJuggernautNearPlayer => {
                if let Ok((p_pos, _, _)) = player_q.single() {
                    let candidate = clamp_to_world_bounds(
                        Position::new(p_pos.0.x - 320.0, p_pos.0.y + 120.0),
                        config.world_bounds(),
                    );
                    let spawn_pos = if config.safe_zone_rect().contains(candidate) {
                        Vec2::new(config.safe_zone_x - 220.0, config.safe_zone_y + 200.0)
                    } else {
                        to_bevy_vec2(candidate)
                    };
                    spawn_alien_entity(
                        &mut commands,
                        AlienType::Juggernaut,
                        spawn_pos,
                        &mut next_alien_id,
                        &mut rng,
                    );
                }
            }
        }
    }
}

/// Increments the fixed-step simulation tick counter.
pub fn increment_sim_tick(mut counter: ResMut<SimTickCounter>) {
    counter.ticks += 1;
}

/// Handles WASD keyboard movement and Micro-Warp Dash (300px, 120ms travel, 3s cooldown).
pub fn player_movement_and_dash_system(
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    loadout: Res<PlayerLoadout>,
    mut input: ResMut<PlayerInput>,
    mut dash_messages: MessageWriter<PlayerDashMessage>,
    mut player_q: Query<(&mut Position2D, &mut DashState, &AimState), With<Player>>,
) {
    let Ok((mut pos, mut dash, aim)) = player_q.single_mut() else {
        return;
    };

    let dt = time.delta_secs();
    let now_secs = time.elapsed_secs_f64();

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
            dash.active_timer = (config.dash_duration_secs - dt).max(0.0);
            dash.start = start;
            dash.end = end;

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

    let step_speed =
        config.player_speed_per_60hz * loadout.stats.total_speed_multiplier * (dt * 60.0);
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

/// Applies direct hit damage + elemental effects (Cryo, Acid, Arc Chain Lightning, SAB drain) to an alien.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn apply_player_hit_to_alien(
    target_entity: Entity,
    damage: f32,
    ammo_type: LaserAmmoType,
    player_pos: Vec2,
    player_shield: &mut Shield,
    alien_q: &mut Query<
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
    alien_hit_messages: &mut MessageWriter<AlienHitMessage>,
    chain_messages: &mut MessageWriter<ChainLightningMessage>,
    drain_messages: &mut MessageWriter<ShieldDrainMessage>,
) {
    let ammo_stats = laser_ammo_stats(ammo_type);

    // Snapshot alien positions for Arc Chain Lightning before mutating target
    let chain_candidates: Vec<(Entity, u64, Vec2)> = if ammo_type == LaserAmmoType::Arc {
        alien_q
            .iter()
            .filter(|(_, _, _, hp, _, _)| !is_destroyed(hp.current))
            .map(|(e, a, p, _, _, _)| (e, a.id, p.0))
            .collect()
    } else {
        Vec::new()
    };

    let Ok((entity, alien, pos, mut health, mut shield, mut status)) =
        alien_q.get_mut(target_entity)
    else {
        return;
    };
    if is_destroyed(health.current) {
        return;
    }

    let target_pos = pos.0;
    let target_id = alien.id;

    let (shield_damage, hp_damage) = if ammo_stats.shield_drain {
        let drain = calculate_shield_drain(
            shield.current,
            player_shield.current,
            player_shield.max,
            damage,
        );
        shield.current = drain.remaining_target_shield;
        player_shield.current = drain.new_player_shield;
        if drain.drained_amount > 0.0 {
            drain_messages.write(ShieldDrainMessage {
                from: target_pos,
                to: player_pos,
                amount: drain.drained_amount,
            });
        }
        (drain.drained_amount, 0.0)
    } else {
        let dmg = distribute_damage(damage, shield.current, health.current, SHIELD_DAMAGE_RATIO);
        shield.current = dmg.remaining_shield;
        health.current = dmg.remaining_hp;
        (dmg.shield_damage, dmg.hp_damage)
    };

    apply_ammo_status_effect(&mut status.active, ammo_type);

    alien_hit_messages.write(AlienHitMessage {
        alien_entity: entity,
        alien_id: target_id,
        position: target_pos,
        damage: shield_damage + hp_damage,
        shield_damage,
        hp_damage,
        ammo_type,
    });

    // Arc (X4) Chain Lightning jumps to up to 2 nearby aliens within 300px for 50% damage
    if ammo_type == LaserAmmoType::Arc && !chain_candidates.is_empty() {
        let domain_candidates: Vec<ChainLightningCandidate> = chain_candidates
            .iter()
            .map(|&(_, id, p)| ChainLightningCandidate {
                id,
                position: from_bevy_vec2(p),
            })
            .collect();

        let jumped_ids = find_chain_lightning_targets(
            target_id,
            from_bevy_vec2(target_pos),
            &domain_candidates,
            CHAIN_LIGHTNING_MAX_JUMPS,
            CHAIN_LIGHTNING_RADIUS,
        );

        let chain_damage = damage * CHAIN_LIGHTNING_DAMAGE_FALLOFF;
        let mut prev_pos = target_pos;

        for jump_id in jumped_ids {
            if let Some(&(jump_entity, _, jump_pos)) =
                chain_candidates.iter().find(|&&(_, id, _)| id == jump_id)
                && let Ok((je, ja, jp, mut jhp, mut jsh, _)) = alien_q.get_mut(jump_entity)
                && !is_destroyed(jhp.current)
            {
                let dmg =
                    distribute_damage(chain_damage, jsh.current, jhp.current, SHIELD_DAMAGE_RATIO);
                jsh.current = dmg.remaining_shield;
                jhp.current = dmg.remaining_hp;

                chain_messages.write(ChainLightningMessage {
                    from: prev_pos,
                    to: jump_pos,
                });
                alien_hit_messages.write(AlienHitMessage {
                    alien_entity: je,
                    alien_id: ja.id,
                    position: jp.0,
                    damage: dmg.shield_damage + dmg.hp_damage,
                    shield_damage: dmg.shield_damage,
                    hp_damage: dmg.hp_damage,
                    ammo_type,
                });
                prev_pos = jump_pos;
            }
        }
    }
}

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
            );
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
                        .filter(|(_, _, apos, hp, _, _)| {
                            !is_destroyed(hp.current)
                                && line_segment_intersects_circle(
                                    from_bevy_vec2(origin),
                                    beam_end_domain,
                                    from_bevy_vec2(apos.0),
                                    ALIEN_HIT_RADIUS,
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

    // --- 2. Homing Rocket Salvo (1–3 rockets, 4.0s cooldown) ---
    if input.launch_rockets_pressed {
        input.launch_rockets_pressed = false;
        if abilities.rocket_remaining <= 0.0 {
            let count = ammo.consume_rockets_up_to(3) as usize;
            if count > 0 {
                let spread_rad = 36_f32.to_radians();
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
                abilities.rocket_remaining = config.rocket_cooldown_secs;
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

/// Ticks alien status effects (`Chill`, `Corrode`), prunes expired ones, and applies 1.0s Acid DoT ticks.
pub fn tick_status_effects_system(
    time: Res<Time<Fixed>>,
    mut alien_hit_messages: MessageWriter<AlienHitMessage>,
    mut alien_q: Query<(
        Entity,
        &Alien,
        &Position2D,
        &mut Health,
        &mut Shield,
        &mut StatusEffects,
    )>,
) {
    let dt = time.delta_secs();
    let dt_ms = dt * 1000.0;

    for (entity, alien, pos, mut health, mut shield, mut status) in &mut alien_q {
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

/// Updates alien AI state (chasing, strafing, wandering, safe-zone retreat, Cryo chill slow)
/// and executes tactical enemy attacks (`Sniper` 0.35s telegraph + `1.8x` shot, `Juggernaut` dual bolts).
#[allow(clippy::type_complexity)]
pub fn alien_ai_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    mut rng: ResMut<SimRng>,
    player_q: Query<&Position2D, With<Player>>,
    mut alien_q: Query<
        (
            Entity,
            &mut Alien,
            &mut Position2D,
            &mut FireCooldown,
            &mut AlienWander,
            &StatusEffects,
            Option<&mut SniperTelegraph>,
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

    for (entity, mut alien, mut alien_pos_comp, mut cooldown, mut wander, status, telegraph) in
        &mut alien_q
    {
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
        let slowed_chase_speed = calculate_effective_enemy_speed(stats.chase_speed, &status.active);
        let step_speed = slowed_chase_speed * frame_scale;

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
        if !safe_zone.contains(clamped) {
            alien_pos_comp.0 = to_bevy_vec2(clamped);
        } else {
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

        let updated_alien_pos = from_bevy_vec2(alien_pos_comp.0);
        let effective_range = if alien.alien_type == AlienType::Sniper {
            SNIPER_RANGE
        } else {
            config.shooting_range
        };

        // Handle active Sniper 0.35s charge telegraph
        if let Some(mut tele) = telegraph {
            if player_in_base {
                commands.entity(entity).remove::<SniperTelegraph>();
                continue;
            }
            tele.target_pos = player_pos_comp.0;
            tele.timer -= dt;
            if tele.timer <= 0.0 {
                let shot_angle = calculate_angle(updated_alien_pos, player_pos);
                let spawn_pos =
                    alien_pos_comp.0 + Vec2::new(shot_angle.cos(), shot_angle.sin()) * 24.0;
                commands.spawn((
                    LaserProjectile {
                        owner_is_player: false,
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

        // Standard or tactical enemy firing
        if cooldown.0 <= 0.0
            && should_alien_shoot(
                updated_alien_pos,
                player_pos,
                effective_range,
                player_in_base,
            )
        {
            match alien.alien_type {
                AlienType::Sniper => {
                    commands.entity(entity).insert(SniperTelegraph {
                        target_pos: player_pos_comp.0,
                        timer: SNIPER_TELEGRAPH_SECS,
                    });
                }
                AlienType::Juggernaut => {
                    let shot_angle = calculate_angle(updated_alien_pos, player_pos);
                    let forward = Vec2::new(shot_angle.cos(), shot_angle.sin());
                    let perp = Vec2::new(-forward.y, forward.x);
                    for sign in [-1.0_f32, 1.0_f32] {
                        let spawn_pos = alien_pos_comp.0
                            + forward * 28.0
                            + perp * (JUGGERNAUT_BOLT_OFFSET_PX * sign);
                        commands.spawn((
                            LaserProjectile {
                                owner_is_player: false,
                                ammo_type: LaserAmmoType::Sab,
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
                AlienType::Swarmer | AlienType::Skirmisher => {
                    let shot_angle = calculate_angle(updated_alien_pos, player_pos);
                    let spawn_pos =
                        alien_pos_comp.0 + Vec2::new(shot_angle.cos(), shot_angle.sin()) * 24.0;
                    commands.spawn((
                        LaserProjectile {
                            owner_is_player: false,
                            ammo_type: LaserAmmoType::Acid,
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

/// Regenerates player HP and shield after `effective_regen_delay_ms` has elapsed since `LastHitTime`.
pub fn player_auto_repair_system(
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    loadout: Res<PlayerLoadout>,
    mut player_q: Query<(&mut Health, &mut Shield, &LastHitTime), With<Player>>,
) {
    let Ok((mut health, mut shield, last_hit)) = player_q.single_mut() else {
        return;
    };

    let dt = time.delta_secs();
    let now_ms = (time.elapsed_secs_f64() * 1000.0) as f32;
    let last_hit_ms = (last_hit.0 * 1000.0) as f32;
    let delay_ms = loadout.stats.effective_regen_delay_ms;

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
