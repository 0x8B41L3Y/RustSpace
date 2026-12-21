//! Defense Turret AI (`defense_turret_system`) and turret destruction cleanup.
//! Uses `Local<TurretAiScratch>` reusable buffers and skips invulnerable Phase 2 Bosses.

use bevy::prelude::*;
use domain::combat::{is_destroyed, line_segment_intersects_circle};
use domain::defense::{TurretKind, turret_damage_mult, turret_stats};
use domain::industry::StructureKind;
use domain::models::{Faction, LaserAmmoType};
use domain::projectile::calculate_spread_angle;

use crate::components::{
    Boss, DefenseTurret, FireCooldown, Health, LaserProjectile, Position2D, SectorScoped,
    StrongholdCore,
};
use crate::from_bevy_vec2;
use crate::messages::{EmpBurstMessage, OutpostStructureDestroyedMessage, RailgunFiredMessage};
use crate::resources::{
    ActiveSector, DefenseWaveState, PlayerLoadout, SectorRegistry, SpatialIndex, WorldConfig,
};

use super::super::combat::{
    CombatHitContext, CombatHitMessages, CombatHitParams, CombatHitScratch, CombatantHitQuery,
    apply_combat_hit,
};

const FLAK_BOLT_COUNT: usize = 4;
const FLAK_SPREAD_RAD: f32 = 0.24;
const RAILGUN_BEAM_HALF_WIDTH: f32 = 16.0;

struct TurretSnapshot {
    entity: Entity,
    kind: TurretKind,
    pos: Vec2,
    fire_cd: f32,
    pulse_timer: f32,
}

/// Reusable scratch buffers eliminating per-tick heap allocations in [`defense_turret_system`].
#[derive(Default)]
pub struct TurretAiScratch {
    snapshots: Vec<TurretSnapshot>,
    nearby: Vec<Entity>,
    turret_updates: Vec<(Entity, Option<f32>, f32, f32)>,
    shield_heals: Vec<(Entity, f32)>,
    pierced: Vec<Entity>,
    cryo_targets: Vec<Entity>,
    hit: CombatHitScratch,
}

