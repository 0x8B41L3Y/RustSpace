//! Player primary weapons (Pulse, Flak, Railgun, Mortar) and secondary abilities (Rockets, EMP).

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::{
    calculate_ammo_consumption, calculate_projectile_endpoint, calculate_total_damage, can_shoot,
    is_destroyed, line_segment_intersects_circle,
};
use domain::config::laser_ammo_stats;
use domain::models::{Faction, LaserAmmoType, Position, WeaponEmitterId};
use domain::movement::clamp_to_world_bounds;
use domain::projectile::{EmpTarget, calculate_emp_effects, calculate_spread_angle};
use domain::quests::QuestId;

use crate::components::{
    AbilityCooldowns, AimState, Boss, FireCooldown, HomingRocket, LaserProjectile, Player,
    Position2D, SectorScoped, StrongholdCore,
};
use crate::messages::{AlienHitMessage, EmpBurstMessage, PlayerShotMessage, RailgunFiredMessage};
use crate::resources::{
    AmmoStock, ConquestState, PlayerInput, PlayerLoadout, SpatialIndex, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::combat::{
    CombatHitContext, CombatHitMessages, CombatHitParams, CombatHitScratch, CombatantHitQuery,
    apply_combat_hit,
};
use super::quests::QuestTracker;

/// Grouped weapon/ability VFX message writers for `player_weapons_and_abilities_system`.
#[derive(SystemParam)]
pub struct WeaponAbilityMessages<'w> {
    shot: MessageWriter<'w, PlayerShotMessage>,
    railgun: MessageWriter<'w, RailgunFiredMessage>,
    emp: MessageWriter<'w, EmpBurstMessage>,
}

#[derive(SystemParam)]
pub struct WeaponAbilityResources<'w> {
    time: Res<'w, Time<Fixed>>,
    config: Res<'w, WorldConfig>,
    loadout: Res<'w, PlayerLoadout>,
    conquest_state: Res<'w, ConquestState>,
    spatial_index: Res<'w, SpatialIndex>,
    input: ResMut<'w, PlayerInput>,
    ammo: ResMut<'w, AmmoStock>,
    weapon_msgs: WeaponAbilityMessages<'w>,
}

type PlayerWeaponMetaQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static AimState,
        &'static mut FireCooldown,
        &'static mut AbilityCooldowns,
    ),
    With<Player>,
>;

type PlayerPosMutQuery<'w, 's> = Query<'w, 's, &'static mut Position2D, With<Player>>;

