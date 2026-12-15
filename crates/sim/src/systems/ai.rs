//! Alien status effects, tactical AI movement/firing, per-archetype telegraphs,
//! coordinated squad aggro/respawns, and heading updates.

use std::f32::consts::TAU;

use bevy::prelude::*;
use domain::ai::{
    JUGGERNAUT_BARRAGE_BOLT_COUNT, JUGGERNAUT_BARRAGE_CADENCE, JUGGERNAUT_BARRAGE_SPREAD_RAD,
    JUGGERNAUT_BARRAGE_TELEGRAPH_SECS, SKIRMISHER_FAN_BOLT_COUNT, SKIRMISHER_FAN_SPREAD_RAD,
    SNIPER_DAMAGE_MULT, SNIPER_RANGE, SNIPER_TELEGRAPH_TOTAL_SECS, SWARMER_LUNGE_BURST_SECS,
    SWARMER_LUNGE_SPEED_MULT, SWARMER_LUNGE_TELEGRAPH_SECS, SWARMER_LUNGE_TRIGGER_RANGE,
    SWARMER_SNAP_BURST_SPREAD_RAD, alien_fire_cooldown_secs, calculate_chase_velocity,
    calculate_strafe_velocity, determine_alien_behavior, is_sniper_telegraph_locked,
    should_alien_shoot,
};
use domain::boss::clamp_boss_phase_hp;
use domain::combat::{distribute_damage, is_destroyed};
use domain::config::{SHIELD_DAMAGE_RATIO, alien_stats};
use domain::defense::WARP_CORE_POSITION;
use domain::math::calculate_angle;
use domain::models::{AlienBehavior, AlienType, Faction, LaserAmmoType, Position};
use domain::movement::clamp_to_world_bounds;
use domain::projectile::calculate_spread_angle;
use domain::sector::{SectorId, determine_sector_alien_type_with_caps, sector_definition};
use domain::spawn::{
    SQUAD_SHARED_AGGRO_RANGE, calculate_squad_member_offset, choose_sector_squad,
    is_advanced_alien, sector_uses_squads,
};
use domain::status_effects::{
    StatusEffectKind, calculate_corrosion_tick_damage, calculate_effective_enemy_speed,
    prune_expired_effects,
};
use domain::stronghold::sector_ambient_respawn_delay_mult;

use crate::components::{
    Alien, AlienDefenseTurret, AlienWander, Boss, BossShieldPylon, CombatDamageTimer, Combatant,
    FireCooldown, Health, JuggernautBarrage, LaserProjectile, Position2D, RaiderTarget,
    SectorScoped, Shield, ShieldTether, SniperTelegraph, SquadMember, StatusEffects,
    StrongholdCore, StrongholdShieldPylon, SwarmerLunge,
};
use crate::messages::{AlienHitMessage, TelegraphCueKind, TelegraphCueMessage};
use crate::resources::{
    ActiveSector, ConquestState, NextAlienId, NextSquadId, PendingAlienRespawns, SimRng,
    SpatialIndex, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::{pick_valid_alien_spawn, spawn_alien_entity};

const JUGGERNAUT_BOLT_DAMAGE_MULT: f32 = 0.75;
const JUGGERNAUT_BOLT_OFFSET_PX: f32 = 14.0;
const JUGGERNAUT_BARRAGE_BOLT_DAMAGE_MULT: f32 = 0.70;
const SKIRMISHER_FAN_BOLT_DAMAGE_MULT: f32 = 0.60;
const SWARMER_SNAP_BOLT_DAMAGE_MULT: f32 = 0.65;
const FRONTIER_BAY_DAMAGE_SCALE: f32 = 0.75;
const SQUAD_AGGRO_DAMAGE_MEMORY_SECS: f32 = 2.0;

#[allow(clippy::type_complexity)]
type StatusEffectsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Position2D,
        &'static mut Health,
        &'static mut Shield,
        &'static mut StatusEffects,
        Option<&'static mut CombatDamageTimer>,
        Option<&'static Alien>,
        Option<&'static Boss>,
        Option<&'static BossShieldPylon>,
        (
            Option<&'static StrongholdCore>,
            Option<&'static StrongholdShieldPylon>,
            Option<&'static AlienDefenseTurret>,
        ),
    ),
>;

