//! Hostile perimeter Alien Defense Turret targeting and firing system (`SimSet::Weapons`).

use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::math::calculate_angle;
use domain::models::{Faction, LaserAmmoType};
use domain::projectile::calculate_spread_angle;
use domain::stronghold::{AlienTurretKind, alien_turret_stats};

use crate::components::{
    AlienDefenseTurret, DashState, Health, LaserProjectile, Position2D, SectorScoped,
};
use crate::from_bevy_vec2;
use crate::resources::{PlayerLoadout, SpatialIndex, WorldConfig};

use super::super::combat::{
    CombatHitContext, CombatHitMessages, CombatHitParams, CombatHitScratch, CombatantHitQuery,
    apply_combat_hit,
};

const ALIEN_TURRET_PLASMA_SPREAD_RAD: f32 = 0.14;

#[derive(Default)]
pub struct AlienTurretScratch {
    turrets: Vec<(Entity, AlienTurretKind, Vec2, f32)>,
    candidates: Vec<Entity>,
    updates: Vec<(Entity, f32, f32, f32, Option<Vec2>)>,
    beam_hits: Vec<(Entity, Entity, f32)>,
    projectiles: Vec<(Entity, Vec2, f32, f32, f32, f32)>,
    hit: CombatHitScratch,
}

type AlienTurretQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut AlienDefenseTurret,
        &'static Position2D,
        &'static Health,
    ),
>;

#[derive(bevy::ecs::system::SystemParam)]
pub struct AlienTurretResources<'w> {
    time: Res<'w, Time<Fixed>>,
    config: Res<'w, WorldConfig>,
    loadout: Res<'w, PlayerLoadout>,
    spatial_index: Res<'w, SpatialIndex>,
}

/// Hostile perimeter Alien Defense Turret targeting and firing system (`SimSet::Weapons`).
pub fn alien_defense_turret_system(
    mut commands: Commands,
    res: AlienTurretResources,
    mut scratch: Local<AlienTurretScratch>,
    mut param_set: ParamSet<(AlienTurretQuery, CombatantHitQuery)>,
    mut hit_msgs: CombatHitMessages,
) {
    let time = &res.time;
    let config = &res.config;
    let loadout = &res.loadout;
    let spatial_index = &res.spatial_index;
    let dt = time.delta_secs();
    let active_safe_zone = config.active_safe_zone();
    let hit_ctx = CombatHitContext {
        now_secs: time.elapsed_secs_f64(),
        config,
        player_shield_damage_ratio: loadout.shield_damage_ratio(),
        player_thorns_ratio: loadout.thorns_damage_ratio(),
        spatial_index,
    };
    let scratch = &mut *scratch;

    scratch.turrets.clear();
    scratch.updates.clear();
    scratch.beam_hits.clear();
    scratch.projectiles.clear();

    for (entity, mut turret, pos, hp) in &mut param_set.p0() {
        turret.fire_cooldown = (turret.fire_cooldown - dt).max(0.0);
        if turret.beam_flash_timer > 0.0 {
            turret.beam_flash_timer = (turret.beam_flash_timer - dt).max(0.0);
            if turret.beam_flash_timer <= 0.0 {
                turret.beam_target = None;
            }
        }
        if !is_destroyed(hp.current) {
            scratch
                .turrets
                .push((entity, turret.kind, pos.0, turret.fire_cooldown));
        }
    }

    if scratch.turrets.is_empty() {
        return;
    }

    {
        let mut combatants_q = param_set.p1();
        for i in 0..scratch.turrets.len() {
            let (t_entity, kind, t_pos, cooldown) = scratch.turrets[i];
            let stats = alien_turret_stats(kind);
            scratch.candidates.clear();
            spatial_index.query_radius(t_pos, stats.range, &mut scratch.candidates);

            let mut best: Option<(Entity, Vec2, f32)> = None;
            for &cand in &scratch.candidates {
                if let Ok((_, combatant, c_pos, c_hp, _, _, _, dash, ..)) = combatants_q.get(cand) {
                    if !combatant.is_targetable
                        || is_destroyed(c_hp.current)
                        || !Faction::Enemy.is_hostile_to(combatant.faction)
                        || dash.is_some_and(DashState::is_dashing)
                    {
                        continue;
                    }
                    if let Some(sz) = active_safe_zone
                        && combatant.faction == Faction::Player
                        && sz.contains(from_bevy_vec2(c_pos.0))
                    {
                        continue;
                    }
                    let dist = t_pos.distance(c_pos.0);
                    if dist <= stats.range && best.is_none_or(|(_, _, bd)| dist < bd) {
                        best = Some((cand, c_pos.0, dist));
                    }
                }
            }

            if let Some((target_ent, target_pos, _)) = best {
                let aim = calculate_angle(from_bevy_vec2(t_pos), from_bevy_vec2(target_pos));
                if cooldown <= 0.0 {
                    match kind {
                        AlienTurretKind::PlasmaBattery => {
                            let burst = stats.burst_count.max(1);
                            for b in 0..burst {
                                let angle = calculate_spread_angle(
                                    aim,
                                    b,
                                    burst,
                                    ALIEN_TURRET_PLASMA_SPREAD_RAD,
                                );
                                let muzzle = t_pos
                                    + Vec2::new(angle.cos(), angle.sin())
                                        * (stats.hit_radius + 6.0);
                                scratch.projectiles.push((
                                    t_entity,
                                    muzzle,
                                    angle,
                                    stats.projectile_speed,
                                    stats.range * 1.15,
                                    stats.damage,
                                ));
                            }
                            scratch
                                .updates
                                .push((t_entity, aim, stats.fire_delay_secs, 0.0, None));
                        }
                        AlienTurretKind::BeamPylon => {
                            scratch.beam_hits.push((t_entity, target_ent, stats.damage));
                            scratch.updates.push((
                                t_entity,
                                aim,
                                stats.fire_delay_secs,
                                0.22,
                                Some(target_pos),
                            ));
                        }
                    }
                } else {
                    scratch.updates.push((t_entity, aim, cooldown, 0.0, None));
                }
            }
        }

        for &(t_entity, target_ent, dmg) in &scratch.beam_hits {
            apply_combat_hit(
                CombatHitParams {
                    attacker_faction: Faction::Enemy,
                    owner_entity: Some(t_entity),
                    target_entity: target_ent,
                    hit_origin: None,
                    damage: dmg,
                    ammo_type: LaserAmmoType::Plasma,
                },
                &hit_ctx,
                &mut combatants_q,
                &mut hit_msgs,
                &mut scratch.hit,
            );
        }
    }

    let mut turrets_p0 = param_set.p0();
    for &(t_entity, aim, next_cd, flash_t, beam_t) in &scratch.updates {
        if let Ok((_, mut turret, _, _)) = turrets_p0.get_mut(t_entity) {
            turret.aim_angle = aim;
            turret.fire_cooldown = next_cd;
            if flash_t > 0.0 {
                turret.beam_flash_timer = flash_t;
                turret.beam_target = beam_t;
            }
        }
    }

    for &(owner, muzzle, angle, speed, max_range, damage) in &scratch.projectiles {
        commands.spawn((
            SectorScoped,
            LaserProjectile {
                faction: Faction::Enemy,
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
            Position2D(muzzle),
            Transform::from_xyz(muzzle.x, muzzle.y, 7.6)
                .with_rotation(Quat::from_rotation_z(angle)),
        ));
    }
}
