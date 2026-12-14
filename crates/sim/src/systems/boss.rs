//! Reusable 3-Phase Boss Engine: spawning, phase controller, telegraphed sweeping beams,
//! orbiting Shield Pylons, radial Overdrive barrages, and boss/pylon destruction & rewards.

use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::ai::calculate_strafe_velocity;
use domain::boss::{
    BOSS_BEAM_ARC_RAD, BOSS_BEAM_HALF_WIDTH, BOSS_BEAM_SWEEP_SECS, BOSS_BEAM_TELEGRAPH_SECS,
    BOSS_BEAM_TICK_INTERVAL_SECS, BOSS_LOCKDOWN_SHATTER_SHIELD_RATIO, BOSS_OVERDRIVE_CADENCE_MULT,
    BOSS_OVERDRIVE_SPEED_MULT, BOSS_PHASE3_SPAWN_COOLDOWN_SECS, BOSS_PYLON_COUNT,
    BOSS_PYLON_HIT_RADIUS, BossPhase, BossProfileId, boss_profile, calculate_pylon_orbit_position,
    calculate_radial_barrage_angle, calculate_sweeping_beam_angle, evaluate_boss_phase_transition,
    is_point_hit_by_sweeping_beam,
};
use domain::combat::is_destroyed;
use domain::config::{KILL_REWARD_HP_GAIN, KILL_REWARD_SHIELD_GAIN};
use domain::defense::WARP_CORE_POSITION;
use domain::loot::{LootKind, roll_enemy_cargo_drop};
use domain::math::calculate_angle;
use domain::models::{AlienType, Faction, LaserAmmoType, Position};
use domain::movement::clamp_to_world_bounds;
use domain::projectile::calculate_spread_angle;
use domain::sector::SectorId;
use domain::status_effects::calculate_effective_enemy_speed;

use crate::components::{
    Boss, BossShieldPylon, BossSweepingBeam, CombatDamageTimer, Combatant, Health, LaserProjectile,
    LootPickup, Player, Position2D, ProximityMine, SectorScoped, Shield, StatusEffects,
};
use crate::messages::{
    BossDefeatedMessage, BossLockdownBrokenMessage, BossPhaseChangedMessage,
    BossPylonDestroyedMessage, TelegraphCueKind, TelegraphCueMessage,
};
use crate::resources::{
    ActiveSector, NextAlienId, PlayerLoadout, PlayerProgression, SimRng, SpatialIndex, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::combat::{CombatHitMessages, CombatantHitQuery, apply_combat_hit};
use super::npc_roles::{
    MINE_ARM_TIME_SECS, MINE_BLAST_RADIUS, MINE_DAMAGE, MINE_LIFETIME_SECS, MINE_TRIGGER_RADIUS,
};
use super::sectors::CARGO_DROP_LIFETIME_SECS;
use super::spawn_alien_entity;

const BOSS_TARGET_RANGE: f32 = 1_650.0;
const BOSS_VOLLEY_SPREAD_RAD: f32 = 0.28;

/// Spawns a live 3-phase [`Boss`] entity for `profile` at `pos` with `1.0x` pool scale.
pub fn spawn_boss_entity(
    commands: &mut Commands,
    profile: BossProfileId,
    pos: Vec2,
    next_id: &mut NextAlienId,
    rng: &mut SimRng,
) -> Entity {
    spawn_boss_entity_scaled(commands, profile, pos, 1.0, next_id, rng)
}

/// Spawns a live 3-phase [`Boss`] entity for `profile` at `pos`, scaling max HP & shield by `pool_scale` (`>= 1.0`).
pub fn spawn_boss_entity_scaled(
    commands: &mut Commands,
    profile: BossProfileId,
    pos: Vec2,
    pool_scale: f32,
    next_id: &mut NextAlienId,
    rng: &mut SimRng,
) -> Entity {
    let prof = boss_profile(profile);
    let scale = if pool_scale.is_finite() {
        pool_scale.max(1.0)
    } else {
        1.0
    };
    let max_hp = prof.max_hp * scale;
    let max_shield = prof.max_shield * scale;
    let id = next_id.allocate();
    let heading = rng.next_f32() * TAU;
    let orbit_direction = if rng.next_f32() < 0.5 { 1.0 } else { -1.0 };

    commands
        .spawn((
            SectorScoped,
            Boss {
                id,
                profile,
                phase: BossPhase::Phase1Pressure,
                lockdown_completed: false,
                heading,
                orbit_direction,
                volley_cooldown: 1.4,
                beam_cooldown: 3.2,
                radial_cooldown: 2.0,
                phase3_spawn_cooldown: 4.5,
                radial_offset_toggle: false,
                pylon_orbit_angle: 0.0,
            },
            Combatant {
                faction: Faction::Enemy,
                hit_radius: prof.hit_radius,
                is_targetable: true,
            },
            Position2D(pos),
            Transform::from_xyz(pos.x, pos.y, 5.8).with_rotation(Quat::from_rotation_z(heading)),
            Health {
                current: max_hp,
                max: max_hp,
            },
            Shield {
                current: max_shield,
                max: max_shield,
            },
            CombatDamageTimer::default(),
            StatusEffects::default(),
        ))
        .id()
}

struct BossSnapshot {
    entity: Entity,
    profile: BossProfileId,
    faction: Faction,
    pos: Vec2,
    orbit_direction: f32,
    beam: Option<BossSweepingBeam>,
    target: Option<(Vec2, f32)>,
}

/// Reusable scratch buffers for zero-allocation 60 Hz boss AI ticks.
#[derive(Default)]
pub struct BossAiScratch {
    pylon_counts: HashMap<Entity, usize>,
    snapshots: Vec<BossSnapshot>,
    candidates: Vec<Entity>,
    beam_hits: Vec<(Entity, Faction, Entity, f32)>,
    updated_positions: HashMap<Entity, (Vec2, f32)>,
}

impl BossAiScratch {
    fn clear_for_tick(&mut self) {
        self.pylon_counts.clear();
        self.snapshots.clear();
        self.candidates.clear();
        self.beam_hits.clear();
        self.updated_positions.clear();
    }
}

#[derive(SystemParam)]
pub struct BossEventMessages<'w> {
    phase_changed: MessageWriter<'w, BossPhaseChangedMessage>,
    lockdown_broken: MessageWriter<'w, BossLockdownBrokenMessage>,
    telegraph: MessageWriter<'w, TelegraphCueMessage>,
}

type BossQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Combatant,
        &'static mut Boss,
        &'static mut Position2D,
        &'static Health,
        &'static mut Shield,
        &'static StatusEffects,
        Option<&'static mut BossSweepingBeam>,
    ),
    Without<BossShieldPylon>,
>;

type PylonQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static BossShieldPylon,
        &'static mut Position2D,
        &'static Health,
    ),
    Without<Boss>,
>;

/// Steps all live [`Boss`] state machines: 3-phase transitions, Phase 2 Shield Pylon spawning &
/// orbital updates, telegraphed sweeping beams, directional volleys, and Phase 3 radial barrages.
#[allow(clippy::too_many_arguments)]
pub fn boss_ai_and_phase_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    loadout: Res<PlayerLoadout>,
    spatial_index: Res<SpatialIndex>,
    mut rng: ResMut<SimRng>,
    mut next_id: ResMut<NextAlienId>,
    mut boss_msgs: BossEventMessages,
    mut hit_msgs: CombatHitMessages,
    mut queries: ParamSet<(BossQuery, PylonQuery, CombatantHitQuery)>,
    mut scratch: Local<BossAiScratch>,
) {
    let dt = time.delta_secs();
    let frame_scale = dt * 60.0;
    let now_secs = time.elapsed_secs_f64();
    let bounds = config.world_bounds();
    let active_safe_zone = config.active_safe_zone();
    let player_shield_ratio = loadout.shield_damage_ratio();
    let thorns_ratio = loadout.thorns_damage_ratio();

    scratch.clear_for_tick();
    let scratch = &mut *scratch;

    // 1. Count live Shield Pylons per Boss
    for (pylon, _, hp) in &queries.p1() {
        if !is_destroyed(hp.current) {
            *scratch.pylon_counts.entry(pylon.boss_entity).or_insert(0) += 1;
        }
    }

    // 2. Snapshot live Bosses
    for (entity, combatant, boss, pos, hp, _, _, beam) in &queries.p0() {
        if is_destroyed(hp.current) {
            continue;
        }
        scratch.snapshots.push(BossSnapshot {
            entity,
            profile: boss.profile,
            faction: combatant.faction,
            pos: pos.0,
            orbit_direction: boss.orbit_direction,
            beam: beam.copied(),
            target: None,
        });
    }

    if scratch.snapshots.is_empty() {
        return;
    }

    // 3. Acquire nearest hostile combatant & evaluate active sweeping beam hits using SpatialIndex
    {
        let combatants_q = queries.p2();
        for snap in &mut scratch.snapshots {
            spatial_index.query_radius(snap.pos, BOSS_TARGET_RANGE, &mut scratch.candidates);
            let mut nearest: Option<(Vec2, f32)> = None;
            for &cand in &scratch.candidates {
                if cand == snap.entity {
                    continue;
                }
                if let Ok((_, cand_c, cand_pos, cand_hp, ..)) = combatants_q.get(cand)
                    && cand_c.is_targetable
                    && !is_destroyed(cand_hp.current)
                    && snap.faction.is_hostile_to(cand_c.faction)
                    && !(cand_c.faction == Faction::Player
                        && active_safe_zone
                            .is_some_and(|sz| sz.contains(from_bevy_vec2(cand_pos.0))))
                {
                    let d_sq = snap.pos.distance_squared(cand_pos.0);
                    if nearest.is_none_or(|(_, best_sq)| d_sq < best_sq) {
                        nearest = Some((cand_pos.0, d_sq));
                    }
                }
            }

            if nearest.is_none() && active_sector.current == SectorId::DefenseGate {
                let core = to_bevy_vec2(WARP_CORE_POSITION);
                nearest = Some((core, snap.pos.distance_squared(core)));
            }
            snap.target = nearest.map(|(p, d_sq)| (p, d_sq.sqrt()));

            if let Some(beam) = snap.beam
                && beam.telegraph_timer <= 0.0
                && beam.tick_accumulator + dt >= BOSS_BEAM_TICK_INTERVAL_SECS
            {
                let prof = boss_profile(snap.profile);
                let progress = (beam.sweep_elapsed / BOSS_BEAM_SWEEP_SECS).clamp(0.0, 1.0);
                let beam_angle = calculate_sweeping_beam_angle(
                    beam.start_angle,
                    BOSS_BEAM_ARC_RAD,
                    beam.sweep_direction,
                    progress,
                );
                let end_domain = domain::combat::calculate_projectile_endpoint(
                    from_bevy_vec2(snap.pos),
                    beam_angle,
                    prof.beam_range,
                );
                spatial_index.query_segment(
                    snap.pos,
                    to_bevy_vec2(end_domain),
                    BOSS_BEAM_HALF_WIDTH + 32.0,
                    &mut scratch.candidates,
                );
                let tick_dmg = prof.beam_dps * BOSS_BEAM_TICK_INTERVAL_SECS;
                for &cand in &scratch.candidates {
                    if let Ok((_, cand_c, cand_pos, cand_hp, ..)) = combatants_q.get(cand)
                        && cand_c.is_targetable
                        && !is_destroyed(cand_hp.current)
                        && snap.faction.is_hostile_to(cand_c.faction)
                        && is_point_hit_by_sweeping_beam(
                            from_bevy_vec2(snap.pos),
                            beam_angle,
                            prof.beam_range,
                            BOSS_BEAM_HALF_WIDTH,
                            from_bevy_vec2(cand_pos.0),
                            cand_c.hit_radius,
                        )
                    {
                        scratch
                            .beam_hits
                            .push((snap.entity, snap.faction, cand, tick_dmg));
                    }
                }
            }
        }
    }

    // 4. Advance boss state machines, phases, movement, and attacks
    {
        let mut boss_q = queries.p0();
        for snap in &scratch.snapshots {
            let Ok((_, _, mut boss, mut pos_comp, hp, mut shield, status, beam_opt)) =
                boss_q.get_mut(snap.entity)
            else {
                continue;
            };
            let prof = boss_profile(boss.profile);
            let live_pylons = scratch.pylon_counts.get(&snap.entity).copied().unwrap_or(0);

            // Break Phase 2 lockdown when all Shield Pylons fall
            if boss.phase == BossPhase::Phase2ShieldLockdown
                && !boss.lockdown_completed
                && live_pylons == 0
            {
                boss.lockdown_completed = true;
                let shatter_strip = shield.max * BOSS_LOCKDOWN_SHATTER_SHIELD_RATIO;
                shield.current = (shield.current - shatter_strip).max(0.0);
                boss_msgs.lockdown_broken.write(BossLockdownBrokenMessage {
                    boss_entity: snap.entity,
                    pos: pos_comp.0,
                });
            }

            // Evaluate one-way phase transitions
            let next_phase = evaluate_boss_phase_transition(
                boss.phase,
                hp.current,
                hp.max,
                boss.lockdown_completed,
            );
            if next_phase != boss.phase {
                boss.phase = next_phase;
                commands.entity(snap.entity).remove::<BossSweepingBeam>();
                boss_msgs.phase_changed.write(BossPhaseChangedMessage {
                    boss_entity: snap.entity,
                    profile: boss.profile,
                    phase: next_phase,
                    pos: pos_comp.0,
                });

                match next_phase {
                    BossPhase::Phase2ShieldLockdown => {
                        for idx in 0..BOSS_PYLON_COUNT {
                            let p_pos = to_bevy_vec2(calculate_pylon_orbit_position(
                                from_bevy_vec2(pos_comp.0),
                                prof.pylon_orbit_radius,
                                boss.pylon_orbit_angle,
                                idx,
                                BOSS_PYLON_COUNT,
                            ));
                            commands.spawn((
                                SectorScoped,
                                BossShieldPylon {
                                    boss_entity: snap.entity,
                                    pylon_index: idx,
                                },
                                Combatant {
                                    faction: Faction::Enemy,
                                    hit_radius: BOSS_PYLON_HIT_RADIUS,
                                    is_targetable: true,
                                },
                                Position2D(p_pos),
                                Transform::from_xyz(p_pos.x, p_pos.y, 5.9),
                                Health {
                                    current: prof.pylon_hp,
                                    max: prof.pylon_hp,
                                },
                                Shield {
                                    current: prof.pylon_shield,
                                    max: prof.pylon_shield,
                                },
                                CombatDamageTimer::default(),
                                StatusEffects::default(),
                            ));
                        }
                        for i in 0..prof.escort_count {
                            let angle = (i as f32 / prof.escort_count.max(1) as f32) * TAU + 0.4;
                            let raw = pos_comp.0 + Vec2::new(angle.cos(), angle.sin()) * 145.0;
                            let clamped =
                                to_bevy_vec2(clamp_to_world_bounds(from_bevy_vec2(raw), bounds));
                            spawn_alien_entity(
                                &mut commands,
                                prof.escort_type,
                                clamped,
                                &mut next_id,
                                &mut rng,
                            );
                        }
                    }
                    BossPhase::Phase3Overdrive => {
                        boss.radial_cooldown = 1.1;
                        boss.volley_cooldown = boss.volley_cooldown.min(0.8);
                    }
                    BossPhase::Phase1Pressure => {}
                }
            }

            // Orbit angle for Shield Pylons
            boss.pylon_orbit_angle =
                (boss.pylon_orbit_angle + prof.pylon_orbit_speed * dt).rem_euclid(TAU);

            // Movement (Phase 3 Overdrive gets 1.25x speed; Cryo Chill respected)
            let phase_speed_mult = if boss.phase == BossPhase::Phase3Overdrive {
                BOSS_OVERDRIVE_SPEED_MULT
            } else {
                1.0
            };
            let base_speed = prof.move_speed * phase_speed_mult;
            let step_speed =
                calculate_effective_enemy_speed(base_speed, &status.active) * frame_scale;

            if let Some((target_pos_v, _)) = snap.target {
                let boss_domain = from_bevy_vec2(pos_comp.0);
                let target_domain = from_bevy_vec2(target_pos_v);
                let vel = calculate_strafe_velocity(
                    boss_domain,
                    target_domain,
                    prof.preferred_range,
                    step_speed,
                    snap.orbit_direction,
                    40.0,
                );
                let mut next = clamp_to_world_bounds(
                    Position::new(boss_domain.x + vel.dx, boss_domain.y + vel.dy),
                    bounds,
                );
                if let Some(sz) = active_safe_zone
                    && sz.contains(next)
                {
                    let away = calculate_angle(sz.center(), boss_domain);
                    next = clamp_to_world_bounds(
                        Position::new(
                            boss_domain.x + away.cos() * step_speed,
                            boss_domain.y + away.sin() * step_speed,
                        ),
                        bounds,
                    );
                }
                pos_comp.0 = to_bevy_vec2(next);
                boss.heading = calculate_angle(next, target_domain);
            }

            scratch
                .updated_positions
                .insert(snap.entity, (pos_comp.0, boss.pylon_orbit_angle));

            let cadence_mult = if boss.phase == BossPhase::Phase3Overdrive {
                BOSS_OVERDRIVE_CADENCE_MULT
            } else if boss.is_invulnerable() {
                0.75
            } else {
                1.0
            };

            // Sweeping beam step or initiation (Phase 1 & unlocked Phase 2)
            let mut beam_busy = false;
            if let Some(mut beam) = beam_opt {
                beam_busy = true;
                if beam.telegraph_timer > 0.0 {
                    beam.telegraph_timer = (beam.telegraph_timer - dt).max(0.0);
                } else {
                    beam.sweep_elapsed += dt;
                    beam.tick_accumulator += dt;
                    if beam.tick_accumulator >= BOSS_BEAM_TICK_INTERVAL_SECS {
                        beam.tick_accumulator -= BOSS_BEAM_TICK_INTERVAL_SECS;
                    }
                    if beam.sweep_elapsed >= BOSS_BEAM_SWEEP_SECS {
                        commands.entity(snap.entity).remove::<BossSweepingBeam>();
                        boss.beam_cooldown = prof.beam_cooldown_secs;
                        beam_busy = false;
                    }
                }
            } else if matches!(
                boss.phase,
                BossPhase::Phase1Pressure | BossPhase::Phase2ShieldLockdown
            ) && !boss.is_invulnerable()
            {
                boss.beam_cooldown = (boss.beam_cooldown - dt).max(0.0);
                if boss.beam_cooldown <= 0.0
                    && let Some((target_pos_v, target_dist)) = snap.target
                    && target_dist <= prof.beam_range * 1.15
                {
                    let aim =
                        calculate_angle(from_bevy_vec2(pos_comp.0), from_bevy_vec2(target_pos_v));
                    let sweep_dir = if rng.next_f32() < 0.5 { 1.0 } else { -1.0 };
                    let start_angle = aim - sweep_dir * (BOSS_BEAM_ARC_RAD * 0.5);
                    commands.entity(snap.entity).insert(BossSweepingBeam {
                        start_angle,
                        sweep_direction: sweep_dir,
                        telegraph_timer: BOSS_BEAM_TELEGRAPH_SECS,
                        sweep_elapsed: 0.0,
                        tick_accumulator: BOSS_BEAM_TICK_INTERVAL_SECS,
                    });
                    boss_msgs.telegraph.write(TelegraphCueMessage {
                        kind: TelegraphCueKind::BossBeamCharge,
                        pos: pos_comp.0,
                    });
                    beam_busy = true;
                }
            }

            // Directional 3-bolt heavy volley (paused only while beam is firing)
            boss.volley_cooldown = (boss.volley_cooldown - dt * cadence_mult).max(0.0);
            if !beam_busy
                && boss.volley_cooldown <= 0.0
                && let Some((target_pos_v, target_dist)) = snap.target
                && target_dist <= 820.0
            {
                let base_angle =
                    calculate_angle(from_bevy_vec2(pos_comp.0), from_bevy_vec2(target_pos_v));
                for i in 0..3 {
                    let angle = calculate_spread_angle(base_angle, i, 3, BOSS_VOLLEY_SPREAD_RAD);
                    let muzzle =
                        pos_comp.0 + Vec2::new(angle.cos(), angle.sin()) * (prof.hit_radius + 8.0);
                    commands.spawn((
                        SectorScoped,
                        LaserProjectile {
                            faction: snap.faction,
                            owner_entity: Some(snap.entity),
                            ammo_type: LaserAmmoType::Plasma,
                            angle,
                            speed: config.laser_speed * 0.85,
                            traveled: 0.0,
                            max_range: 860.0,
                            damage: prof.volley_damage,
                            is_mortar: false,
                            splash_radius: 0.0,
                        },
                        Position2D(muzzle),
                        Transform::from_xyz(muzzle.x, muzzle.y, 8.0)
                            .with_rotation(Quat::from_rotation_z(angle)),
                    ));
                }
                boss.volley_cooldown = prof.volley_cooldown_secs;
            }

            // Phase 3 Overdrive: radial projectile barrage + Mite/Mine pressure
            if boss.phase == BossPhase::Phase3Overdrive {
                boss.radial_cooldown = (boss.radial_cooldown - dt * cadence_mult).max(0.0);
                if boss.radial_cooldown <= 0.0 && snap.target.is_some() {
                    let base = if boss.radial_offset_toggle {
                        TAU / (prof.radial_barrage_bolts.max(1) as f32 * 2.0)
                    } else {
                        0.0
                    };
                    boss.radial_offset_toggle = !boss.radial_offset_toggle;
                    for i in 0..prof.radial_barrage_bolts {
                        let angle =
                            calculate_radial_barrage_angle(base, i, prof.radial_barrage_bolts);
                        let muzzle = pos_comp.0
                            + Vec2::new(angle.cos(), angle.sin()) * (prof.hit_radius + 6.0);
                        commands.spawn((
                            SectorScoped,
                            LaserProjectile {
                                faction: snap.faction,
                                owner_entity: Some(snap.entity),
                                ammo_type: LaserAmmoType::Plasma,
                                angle,
                                speed: config.laser_speed * 0.62,
                                traveled: 0.0,
                                max_range: 820.0,
                                damage: prof.volley_damage * 0.85,
                                is_mortar: false,
                                splash_radius: 0.0,
                            },
                            Position2D(muzzle),
                            Transform::from_xyz(muzzle.x, muzzle.y, 8.0)
                                .with_rotation(Quat::from_rotation_z(angle)),
                        ));
                    }
                    boss.radial_cooldown = prof.radial_barrage_cooldown_secs;
                }

                boss.phase3_spawn_cooldown = (boss.phase3_spawn_cooldown - dt).max(0.0);
                if boss.phase3_spawn_cooldown <= 0.0 && snap.target.is_some() {
                    let angle = rng.next_f32() * TAU;
                    let raw = pos_comp.0 + Vec2::new(angle.cos(), angle.sin()) * 90.0;
                    let clamped = to_bevy_vec2(clamp_to_world_bounds(from_bevy_vec2(raw), bounds));
                    spawn_alien_entity(
                        &mut commands,
                        AlienType::Mite,
                        clamped,
                        &mut next_id,
                        &mut rng,
                    );
                    commands.spawn((
                        SectorScoped,
                        ProximityMine {
                            faction: snap.faction,
                            arm_timer: MINE_ARM_TIME_SECS,
                            lifetime: MINE_LIFETIME_SECS,
                            trigger_radius: MINE_TRIGGER_RADIUS,
                            blast_radius: MINE_BLAST_RADIUS,
                            damage: MINE_DAMAGE,
                        },
                        Position2D(pos_comp.0),
                        Transform::from_xyz(pos_comp.0.x, pos_comp.0.y, 4.5),
                    ));
                    boss.phase3_spawn_cooldown = BOSS_PHASE3_SPAWN_COOLDOWN_SECS;
                }
            }
        }
    }

    // 5. Update orbiting Shield Pylon positions around their Boss
    for (pylon, mut pylon_pos, hp) in &mut queries.p1() {
        if is_destroyed(hp.current) {
            continue;
        }
        if let Some(&(boss_pos, orbit_angle)) = scratch.updated_positions.get(&pylon.boss_entity) {
            // Find profile from snapshots
            let orbit_radius = scratch
                .snapshots
                .iter()
                .find(|s| s.entity == pylon.boss_entity)
                .map_or(180.0, |s| boss_profile(s.profile).pylon_orbit_radius);
            pylon_pos.0 = to_bevy_vec2(calculate_pylon_orbit_position(
                from_bevy_vec2(boss_pos),
                orbit_radius,
                orbit_angle,
                pylon.pylon_index,
                BOSS_PYLON_COUNT,
            ));
        }
    }

    // 6. Apply active sweeping beam hits (respecting Dash invulnerability & Base Safe Zone)
    if !scratch.beam_hits.is_empty() {
        let mut combatants_q = queries.p2();
        for &(boss_entity, faction, target_entity, dmg) in &scratch.beam_hits {
            apply_combat_hit(
                faction,
                Some(boss_entity),
                target_entity,
                dmg,
                LaserAmmoType::Plasma,
                now_secs,
                &config,
                player_shield_ratio,
                thorns_ratio,
                &spatial_index,
                &mut combatants_q,
                &mut hit_msgs,
            );
        }
    }
}