/// Ticks status effects (`Chill`, `Corrode`) across aliens, bosses, shield pylons, and stronghold
/// structures, pruning expired effects and applying 1.0s Acid DoT ticks (respecting Boss/Core
/// invulnerability and Boss phase burst clamping).
pub fn tick_status_effects_system(
    time: Res<Time<Fixed>>,
    mut alien_hit_messages: MessageWriter<AlienHitMessage>,
    mut entities_q: StatusEffectsQuery,
) {
    let dt = time.delta_secs();
    let dt_ms = dt * 1000.0;

    for (
        entity,
        pos,
        mut health,
        mut shield,
        mut status,
        mut dmg_timer,
        alien,
        boss,
        pylon,
        (sh_core, sh_pylon, sh_turret),
    ) in &mut entities_q
    {
        if status.active.is_empty() || is_destroyed(health.current) {
            status.corrosion_tick_timer = 0.0;
            continue;
        }

        let invulnerable = boss.is_some_and(Boss::is_invulnerable)
            || sh_core.is_some_and(StrongholdCore::is_invulnerable);
        let has_corrode = status
            .active
            .iter()
            .any(|e| e.kind == StatusEffectKind::Corrode && e.remaining_ms > 0.0);

        if has_corrode && !invulnerable {
            status.corrosion_tick_timer += dt;
            if status.corrosion_tick_timer >= 1.0 {
                status.corrosion_tick_timer -= 1.0;
                let dot = calculate_corrosion_tick_damage(&status.active, 1.0);
                if dot > 0.0 {
                    let dmg =
                        distribute_damage(dot, shield.current, health.current, SHIELD_DAMAGE_RATIO);
                    let final_hp = if let Some(b) = boss {
                        clamp_boss_phase_hp(
                            dmg.remaining_hp,
                            health.max,
                            b.phase,
                            b.lockdown_completed,
                        )
                    } else {
                        dmg.remaining_hp
                    };
                    let hp_delta = (health.current - final_hp).max(0.0);
                    shield.current = dmg.remaining_shield;
                    health.current = final_hp;

                    if (dmg.shield_damage > 0.0 || hp_delta > 0.0)
                        && let Some(ref mut timer) = dmg_timer
                    {
                        timer.secs_since_damage = 0.0;
                    }

                    let hit_id = alien
                        .map(|a| a.id)
                        .or_else(|| boss.map(|b| b.id))
                        .or_else(|| pylon.map(|_| entity.to_bits()))
                        .or_else(|| sh_core.map(|_| entity.to_bits()))
                        .or_else(|| sh_pylon.map(|_| entity.to_bits()))
                        .or_else(|| sh_turret.map(|_| entity.to_bits()));

                    if let Some(alien_id) = hit_id {
                        alien_hit_messages.write(AlienHitMessage {
                            alien_entity: entity,
                            alien_id,
                            position: pos.0,
                            damage: dmg.shield_damage + hp_delta,
                            shield_damage: dmg.shield_damage,
                            hp_damage: hp_delta,
                            ammo_type: LaserAmmoType::Acid,
                        });
                    }
                }
            }
        } else {
            status.corrosion_tick_timer = 0.0;
        }

        prune_expired_effects(&mut status.active, dt_ms);
    }
}

/// Reusable scratch buffers eliminating 60 Hz heap allocations in [`alien_ai_system`].
#[derive(Default)]
pub struct AlienAiScratch {
    candidates: Vec<Entity>,
    squad_alerts: Vec<(u64, Vec2, Vec2)>,
    squad_heavies: Vec<(u64, Vec2)>,
}

impl AlienAiScratch {
    fn clear_for_tick(&mut self) {
        self.candidates.clear();
        self.squad_alerts.clear();
        self.squad_heavies.clear();
    }
}

type AlienAiTargetQuery<'w, 's> =
    Query<'w, 's, (&'static Combatant, &'static Position2D, &'static Health), Without<Alien>>;

type AlienAiEntityQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Combatant,
        &'static mut Alien,
        &'static mut Position2D,
        &'static Health,
        &'static mut FireCooldown,
        &'static mut AlienWander,
        &'static StatusEffects,
        Option<&'static CombatDamageTimer>,
        Option<&'static SquadMember>,
        Option<&'static ShieldTether>,
        Option<&'static mut SniperTelegraph>,
        Option<&'static mut SwarmerLunge>,
        Option<&'static mut JuggernautBarrage>,
        Option<&'static RaiderTarget>,
    ),
    With<Alien>,