impl TurretAiScratch {
    fn clear_for_tick(&mut self) {
        self.snapshots.clear();
        self.nearby.clear();
        self.turret_updates.clear();
        self.shield_heals.clear();
        self.pierced.clear();
        self.cryo_targets.clear();
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct DefenseTurretResources<'w> {
    time: Res<'w, Time<Fixed>>,
    config: Res<'w, WorldConfig>,
    loadout: Res<'w, PlayerLoadout>,
    defense_state: Res<'w, DefenseWaveState>,
    spatial_index: Res<'w, SpatialIndex>,
    railgun_msgs: MessageWriter<'w, RailgunFiredMessage>,
    emp_msgs: MessageWriter<'w, EmpBurstMessage>,
}

/// Runs combat & support AI for all [`DefenseTurret`]s in `SimSet::Weapons` via [`SpatialIndex`].
pub fn defense_turret_system(
    mut commands: Commands,
    mut res: DefenseTurretResources,
    mut hit_msgs: CombatHitMessages,
    mut turrets_q: Query<(Entity, &mut DefenseTurret, &mut FireCooldown)>,
    mut combatants_q: CombatantHitQuery,
    mut scratch: Local<TurretAiScratch>,
) {
    let time = &res.time;
    let config = &res.config;
    let loadout = &res.loadout;
    let defense_state = &res.defense_state;
    let spatial_index = &res.spatial_index;
    let railgun_msgs = &mut res.railgun_msgs;
    let emp_msgs = &mut res.emp_msgs;
    let dt = time.delta_secs();
    let now_secs = time.elapsed_secs_f64();
    let hit_ctx = CombatHitContext {
        now_secs,
        config,
        player_shield_damage_ratio: loadout.shield_damage_ratio(),
        player_thorns_ratio: loadout.thorns_damage_ratio(),
        spatial_index,
    };
    let dmg_mult = turret_damage_mult(defense_state.has_mastery());

    scratch.clear_for_tick();
    let scratch = &mut *scratch;

    for (e, t, cd) in &turrets_q {
        let Ok((_, _, p, hp, ..)) = combatants_q.get(e) else {
            continue;
        };
        if is_destroyed(hp.current) {
            continue;
        }
        scratch.snapshots.push(TurretSnapshot {
            entity: e,
            kind: t.kind,
            pos: p.0,
            fire_cd: (cd.0 - dt).max(0.0),
            pulse_timer: (t.pulse_timer - dt).max(0.0),
        });
    }

    if scratch.snapshots.is_empty() {
        return;
    }

    for snap in &scratch.snapshots {
        let stats = turret_stats(snap.kind);
        let scaled_damage = stats.damage * dmg_mult;
        let mut next_angle: Option<f32> = None;
        let mut next_cd = snap.fire_cd;
        let mut next_pulse = snap.pulse_timer;

        match snap.kind {
            TurretKind::FlakBattery => {
                spatial_index.query_radius(snap.pos, stats.range, &mut scratch.nearby);
                let target =
                    find_nearest_hostile(snap.pos, stats.range, &scratch.nearby, &combatants_q);
                if let Some((_, target_pos)) = target {
                    let delta = target_pos - snap.pos;
                    let angle = delta.y.atan2(delta.x);
                    next_angle = Some(angle);

                    if next_cd <= 0.0 {
                        for i in 0..FLAK_BOLT_COUNT {
                            let bolt_angle =
                                calculate_spread_angle(angle, i, FLAK_BOLT_COUNT, FLAK_SPREAD_RAD);
                            let muzzle = snap.pos
                                + Vec2::new(bolt_angle.cos(), bolt_angle.sin()) * stats.hit_radius;
                            commands.spawn((
                                SectorScoped,
                                LaserProjectile {
                                    faction: Faction::Player,
                                    owner_entity: Some(snap.entity),
                                    ammo_type: LaserAmmoType::Plasma,
                                    angle: bolt_angle,
                                    speed: config.laser_speed * 0.95,
                                    traveled: 0.0,
                                    max_range: stats.range + 45.0,
                                    damage: scaled_damage,
                                    is_mortar: false,
                                    splash_radius: 0.0,
                                },
                                Position2D(muzzle),
                                Transform::from_xyz(muzzle.x, muzzle.y, 8.0)
                                    .with_rotation(Quat::from_rotation_z(bolt_angle)),
                            ));
                        }
                        next_cd = stats.fire_delay_secs;
                    }
                }
            }
            TurretKind::RailgunPylon => {
                spatial_index.query_radius(snap.pos, stats.range, &mut scratch.nearby);
                let target =
                    find_nearest_hostile(snap.pos, stats.range, &scratch.nearby, &combatants_q);
                if let Some((_, target_pos)) = target {
                    let delta = target_pos - snap.pos;
                    let angle = delta.y.atan2(delta.x);
                    next_angle = Some(angle);

                    if next_cd <= 0.0 {
                        let beam_end = snap.pos + Vec2::new(angle.cos(), angle.sin()) * stats.range;
                        spatial_index.query_segment(
                            snap.pos,
                            beam_end,
                            RAILGUN_BEAM_HALF_WIDTH + 32.0,
                            &mut scratch.nearby,
                        );
                        scratch.pierced.clear();
                        for &cand in &scratch.nearby {
                            if let Ok((
                                _,
                                cand_c,
                                cand_pos,
                                cand_hp,
                                _,
                                _,
                                _,
                                _,
                                _,
                                _,
                                _,
                                cand_boss,
                                _,
                                (cand_sh_core, _, _),
                            )) = combatants_q.get(cand)
                                && cand_c.is_targetable
                                && !is_destroyed(cand_hp.current)
                                && !cand_boss.is_some_and(Boss::is_invulnerable)
                                && !cand_sh_core.is_some_and(StrongholdCore::is_invulnerable)
                                && Faction::Player.is_hostile_to(cand_c.faction)
                                && line_segment_intersects_circle(
                                    from_bevy_vec2(snap.pos),
                                    from_bevy_vec2(beam_end),
                                    from_bevy_vec2(cand_pos.0),
                                    cand_c.hit_radius + RAILGUN_BEAM_HALF_WIDTH,
                                )
                            {
                                scratch.pierced.push(cand);
                            }
                        }
                        for &hit_entity in &scratch.pierced {
                            apply_combat_hit(
                                CombatHitParams {
                                    attacker_faction: Faction::Player,
                                    owner_entity: Some(snap.entity),
                                    target_entity: hit_entity,
                                    hit_origin: Some(snap.pos),
                                    damage: scaled_damage,
                                    ammo_type: LaserAmmoType::Plasma,
                                },
                                &hit_ctx,
                                &mut combatants_q,
                                &mut hit_msgs,
                                &mut scratch.hit,
                            );
                        }
                        railgun_msgs.write(RailgunFiredMessage {
                            start: snap.pos,
                            end: beam_end,
                        });
                        next_cd = stats.fire_delay_secs;
                    }
                }
            }
            TurretKind::CryoBeacon => {
                if next_pulse <= 0.0 {
                    spatial_index.query_radius(snap.pos, stats.range, &mut scratch.nearby);
                    scratch.cryo_targets.clear();
                    for &cand in &scratch.nearby {
                        if let Ok((
                            _,
                            cand_c,
                            cand_pos,
                            cand_hp,
                            _,
                            _,
                            _,
                            _,
                            _,
                            _,
                            _,
                            cand_boss,
                            _,
                            (cand_sh_core, _, _),
                        )) = combatants_q.get(cand)
                            && cand_c.is_targetable
                            && !is_destroyed(cand_hp.current)
                            && !cand_boss.is_some_and(Boss::is_invulnerable)
                            && !cand_sh_core.is_some_and(StrongholdCore::is_invulnerable)
                            && Faction::Player.is_hostile_to(cand_c.faction)
                            && snap.pos.distance(cand_pos.0) <= stats.range
                        {
                            scratch.cryo_targets.push(cand);
                        }
                    }
                    if !scratch.cryo_targets.is_empty() {
                        for &target_entity in &scratch.cryo_targets {
                            apply_combat_hit(
                                CombatHitParams {
                                    attacker_faction: Faction::Player,
                                    owner_entity: Some(snap.entity),
                                    target_entity,
                                    hit_origin: Some(snap.pos),
                                    damage: scaled_damage,
                                    ammo_type: LaserAmmoType::Cryo,
                                },
                                &hit_ctx,
                                &mut combatants_q,
                                &mut hit_msgs,
                                &mut scratch.hit,
                            );
                        }
                        emp_msgs.write(EmpBurstMessage {
                            pos: snap.pos,
                            radius: stats.range,
                        });
                        next_pulse = stats.fire_delay_secs;
                    }
                }
            }
            TurretKind::ShieldDome => {
                spatial_index.query_radius(snap.pos, stats.range, &mut scratch.nearby);
                let heal_amount = stats.shield_heal_rate * dt;
                for &cand in &scratch.nearby {
                    if let Ok((_, cand_c, cand_pos, cand_hp, cand_sh, ..)) = combatants_q.get(cand)
                        && cand_c.is_targetable
                        && !is_destroyed(cand_hp.current)
                        && cand_c.faction == Faction::Player
                        && cand_sh.max > 0.0
                        && cand_sh.current < cand_sh.max
                        && snap.pos.distance(cand_pos.0) <= stats.range
                    {
                        scratch.shield_heals.push((cand, heal_amount));
                    }
                }
            }
        }

        scratch
            .turret_updates
            .push((snap.entity, next_angle, next_cd, next_pulse));
    }

    for &(entity, maybe_angle, next_cd, next_pulse) in &scratch.turret_updates {
        if let Ok((_, mut turret, mut cd)) = turrets_q.get_mut(entity) {
            if let Some(angle) = maybe_angle {
                turret.aim_angle = angle;
            }
            turret.pulse_timer = next_pulse;
            cd.0 = next_cd;
        }
    }

    for &(ally_entity, amount) in &scratch.shield_heals {
        if let Ok((_, _, _, hp, mut shield, ..)) = combatants_q.get_mut(ally_entity)
            && !is_destroyed(hp.current)
        {
            shield.current = (shield.current + amount).min(shield.max);
        }
    }
}

fn find_nearest_hostile(
    origin: Vec2,
    range: f32,
    nearby: &[Entity],
    combatants_q: &CombatantHitQuery,
) -> Option<(Entity, Vec2)> {
    let mut best_pylon: Option<(Entity, Vec2, f32)> = None;
    let mut best_other: Option<(Entity, Vec2, f32)> = None;
    for &cand in nearby {
        if let Ok((
            _,
            cand_c,
            cand_pos,
            cand_hp,
            _,
            _,
            _,
            _,
            _,
            _,
            _,
            boss,
            pylon,
            (sh_core, sh_pylon, _),
        )) = combatants_q.get(cand)
            && cand_c.is_targetable
            && !is_destroyed(cand_hp.current)
            && !boss.is_some_and(Boss::is_invulnerable)
            && !sh_core.is_some_and(StrongholdCore::is_invulnerable)
            && Faction::Player.is_hostile_to(cand_c.faction)
        {
            let dist = origin.distance(cand_pos.0);
            if dist <= range {
                if pylon.is_some() || sh_pylon.is_some() {
                    if best_pylon.is_none_or(|(_, _, d)| dist < d) {
                        best_pylon = Some((cand, cand_pos.0, dist));
                    }
                } else if best_other.is_none_or(|(_, _, d)| dist < d) {
                    best_other = Some((cand, cand_pos.0, dist));
                }
            }
        }
    }
    best_pylon.or(best_other).map(|(e, p, _)| (e, p))
}

/// Despawns destroyed [`DefenseTurret`] entities in `SimSet::Combat`.
/// For persistent open-sector turrets (`structure_id > 0`), removes them from [`SectorRegistry`]
/// and emits [`OutpostStructureDestroyedMessage`].
pub fn defense_turret_destruction_system(
    mut commands: Commands,
    active_sector: Res<ActiveSector>,
    mut registry: ResMut<SectorRegistry>,
    mut destroyed_writer: MessageWriter<OutpostStructureDestroyedMessage>,
    turrets_q: Query<(Entity, &DefenseTurret, &Position2D, &Health)>,
) {
    for (entity, turret, pos, hp) in &turrets_q {
        if is_destroyed(hp.current) {
            if turret.structure_id > 0 {
                registry.remove_structure(active_sector.current, turret.structure_id);
                destroyed_writer.write(OutpostStructureDestroyedMessage {
                    kind: StructureKind::Turret(turret.kind),
                    position: pos.0,
                });
            }
            commands.entity(entity).despawn();
        }
    }
}