#[derive(Default)]
pub struct BossDestructScratch {
    live_bosses: HashSet<Entity>,
    live_pylons_per_boss: HashMap<Entity, usize>,
}

type PylonDestructQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static BossShieldPylon,
        &'static Position2D,
        &'static Health,
    ),
    (Without<Boss>, Without<Player>),
>;

/// Processes destroyed [`BossShieldPylon`]s and [`Boss`]es, awarding rewards, spawning cargo drops,
/// emitting boss-defeated events, and cleaning up orphaned pylons.
#[allow(clippy::too_many_arguments)]
pub fn boss_and_pylon_destruction_system(
    mut commands: Commands,
    active_sector: Res<ActiveSector>,
    mut rng: ResMut<SimRng>,
    mut progression: ResMut<PlayerProgression>,
    mut boss_defeated_msgs: MessageWriter<BossDefeatedMessage>,
    mut pylon_destroyed_msgs: MessageWriter<BossPylonDestroyedMessage>,
    boss_q: Query<(Entity, &Boss, &Position2D, &Health), Without<Player>>,
    pylon_q: PylonDestructQuery,
    mut player_q: Query<(&mut Health, &mut Shield), With<Player>>,
    mut scratch: Local<BossDestructScratch>,
) {
    scratch.live_bosses.clear();
    scratch.live_pylons_per_boss.clear();

    for (entity, _, _, hp) in &boss_q {
        if !is_destroyed(hp.current) {
            scratch.live_bosses.insert(entity);
        }
    }

    for (_, pylon, _, hp) in &pylon_q {
        if !is_destroyed(hp.current) && scratch.live_bosses.contains(&pylon.boss_entity) {
            *scratch
                .live_pylons_per_boss
                .entry(pylon.boss_entity)
                .or_insert(0) += 1;
        }
    }

    for (pylon_entity, pylon, pos, hp) in &pylon_q {
        if !scratch.live_bosses.contains(&pylon.boss_entity) {
            commands.entity(pylon_entity).despawn();
            continue;
        }
        if is_destroyed(hp.current) {
            let remaining = scratch
                .live_pylons_per_boss
                .get(&pylon.boss_entity)
                .copied()
                .unwrap_or(0);
            pylon_destroyed_msgs.write(BossPylonDestroyedMessage {
                boss_entity: pylon.boss_entity,
                pos: pos.0,
                remaining_pylons: remaining,
            });
            commands.entity(pylon_entity).despawn();
        }
    }

    for (boss_entity, boss, pos, hp) in &boss_q {
        if !is_destroyed(hp.current) {
            continue;
        }
        let prof = boss_profile(boss.profile);
        progression.aliens_defeated += 1;
        progression.xp = progression.xp.saturating_add(prof.xp_reward);
        progression.credits = progression.credits.saturating_add(prof.credits_reward);
        progression.scrap = progression.scrap.saturating_add(prof.scrap_reward);

        if let Ok((mut player_hp, mut player_sh)) = player_q.single_mut()
            && !is_destroyed(player_hp.current)
        {
            let healed = domain::combat::calculate_reward_healing(
                player_hp.current,
                player_sh.current,
                player_hp.max,
                player_sh.max,
                KILL_REWARD_HP_GAIN * 2.0,
                KILL_REWARD_SHIELD_GAIN * 10.0,
            );
            player_hp.current = healed.new_hp;
            player_sh.current = healed.new_shield;
        }

        for i in 0..prof.cargo_drop_count {
            let angle = (i as f32 / prof.cargo_drop_count.max(1) as f32) * TAU;
            let drop_pos =
                pos.0 + Vec2::new(angle.cos(), angle.sin()) * (38.0 + rng.next_f32() * 30.0);
            let cargo_reward =
                roll_enemy_cargo_drop(AlienType::Juggernaut, active_sector.current, rng.next_f32());
            commands.spawn((
                SectorScoped,
                LootPickup {
                    kind: LootKind::CargoDrop,
                    reward: cargo_reward,
                    lifetime_secs: CARGO_DROP_LIFETIME_SECS,
                    is_being_pulled: false,
                },
                Position2D(drop_pos),
                Transform::from_xyz(drop_pos.x, drop_pos.y, 4.0),
            ));
        }

        boss_defeated_msgs.write(BossDefeatedMessage {
            boss_entity,
            boss_id: boss.id,
            profile: boss.profile,
            pos: pos.0,
            credits: prof.credits_reward,
            scrap: prof.scrap_reward,
            xp: prof.xp_reward,
        });

        commands.entity(boss_entity).despawn();
    }
}