>;

#[allow(clippy::too_many_arguments)]
fn find_nearest_hostile_target(
    origin: Vec2,
    faction: Faction,
    radius: f32,
    active_safe_zone: Option<domain::Rect>,
    spatial_index: &SpatialIndex,
    target_q: &AlienAiTargetQuery,
    candidates: &mut Vec<Entity>,
) -> Option<Vec2> {
    spatial_index.query_radius(origin, radius, candidates);
    candidates
        .iter()
        .filter_map(|&cand_entity| {
            let (cand_c, cand_pos, cand_hp) = target_q.get(cand_entity).ok()?;
            if !cand_c.is_targetable
                || is_destroyed(cand_hp.current)
                || !faction.is_hostile_to(cand_c.faction)
            {
                return None;
            }
            if cand_c.faction == Faction::Player
                && active_safe_zone.is_some_and(|sz| sz.contains(from_bevy_vec2(cand_pos.0)))
            {
                return None;
            }
            let d_sq = cand_pos.0.distance_squared(origin);
            if d_sq <= radius * radius {
                Some((cand_pos.0, d_sq))
            } else {
                None
            }
        })
        .min_by(|(_, da), (_, db)| da.total_cmp(db))
        .map(|(p, _)| p)
}

#[allow(clippy::too_many_arguments)]
fn spawn_enemy_bolt(
    commands: &mut Commands,
    faction: Faction,
    owner: Entity,
    pos: Vec2,
    angle: f32,
    speed: f32,
    max_range: f32,
    damage: f32,
) {
    commands.spawn((
        SectorScoped,
        LaserProjectile {
            faction,
            owner_entity: Some(owner),
            ammo_type: LaserAmmoType::Plasma,
            angle,
            speed,
            traveled: 0.0,
            max_range,
            damage,
            is_mortar: false,
            splash_radius: 0.0,
        },
        Position2D(pos),
        Transform::from_xyz(pos.x, pos.y, 8.0).with_rotation(Quat::from_rotation_z(angle)),
    ));
}