/// Handles all 4 primary weapon archetypes (`Pulse`, `Flak`, `Railgun`, `Mortar`),
/// plus Homing Rocket Salvo (`4.0s` cooldown) and EMP Shockwave (`8.0s` cooldown).
pub fn player_weapons_and_abilities_system(
    mut commands: Commands,
    res: WeaponAbilityResources,
    mut hit_msgs: CombatHitMessages,
    mut quest: QuestTracker,
    mut player_meta_q: PlayerWeaponMetaQuery,
    mut pos_and_combatants: ParamSet<(PlayerPosMutQuery, CombatantHitQuery)>,
    mut hit_scratch: Local<CombatHitScratch>,
) {
    let WeaponAbilityResources {
        time,
        config,
        loadout,
        conquest_state,
        spatial_index,
        mut input,
        mut ammo,
        mut weapon_msgs,
    } = res;
    let Ok((player_entity, aim, mut cooldown, mut abilities)) = player_meta_q.single_mut() else {
        return;
    };
    let Some(mut player_pos) = pos_and_combatants.p0().single().ok().map(|p| p.0) else {
        return;
    };

    let dt = time.delta_secs();
    let now_secs = time.elapsed_secs_f64();
    cooldown.0 = (cooldown.0 - dt).max(0.0);
    abilities.rocket_remaining = (abilities.rocket_remaining - dt).max(0.0);
    abilities.emp_remaining = (abilities.emp_remaining - dt).max(0.0);

    // --- 1. Primary Weapon Fire (Pulse / Flak / Mortar / Railgun) ---
    if input.fire_primary && cooldown.0 <= 0.0 {
        let selected = input.selected_ammo;
        let cost = calculate_ammo_consumption(loadout.stats.ammo_consumption as usize);
        if can_shoot(ammo.quantity(selected), cost) && ammo.consume(selected, cost) {
            let stats = laser_ammo_stats(selected);
            let base_dmg = calculate_total_damage(
                config.base_player_damage,
                stats.damage_multiplier,
                loadout.stats.total_damage_bonus,
            ) * loadout.weapon_damage_mult()
                * conquest_state.flagship_damage_mult();
            let emitter = loadout.active_weapon_emitter;
            let emitter_def = loadout.active_emitter_def();

            let origin = player_pos + Vec2::new(aim.angle.cos(), aim.angle.sin()) * 24.0;

            match emitter {
                WeaponEmitterId::Pulse => {
                    commands.spawn((
                        SectorScoped,
                        LaserProjectile {
                            faction: Faction::Player,
                            owner_entity: Some(player_entity),
                            ammo_type: selected,
                            angle: aim.angle,
                            speed: config.laser_speed * emitter_def.speed_mult,
                            traveled: 0.0,
                            max_range: config.shooting_range * emitter_def.range_mult,
                            damage: base_dmg * emitter_def.damage_mult,
                            is_mortar: false,
                            splash_radius: 0.0,
                        },
                        Position2D(origin),
                        Transform::from_xyz(origin.x, origin.y, 8.0)
                            .with_rotation(Quat::from_rotation_z(aim.angle)),
                    ));
                }
                WeaponEmitterId::Flak => {
                    let spread_rad = emitter_def.spread_deg.to_radians();
                    for i in 0..emitter_def.bolt_count {
                        let angle = calculate_spread_angle(
                            aim.angle,
                            i,
                            emitter_def.bolt_count,
                            spread_rad,
                        );
                        commands.spawn((
                            SectorScoped,
                            LaserProjectile {
                                faction: Faction::Player,
                                owner_entity: Some(player_entity),
                                ammo_type: selected,
                                angle,
                                speed: config.laser_speed * emitter_def.speed_mult,
                                traveled: 0.0,
                                max_range: config.shooting_range * emitter_def.range_mult,
                                damage: base_dmg * emitter_def.damage_mult,
                                is_mortar: false,
                                splash_radius: 0.0,
                            },
                            Position2D(origin),
                            Transform::from_xyz(origin.x, origin.y, 8.0)
                                .with_rotation(Quat::from_rotation_z(angle)),
                        ));
                    }
                }
                WeaponEmitterId::Railgun => {
                    let beam_range =
                        config.shooting_range * emitter_def.range_mult + emitter_def.extra_range_px;
                    let beam_end_domain = calculate_projectile_endpoint(
                        from_bevy_vec2(origin),
                        aim.angle,
                        beam_range,
                    );
                    let beam_end = to_bevy_vec2(beam_end_domain);
                    let rail_dmg = base_dmg * emitter_def.damage_mult;

                    // Query SpatialIndex along the piercing beam segment and filter to hostile hits
                    spatial_index.query_segment(origin, beam_end, 0.0, &mut hit_scratch.nearby);

                    let mut combatants_q = pos_and_combatants.p1();
                    let hit_entities: Vec<Entity> = hit_scratch
                        .nearby
                        .iter()
                        .copied()
                        .filter(|&cand| {
                            combatants_q.get(cand).is_ok_and(
                                |(
                                    _,
                                    c,
                                    cpos,
                                    hp,
                                    _,
                                    _,
                                    _,
                                    _,
                                    _,
                                    _,
                                    _,
                                    boss,
                                    _,
                                    (sh_core, _, _),
                                )| {
                                    c.is_targetable
                                        && !is_destroyed(hp.current)
                                        && !boss.is_some_and(Boss::is_invulnerable)
                                        && !sh_core.is_some_and(StrongholdCore::is_invulnerable)
                                        && Faction::Player.is_hostile_to(c.faction)
                                        && line_segment_intersects_circle(
                                            from_bevy_vec2(origin),
                                            beam_end_domain,
                                            from_bevy_vec2(cpos.0),
                                            c.hit_radius,
                                        )
                                },
                            )
                        })
                        .collect();

                    let hit_ctx = CombatHitContext {
                        now_secs,
                        config: &config,
                        player_shield_damage_ratio: loadout.shield_damage_ratio(),
                        player_thorns_ratio: loadout.thorns_damage_ratio(),
                        spatial_index: &spatial_index,
                    };
                    for target_entity in hit_entities {
                        if apply_combat_hit(
                            CombatHitParams {
                                attacker_faction: Faction::Player,
                                owner_entity: Some(player_entity),
                                target_entity,
                                hit_origin: Some(player_pos),
                                damage: rail_dmg,
                                ammo_type: selected,
                            },
                            &hit_ctx,
                            &mut combatants_q,
                            &mut hit_msgs,
                            &mut hit_scratch,
                        ) && selected != LaserAmmoType::Plasma
                        {
                            quest.complete(QuestId::ElementalAmmo);
                        }
                    }

                    // Apply backward recoil, clamped to world bounds
                    let recoil_pos = clamp_to_world_bounds(
                        Position::new(
                            player_pos.x - aim.angle.cos() * emitter_def.recoil_px,
                            player_pos.y - aim.angle.sin() * emitter_def.recoil_px,
                        ),
                        config.world_bounds(),
                    );
                    player_pos = to_bevy_vec2(recoil_pos);
                    if let Ok(mut p_pos) = pos_and_combatants.p0().single_mut() {
                        p_pos.0 = player_pos;
                    }

                    weapon_msgs.railgun.write(RailgunFiredMessage {
                        start: origin,
                        end: beam_end,
                    });
                }
                WeaponEmitterId::Mortar => {
                    commands.spawn((
                        SectorScoped,
                        LaserProjectile {
                            faction: Faction::Player,
                            owner_entity: Some(player_entity),
                            ammo_type: selected,
                            angle: aim.angle,
                            speed: config.laser_speed * emitter_def.speed_mult,
                            traveled: 0.0,
                            max_range: config.shooting_range * emitter_def.range_mult,
                            damage: base_dmg * emitter_def.damage_mult,
                            is_mortar: true,
                            splash_radius: emitter_def.splash_radius,
                        },
                        Position2D(origin),
                        Transform::from_xyz(origin.x, origin.y, 8.0)
                            .with_rotation(Quat::from_rotation_z(aim.angle)),
                    ));
                }
            }

            cooldown.0 = config.player_shoot_delay_secs * emitter_def.cooldown_mult;
            weapon_msgs.shot.write(PlayerShotMessage {
                origin,
                angle: aim.angle,
                ammo_type: selected,
            });
            quest.mark_sub_step(QuestId::FlightCheck, 0);
        }
    }

    // --- 2. Homing Rocket Salvo (manual input OR Auto-Rocket CPU while firing outside Safe Zone) ---
    let manual_rocket_launch = input.launch_rockets_pressed;
    if input.launch_rockets_pressed {
        input.launch_rockets_pressed = false;
    }
    let auto_rocket_launch = loadout.auto_rocket_cpu_unlocked
        && loadout.auto_rocket_cpu_enabled
        && input.fire_primary
        && !config.is_in_safe_zone(from_bevy_vec2(player_pos));
    if (manual_rocket_launch || auto_rocket_launch) && abilities.rocket_remaining <= 0.0 {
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
                let spawn_pos = player_pos + Vec2::new(angle.cos(), angle.sin()) * 22.0;
                commands.spawn((
                    SectorScoped,
                    HomingRocket {
                        faction: Faction::Player,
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
            if manual_rocket_launch {
                quest.mark_sub_step(QuestId::FlightCheck, 1);
            }
        }
    }

    // --- 3. EMP Shockwave (8.0s cooldown, 450px radius, 35% shield strip) ---
    if input.emp_pressed {
        input.emp_pressed = false;
        if abilities.emp_remaining <= 0.0 {
            spatial_index.query_radius(player_pos, config.emp_radius, &mut hit_scratch.nearby);

            let mut combatants_q = pos_and_combatants.p1();
            let targets: Vec<EmpTarget> = hit_scratch
                .nearby
                .iter()
                .copied()
                .filter_map(|cand| {
                    let (_, c, cpos, hp, sh, _, _, _, _, _, _, boss, _, (sh_core, _, _)) =
                        combatants_q.get(cand).ok()?;
                    if c.is_targetable
                        && !is_destroyed(hp.current)
                        && !boss.is_some_and(Boss::is_invulnerable)
                        && !sh_core.is_some_and(StrongholdCore::is_invulnerable)
                        && Faction::Player.is_hostile_to(c.faction)
                    {
                        Some(EmpTarget {
                            id: cand.to_bits(),
                            position: from_bevy_vec2(cpos.0),
                            shield: sh.current,
                        })
                    } else {
                        None
                    }
                })
                .collect();

            let effects = calculate_emp_effects(
                from_bevy_vec2(player_pos),
                config.emp_radius,
                config.emp_strip_ratio,
                &targets,
            );

            let mut stripped_any_hostile = false;
            for effect in effects {
                let target_entity = Entity::from_bits(effect.id);
                if let Ok((
                    entity,
                    _,
                    pos,
                    _,
                    mut shield,
                    _,
                    _,
                    _,
                    alien,
                    _,
                    mut dmg_timer,
                    boss,
                    pylon,
                    (sh_core, sh_pylon, sh_turret),
                )) = combatants_q.get_mut(target_entity)
                {
                    shield.current = effect.remaining_shield;
                    if effect.shield_stripped > 0.0 {
                        stripped_any_hostile = true;
                        if let Some(ref mut timer) = dmg_timer {
                            timer.secs_since_damage = 0.0;
                        }
                        if let Some(id) = alien
                            .map(|a| a.id)
                            .or_else(|| boss.map(|b| b.id))
                            .or_else(|| pylon.map(|_| entity.to_bits()))
                            .or_else(|| sh_core.map(|_| entity.to_bits()))
                            .or_else(|| sh_pylon.map(|_| entity.to_bits()))
                            .or_else(|| sh_turret.map(|_| entity.to_bits()))
                        {
                            hit_msgs.alien_hit.write(AlienHitMessage {
                                alien_entity: entity,
                                alien_id: id,
                                position: pos.0,
                                hit_origin: Some(player_pos),
                                damage: effect.shield_stripped,
                                shield_damage: effect.shield_stripped,
                                hp_damage: 0.0,
                                ammo_type: LaserAmmoType::Arc,
                            });
                        }
                    }
                }
            }

            abilities.emp_remaining = config.emp_cooldown_secs;
            if stripped_any_hostile {
                quest.complete(QuestId::EmpShockwave);
            }
            weapon_msgs.emp.write(EmpBurstMessage {
                pos: player_pos,
                radius: config.emp_radius,
            });
        }
    }
}