/// Updates alien AI state (chasing, strafing, wandering, safe-zone retreat, Cryo chill slow, heading),
/// propagates `900px` shared squad aggro, fixes `AegisWeaver` double-movement when tethered, and executes
/// per-archetype telegraphed attacks.
#[allow(clippy::too_many_arguments)]
pub fn alien_ai_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    spatial_index: Res<SpatialIndex>,
    mut rng: ResMut<SimRng>,
    mut telegraph_msgs: MessageWriter<TelegraphCueMessage>,
    target_q: AlienAiTargetQuery,
    mut alien_q: AlienAiEntityQuery,
    mut scratch: Local<AlienAiScratch>,
) {
    let dt = time.delta_secs();
    let frame_scale = dt * 60.0;
    let active_safe_zone = config.active_safe_zone();
    let bounds = config.world_bounds();
    let search_radius = config
        .alien_detection_range
        .max(SNIPER_RANGE)
        .max(config.shooting_range);
    let is_frontier = active_sector.current == SectorId::FrontierBay;

    scratch.clear_for_tick();
    let scratch = &mut *scratch;

    // Pass 1 (read-only): gather shared squad aggro alerts and squad heavy anchors
    for (_, combatant, alien, pos, hp, _, _, _, dmg_timer, squad_opt, ..) in alien_q.iter() {
        if is_destroyed(hp.current) {
            continue;
        }
        let Some(squad) = squad_opt else {
            continue;
        };
        if matches!(
            alien.alien_type,
            AlienType::Juggernaut | AlienType::HiveCarrier
        ) {
            scratch.squad_heavies.push((squad.squad_id, pos.0));
        }

        let recently_hit =
            dmg_timer.is_some_and(|t| t.secs_since_damage <= SQUAD_AGGRO_DAMAGE_MEMORY_SECS);
        let probe_radius = if recently_hit {
            search_radius.max(1_050.0)
        } else {
            search_radius
        };
        if let Some(target_pos) = find_nearest_hostile_target(
            pos.0,
            combatant.faction,
            probe_radius,
            active_safe_zone,
            &spatial_index,
            &target_q,
            &mut scratch.candidates,
        ) {
            scratch
                .squad_alerts
                .push((squad.squad_id, pos.0, target_pos));
        }
    }

    // Pass 2: movement, telegraphs, and per-archetype attacks
    for (
        entity,
        alien_combatant,
        mut alien,
        mut alien_pos_comp,
        hp,
        mut cooldown,
        mut wander,
        status,
        dmg_timer,
        squad_opt,
        shield_tether,
        telegraph,
        swarmer_lunge,
        mut jugg_barrage,
        raider_target,
    ) in &mut alien_q
    {
        if is_destroyed(hp.current) {
            continue;
        }
        cooldown.0 = (cooldown.0 - dt).max(0.0);

        let alien_pos = from_bevy_vec2(alien_pos_comp.0);
        let recently_hit =
            dmg_timer.is_some_and(|t| t.secs_since_damage <= SQUAD_AGGRO_DAMAGE_MEMORY_SECS);
        let direct_radius = if recently_hit {
            search_radius.max(1_050.0)
        } else {
            search_radius
        };

        let mut nearest_target = find_nearest_hostile_target(
            alien_pos_comp.0,
            alien_combatant.faction,
            direct_radius,
            active_safe_zone,
            &spatial_index,
            &target_q,
            &mut scratch.candidates,
        );

        let mut alerted_by_squad = false;
        if nearest_target.is_none()
            && let Some(squad) = squad_opt
        {
            let mut best_sq: Option<(Vec2, f32)> = None;
            for &(sq_id, mate_pos, target_pos) in &scratch.squad_alerts {
                if sq_id == squad.squad_id
                    && alien_pos_comp.0.distance_squared(mate_pos)
                        <= SQUAD_SHARED_AGGRO_RANGE * SQUAD_SHARED_AGGRO_RANGE
                {
                    let d_sq = alien_pos_comp.0.distance_squared(target_pos);
                    if best_sq.is_none_or(|(_, b_sq)| d_sq < b_sq) {
                        best_sq = Some((target_pos, d_sq));
                    }
                }
            }
            if let Some((t_pos, _)) = best_sq {
                nearest_target = Some(t_pos);
                alerted_by_squad = true;
            }
        }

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
            if marching_to_core
                || alerted_by_squad
                || recently_hit
                || active_sector.current == SectorId::DefenseGate
            {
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

        // Fix AegisWeaver double-movement: when actively tethered, npc_roles::aegis_weaver_support_system
        // handles its orbital step.
        let weaver_handled_elsewhere =
            alien.alien_type == AlienType::AegisWeaver && shield_tether.is_some();

        // Check active Swarmer lunge movement override
        let lunge_active_info = swarmer_lunge
            .as_ref()
            .map(|l| (l.telegraph_timer > 0.0, l.lunge_timer > 0.0, l.lunge_angle));

        if !weaver_handled_elsewhere {
            let next_pos = if let Some((charging, lunging, lunge_angle)) = lunge_active_info {
                if lunging {
                    let lunge_step = step_speed * SWARMER_LUNGE_SPEED_MULT;
                    Position::new(
                        alien_pos.x + lunge_angle.cos() * lunge_step,
                        alien_pos.y + lunge_angle.sin() * lunge_step,
                    )
                } else if charging {
                    let slow_step = step_speed * 0.20;
                    Position::new(
                        alien_pos.x + lunge_angle.cos() * slow_step,
                        alien_pos.y + lunge_angle.sin() * slow_step,
                    )
                } else {
                    alien_pos
                }
            } else if alien.alien_type == AlienType::AegisWeaver
                && let Some(squad) = squad_opt
                && let Some(&(_, heavy_pos)) = scratch.squad_heavies.iter().find(|&&(sq, hp)| {
                    sq == squad.squad_id
                        && alien_pos_comp.0.distance_squared(hp)
                            <= SQUAD_SHARED_AGGRO_RANGE * SQUAD_SHARED_AGGRO_RANGE
                })
            {
                // Untethered squad AegisWeaver stays near its squad's Juggernaut/Carrier
                let vel = calculate_strafe_velocity(
                    alien_pos,
                    from_bevy_vec2(heavy_pos),
                    155.0,
                    step_speed,
                    alien.orbit_direction,
                    30.0,
                );
                Position::new(alien_pos.x + vel.dx, alien_pos.y + vel.dy)
            } else {
                match (alien.behavior, nearest_target) {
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
        let frontier_dmg_scale = if is_frontier
            && matches!(
                alien.alien_type,
                AlienType::Swarmer | AlienType::Skirmisher | AlienType::Sapper
            ) {
            FRONTIER_BAY_DAMAGE_SCALE
        } else {
            1.0
        };

        // 1. Handle active Sniper 0.75s telegraph (0.50s tracking + 0.25s locked aim)
        if let Some(mut tele) = telegraph {
            let Some(target_pos_bevy) = nearest_target else {
                commands.entity(entity).remove::<SniperTelegraph>();
                continue;
            };
            tele.timer -= dt;
            if !tele.locked {
                if is_sniper_telegraph_locked(tele.timer) {
                    tele.locked = true;
                    tele.target_pos = alien_pos_comp.0
                        + Vec2::new(tele.locked_angle.cos(), tele.locked_angle.sin())
                            * SNIPER_RANGE;
                    telegraph_msgs.write(TelegraphCueMessage {
                        kind: TelegraphCueKind::SniperLock,
                        pos: alien_pos_comp.0,
                    });
                } else {
                    tele.target_pos = target_pos_bevy;
                    tele.locked_angle =
                        calculate_angle(updated_alien_pos, from_bevy_vec2(target_pos_bevy));
                }
            }
            if tele.timer <= 0.0 {
                let shot_angle = tele.locked_angle;
                let spawn_pos =
                    alien_pos_comp.0 + Vec2::new(shot_angle.cos(), shot_angle.sin()) * 24.0;
                spawn_enemy_bolt(
                    &mut commands,
                    alien_combatant.faction,
                    entity,
                    spawn_pos,
                    shot_angle,
                    config.laser_speed * 1.25,
                    SNIPER_RANGE * 1.15,
                    config.alien_damage * SNIPER_DAMAGE_MULT,
                );
                cooldown.0 = alien_fire_cooldown_secs(AlienType::Sniper, active_sector.current);
                commands.entity(entity).remove::<SniperTelegraph>();
            }
            continue;
        }

        // 2. Handle active Swarmer 0.40s lunge telegraph + burst dash + 2-shot snap burst
        if let Some(mut lunge) = swarmer_lunge {
            if lunge.telegraph_timer > 0.0 {
                if let Some(t_pos) = nearest_target {
                    lunge.target_pos = t_pos;
                    lunge.lunge_angle = calculate_angle(updated_alien_pos, from_bevy_vec2(t_pos));
                }
                lunge.telegraph_timer = (lunge.telegraph_timer - dt).max(0.0);
                if lunge.telegraph_timer <= 0.0 {
                    lunge.lunge_timer = SWARMER_LUNGE_BURST_SECS;
                }
            } else if lunge.lunge_timer > 0.0 {
                lunge.lunge_timer = (lunge.lunge_timer - dt).max(0.0);
                if !lunge.fired_burst && lunge.lunge_timer <= SWARMER_LUNGE_BURST_SECS * 0.65 {
                    let shot_angle = nearest_target.map_or(lunge.lunge_angle, |t| {
                        calculate_angle(updated_alien_pos, from_bevy_vec2(t))
                    });
                    for i in 0..2 {
                        let angle =
                            calculate_spread_angle(shot_angle, i, 2, SWARMER_SNAP_BURST_SPREAD_RAD);
                        let spawn_pos =
                            alien_pos_comp.0 + Vec2::new(angle.cos(), angle.sin()) * 20.0;
                        spawn_enemy_bolt(
                            &mut commands,
                            alien_combatant.faction,
                            entity,
                            spawn_pos,
                            angle,
                            config.laser_speed * 0.85,
                            config.shooting_range,
                            config.alien_damage
                                * SWARMER_SNAP_BOLT_DAMAGE_MULT
                                * frontier_dmg_scale,
                        );
                    }
                    lunge.fired_burst = true;
                }
                if lunge.lunge_timer <= 0.0 {
                    cooldown.0 =
                        alien_fire_cooldown_secs(AlienType::Swarmer, active_sector.current);
                    commands.entity(entity).remove::<SwarmerLunge>();
                }
            } else {
                commands.entity(entity).remove::<SwarmerLunge>();
            }
            continue;
        }

        // 3. Handle active Juggernaut 0.65s 5-bolt spread salvo telegraph
        if let Some(ref mut barrage) = jugg_barrage
            && barrage.telegraph_timer > 0.0
        {
            if let Some(t_pos) = nearest_target
                && barrage.telegraph_timer > 0.20
            {
                barrage.aim_angle = calculate_angle(updated_alien_pos, from_bevy_vec2(t_pos));
            }
            barrage.telegraph_timer = (barrage.telegraph_timer - dt).max(0.0);
            if barrage.telegraph_timer <= 0.0 {
                for i in 0..JUGGERNAUT_BARRAGE_BOLT_COUNT {
                    let angle = calculate_spread_angle(
                        barrage.aim_angle,
                        i,
                        JUGGERNAUT_BARRAGE_BOLT_COUNT,
                        JUGGERNAUT_BARRAGE_SPREAD_RAD,
                    );
                    let spawn_pos = alien_pos_comp.0 + Vec2::new(angle.cos(), angle.sin()) * 30.0;
                    spawn_enemy_bolt(
                        &mut commands,
                        alien_combatant.faction,
                        entity,
                        spawn_pos,
                        angle,
                        config.laser_speed * 0.78,
                        config.shooting_range * 1.15,
                        config.alien_damage * JUGGERNAUT_BARRAGE_BOLT_DAMAGE_MULT,
                    );
                }
                cooldown.0 = alien_fire_cooldown_secs(AlienType::Juggernaut, active_sector.current);
            }
            continue;
        }

        let Some(target_pos_bevy) = nearest_target else {
            continue;
        };
        let target_pos = from_bevy_vec2(target_pos_bevy);
        let dist_to_target = alien_pos_comp.0.distance(target_pos_bevy);

        // 4. Initiate archetype attacks when cooldown ready
        if cooldown.0 <= 0.0
            && should_alien_shoot(updated_alien_pos, target_pos, effective_range, false)
        {
            match alien.alien_type {
                AlienType::Swarmer => {
                    let shot_angle = calculate_angle(updated_alien_pos, target_pos);
                    if dist_to_target <= SWARMER_LUNGE_TRIGGER_RANGE {
                        commands.entity(entity).insert(SwarmerLunge {
                            target_pos: target_pos_bevy,
                            lunge_angle: shot_angle,
                            telegraph_timer: SWARMER_LUNGE_TELEGRAPH_SECS,
                            lunge_timer: 0.0,
                            fired_burst: false,
                        });
                        telegraph_msgs.write(TelegraphCueMessage {
                            kind: TelegraphCueKind::SwarmerLunge,
                            pos: alien_pos_comp.0,
                        });
                    } else {
                        let spawn_pos =
                            alien_pos_comp.0 + Vec2::new(shot_angle.cos(), shot_angle.sin()) * 22.0;
                        spawn_enemy_bolt(
                            &mut commands,
                            alien_combatant.faction,
                            entity,
                            spawn_pos,
                            shot_angle,
                            config.laser_speed * 0.80,
                            config.shooting_range * 1.05,
                            config.alien_damage * frontier_dmg_scale,
                        );
                        cooldown.0 =
                            alien_fire_cooldown_secs(AlienType::Swarmer, active_sector.current);
                    }
                }
                AlienType::Skirmisher => {
                    let base_angle = calculate_angle(updated_alien_pos, target_pos);
                    for i in 0..SKIRMISHER_FAN_BOLT_COUNT {
                        let angle = calculate_spread_angle(
                            base_angle,
                            i,
                            SKIRMISHER_FAN_BOLT_COUNT,
                            SKIRMISHER_FAN_SPREAD_RAD,
                        );
                        let spawn_pos =
                            alien_pos_comp.0 + Vec2::new(angle.cos(), angle.sin()) * 24.0;
                        spawn_enemy_bolt(
                            &mut commands,
                            alien_combatant.faction,
                            entity,
                            spawn_pos,
                            angle,
                            config.laser_speed * 0.78,
                            config.shooting_range * 1.1,
                            config.alien_damage
                                * SKIRMISHER_FAN_BOLT_DAMAGE_MULT
                                * frontier_dmg_scale,
                        );
                    }
                    cooldown.0 =
                        alien_fire_cooldown_secs(AlienType::Skirmisher, active_sector.current);
                }
                AlienType::Sniper => {
                    let init_angle = calculate_angle(updated_alien_pos, target_pos);
                    commands.entity(entity).insert(SniperTelegraph {
                        target_pos: target_pos_bevy,
                        locked_angle: init_angle,
                        timer: SNIPER_TELEGRAPH_TOTAL_SECS,
                        locked: false,
                    });
                }
                AlienType::Juggernaut => {
                    let shot_angle = calculate_angle(updated_alien_pos, target_pos);
                    let trigger_barrage = if let Some(mut barrage) = jugg_barrage {
                        barrage.attack_count = barrage.attack_count.wrapping_add(1);
                        if barrage
                            .attack_count
                            .is_multiple_of(JUGGERNAUT_BARRAGE_CADENCE)
                        {
                            barrage.telegraph_timer = JUGGERNAUT_BARRAGE_TELEGRAPH_SECS;
                            barrage.aim_angle = shot_angle;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };

                    if trigger_barrage {
                        telegraph_msgs.write(TelegraphCueMessage {
                            kind: TelegraphCueKind::JuggernautBarrage,
                            pos: alien_pos_comp.0,
                        });
                    } else {
                        let forward = Vec2::new(shot_angle.cos(), shot_angle.sin());
                        let perp = Vec2::new(-forward.y, forward.x);
                        for sign in [-1.0_f32, 1.0_f32] {
                            let spawn_pos = alien_pos_comp.0
                                + forward * 28.0
                                + perp * (JUGGERNAUT_BOLT_OFFSET_PX * sign);
                            spawn_enemy_bolt(
                                &mut commands,
                                alien_combatant.faction,
                                entity,
                                spawn_pos,
                                shot_angle,
                                config.laser_speed * 0.75,
                                config.shooting_range * 1.1,
                                config.alien_damage * JUGGERNAUT_BOLT_DAMAGE_MULT,
                            );
                        }
                        cooldown.0 =
                            alien_fire_cooldown_secs(AlienType::Juggernaut, active_sector.current);
                    }
                }
                AlienType::HiveCarrier => {
                    let shot_angle = calculate_angle(updated_alien_pos, target_pos);
                    let forward = Vec2::new(shot_angle.cos(), shot_angle.sin());
                    let perp = Vec2::new(-forward.y, forward.x);
                    for sign in [-1.0_f32, 1.0_f32] {
                        let spawn_pos = alien_pos_comp.0
                            + forward * 28.0
                            + perp * (JUGGERNAUT_BOLT_OFFSET_PX * sign);
                        spawn_enemy_bolt(
                            &mut commands,
                            alien_combatant.faction,
                            entity,
                            spawn_pos,
                            shot_angle,
                            config.laser_speed * 0.72,
                            config.shooting_range * 1.1,
                            config.alien_damage * JUGGERNAUT_BOLT_DAMAGE_MULT,
                        );
                    }
                    cooldown.0 =
                        alien_fire_cooldown_secs(AlienType::HiveCarrier, active_sector.current);
                }
                AlienType::Mite => {
                    let shot_angle = calculate_angle(updated_alien_pos, target_pos);
                    let spawn_pos =
                        alien_pos_comp.0 + Vec2::new(shot_angle.cos(), shot_angle.sin()) * 14.0;
                    spawn_enemy_bolt(
                        &mut commands,
                        alien_combatant.faction,
                        entity,
                        spawn_pos,
                        shot_angle,
                        config.laser_speed * 0.88,
                        260.0,
                        config.alien_damage * 0.35,
                    );
                    cooldown.0 = alien_fire_cooldown_secs(AlienType::Mite, active_sector.current);
                }
                AlienType::AegisWeaver | AlienType::Sapper => {
                    let shot_angle = calculate_angle(updated_alien_pos, target_pos);
                    let spawn_pos =
                        alien_pos_comp.0 + Vec2::new(shot_angle.cos(), shot_angle.sin()) * 24.0;
                    spawn_enemy_bolt(
                        &mut commands,
                        alien_combatant.faction,
                        entity,
                        spawn_pos,
                        shot_angle,
                        config.laser_speed * 0.78,
                        config.shooting_range * 1.1,
                        config.alien_damage * frontier_dmg_scale,
                    );
                    cooldown.0 = alien_fire_cooldown_secs(alien.alien_type, active_sector.current);
                }
            }
        }
    }
}

/// Ticks pending alien respawn timers and spawns replacements (coordinated squads in Amber Belt
/// and Crimson Rift; loose enemies in Frontier Bay) respecting sector caps.
#[allow(clippy::too_many_arguments)]
pub fn alien_respawn_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    conquest_state: Res<ConquestState>,
    mut respawns: ResMut<PendingAlienRespawns>,
    mut rng: ResMut<SimRng>,
    mut next_id: ResMut<NextAlienId>,
    mut next_squad_id: ResMut<NextSquadId>,
    aliens_q: Query<&Alien>,
) {
    if respawns.timers.is_empty() {
        return;
    }

    let delay_mult =
        sector_ambient_respawn_delay_mult(active_sector.current, &conquest_state.liberated_sectors);
    let dt = time.delta_secs() / delay_mult.max(0.01);
    let mut ready_count = 0usize;
    let mut oldest_ready = 0.0_f32;
    for timer in &mut respawns.timers {
        *timer -= dt;
        if *timer <= 0.0 {
            ready_count += 1;
            oldest_ready = oldest_ready.min(*timer);
        }
    }

    if ready_count == 0 {
        return;
    }

    let mut juggernauts = 0usize;
    let mut carriers = 0usize;
    let mut live_non_mite = 0usize;
    for alien in &aliens_q {
        if alien.alien_type != AlienType::Mite {
            live_non_mite += 1;
        }
        if is_advanced_alien(alien.alien_type) {
            juggernauts += 1;
        }
        if alien.alien_type == AlienType::HiveCarrier {
            carriers += 1;
        }
    }

    let sector_def = sector_definition(active_sector.current);
    let bounds = config.world_bounds();
    let effective_alien_cap = if conquest_state.is_liberated(active_sector.current) {
        (sector_def.alien_cap * 3) / 5
    } else {
        sector_def.alien_cap
    };

    if sector_uses_squads(active_sector.current) {
        // Wait for >= 3 ready respawns to form a tactical pack unless a slot has waited > 6s extra
        if ready_count < 3 && oldest_ready > -6.0 {
            return;
        }

        let mut remaining_slots = effective_alien_cap
            .saturating_sub(live_non_mite)
            .min(ready_count);
        if remaining_slots == 0 {
            respawns.timers.retain(|timer| *timer > 0.0);
            return;
        }

        let mut consumed = 0usize;
        while remaining_slots > 0 {
            let squad_members = choose_sector_squad(
                active_sector.current,
                remaining_slots,
                juggernauts,
                sector_def.max_juggernauts,
                carriers,
                sector_def.max_carriers,
                rng.next_f32(),
                rng.next_f32(),
            );
            if squad_members.is_empty() {
                break;
            }
            let squad_id = next_squad_id.allocate();
            let anchor = pick_valid_alien_spawn(&config, &mut rng);
            let total = squad_members.len();

            for (idx, alien_type) in squad_members.into_iter().enumerate() {
                if is_advanced_alien(alien_type) {
                    juggernauts += 1;
                }
                if alien_type == AlienType::HiveCarrier {
                    carriers += 1;
                }
                let offset = to_bevy_vec2(calculate_squad_member_offset(idx, total, 95.0));
                let pos = to_bevy_vec2(clamp_to_world_bounds(
                    from_bevy_vec2(anchor + offset),
                    bounds,
                ));
                let entity =
                    spawn_alien_entity(&mut commands, alien_type, pos, &mut next_id, &mut rng);
                commands.entity(entity).insert(SquadMember { squad_id });
                remaining_slots -= 1;
                consumed += 1;
            }
        }

        let mut to_remove = consumed;
        respawns.timers.retain(|timer| {
            if *timer <= 0.0 && to_remove > 0 {
                to_remove -= 1;
                false
            } else {
                true
            }
        });
        return;
    }

    // FrontierBay / loose respawn
    respawns.timers.retain(|timer| *timer > 0.0);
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
