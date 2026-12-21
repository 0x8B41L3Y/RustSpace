//! Projectile stepping, mortar AoE detonation, homing rocket guidance, and collision resolution.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;
use domain::combat::{check_circle_hit, is_destroyed};
use domain::config::LASER_HIT_RADIUS;
use domain::math::distance;
use domain::models::{Faction, LaserAmmoType};
use domain::projectile::{TargetCandidate, calculate_homing_step, find_nearest_target_in_cone};
use domain::quests::QuestId;

use crate::components::{Boss, HomingRocket, LaserProjectile, Position2D, StrongholdCore};
use crate::messages::{MortarExplodedMessage, RocketExplodedMessage};
use crate::resources::{PlayerLoadout, SpatialIndex, WorldConfig};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::combat::{
    CombatHitContext, CombatHitMessages, CombatHitParams, CombatHitScratch, CombatantHitQuery,
    apply_combat_hit,
};
use super::quests::QuestTracker;

const MORTAR_SPLASH_DAMAGE_MULT: f32 = 0.5;
const ROCKET_ACQUISITION_RANGE: f32 = 1200.0;

/// Reusable scratch buffers eliminating 60 Hz heap allocations in [`step_projectiles_system`].
#[derive(Default)]
pub struct ProjectileStepScratch {
    candidates: Vec<Entity>,
    splash_targets: Vec<Entity>,
    hit: CombatHitScratch,
}

/// Reusable scratch buffers eliminating 60 Hz heap allocations in [`step_homing_rockets_system`].
#[derive(Default)]
pub struct HomingRocketScratch {
    candidates: Vec<Entity>,
    domain_candidates: Vec<TargetCandidate>,
    hit: CombatHitScratch,
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct ProjectileStepResources<'w> {
    time: Res<'w, Time<Fixed>>,
    config: Res<'w, WorldConfig>,
    loadout: Res<'w, PlayerLoadout>,
    spatial_index: Res<'w, SpatialIndex>,
    mortar_messages: MessageWriter<'w, MortarExplodedMessage>,
}

/// Steps all laser/mortar projectiles and resolves direct, splash, elemental, and thorns hits
/// against any hostile [`crate::Combatant`] via [`SpatialIndex`].
pub fn step_projectiles_system(
    mut commands: Commands,
    mut res: ProjectileStepResources,
    mut hit_msgs: CombatHitMessages,
    mut quest: QuestTracker,
    mut proj_q: Query<(Entity, &mut Position2D, &mut LaserProjectile)>,
    mut combatants_q: CombatantHitQuery,
    mut scratch: Local<ProjectileStepScratch>,
) {
    if proj_q.is_empty() {
        return;
    }

    let time = &res.time;
    let config = &res.config;
    let loadout = &res.loadout;
    let spatial_index = &res.spatial_index;
    let mortar_messages = &mut res.mortar_messages;
    let dt = time.delta_secs();
    let bounds = config.world_bounds();
    let hit_ctx = CombatHitContext {
        now_secs: time.elapsed_secs_f64(),
        config,
        player_shield_damage_ratio: loadout.shield_damage_ratio(),
        player_thorns_ratio: loadout.thorns_damage_ratio(),
        spatial_index,
    };
    let scratch = &mut *scratch;

    for (proj_entity, mut proj_pos, mut proj) in &mut proj_q {
        let step = proj.speed * dt;
        let dir = Vec2::new(proj.angle.cos(), proj.angle.sin());
        proj_pos.0 += dir * step;
        proj.traveled += step;

        let mut hit_target: Option<Entity> = None;
        spatial_index.query_radius(proj_pos.0, LASER_HIT_RADIUS, &mut scratch.candidates);

        for &cand_entity in &scratch.candidates {
            if let Ok((
                _,
                combatant,
                target_pos,
                health,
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
            )) = combatants_q.get(cand_entity)
                && combatant.is_targetable
                && !is_destroyed(health.current)
                && !boss.is_some_and(Boss::is_invulnerable)
                && !sh_core.is_some_and(StrongholdCore::is_invulnerable)
                && proj.faction.is_hostile_to(combatant.faction)
                && check_circle_hit(
                    from_bevy_vec2(proj_pos.0),
                    LASER_HIT_RADIUS,
                    from_bevy_vec2(target_pos.0),
                    combatant.hit_radius,
                )
            {
                hit_target = Some(cand_entity);
                break;
            }
        }

        let expired = proj.traveled >= proj.max_range;
        if let Some(target_entity) = hit_target
            && apply_combat_hit(
                CombatHitParams {
                    attacker_faction: proj.faction,
                    owner_entity: proj.owner_entity,
                    target_entity,
                    hit_origin: Some(proj_pos.0 - dir * 16.0),
                    damage: proj.damage,
                    ammo_type: proj.ammo_type,
                },
                &hit_ctx,
                &mut combatants_q,
                &mut hit_msgs,
                &mut scratch.hit,
            )
            && proj.faction == Faction::Player
            && proj.ammo_type != LaserAmmoType::Plasma
        {
            quest.complete(QuestId::ElementalAmmo);
        }

        if proj.is_mortar && (hit_target.is_some() || expired) {
            let det_pos = proj_pos.0;
            let splash_dmg = proj.damage * MORTAR_SPLASH_DAMAGE_MULT;

            spatial_index.query_radius(det_pos, proj.splash_radius, &mut scratch.candidates);
            scratch.splash_targets.clear();
            for &cand_entity in &scratch.candidates {
                if Some(cand_entity) == hit_target {
                    continue;
                }
                if let Ok((
                    _,
                    combatant,
                    target_pos,
                    health,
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
                )) = combatants_q.get(cand_entity)
                    && combatant.is_targetable
                    && !is_destroyed(health.current)
                    && !boss.is_some_and(Boss::is_invulnerable)
                    && !sh_core.is_some_and(StrongholdCore::is_invulnerable)
                    && proj.faction.is_hostile_to(combatant.faction)
                    && distance(from_bevy_vec2(det_pos), from_bevy_vec2(target_pos.0))
                        <= proj.splash_radius
                {
                    scratch.splash_targets.push(cand_entity);
                }
            }

            for &splash_entity in &scratch.splash_targets {
                if apply_combat_hit(
                    CombatHitParams {
                        attacker_faction: proj.faction,
                        owner_entity: proj.owner_entity,
                        target_entity: splash_entity,
                        hit_origin: Some(det_pos),
                        damage: splash_dmg,
                        ammo_type: proj.ammo_type,
                    },
                    &hit_ctx,
                    &mut combatants_q,
                    &mut hit_msgs,
                    &mut scratch.hit,
                ) && proj.faction == Faction::Player
                    && proj.ammo_type != LaserAmmoType::Plasma
                {
                    quest.complete(QuestId::ElementalAmmo);
                }
            }

            mortar_messages.write(MortarExplodedMessage {
                pos: det_pos,
                radius: proj.splash_radius,
            });
        }

        if hit_target.is_some() || expired || !bounds.contains(from_bevy_vec2(proj_pos.0)) {
            commands.entity(proj_entity).despawn();
        }
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct HomingRocketResources<'w> {
    time: Res<'w, Time<Fixed>>,
    config: Res<'w, WorldConfig>,
    loadout: Res<'w, PlayerLoadout>,
    spatial_index: Res<'w, SpatialIndex>,
    rocket_messages: MessageWriter<'w, RocketExplodedMessage>,
}

/// Steers active homing rockets toward the best hostile [`crate::Combatant`] in cone via
/// [`SpatialIndex`] and detonates on impact or expiry.
pub fn step_homing_rockets_system(
    mut commands: Commands,
    mut res: HomingRocketResources,
    mut hit_msgs: CombatHitMessages,
    mut rocket_q: Query<(Entity, &mut Position2D, &mut Transform, &mut HomingRocket)>,
    mut combatants_q: CombatantHitQuery,
    mut scratch: Local<HomingRocketScratch>,
) {
    if rocket_q.is_empty() {
        return;
    }

    let time = &res.time;
    let config = &res.config;
    let loadout = &res.loadout;
    let spatial_index = &res.spatial_index;
    let rocket_messages = &mut res.rocket_messages;
    let dt = time.delta_secs();
    let bounds = config.world_bounds();
    let hit_ctx = CombatHitContext {
        now_secs: time.elapsed_secs_f64(),
        config,
        player_shield_damage_ratio: loadout.shield_damage_ratio(),
        player_thorns_ratio: loadout.thorns_damage_ratio(),
        spatial_index,
    };
    let scratch = &mut *scratch;

    for (rocket_entity, mut pos, mut transform, mut rocket) in &mut rocket_q {
        rocket.remaining_lifetime -= dt;

        // Acquire nearest hostile combatant within 1200px cone via SpatialIndex
        spatial_index.query_radius(pos.0, ROCKET_ACQUISITION_RANGE, &mut scratch.candidates);
        scratch.domain_candidates.clear();
        for &cand_entity in &scratch.candidates {
            if let Ok((_, combatant, cpos, health, _, _, _, _, _, _, _, boss, _, (sh_core, _, _))) =
                combatants_q.get(cand_entity)
                && combatant.is_targetable
                && !is_destroyed(health.current)
                && !boss.is_some_and(Boss::is_invulnerable)
                && !sh_core.is_some_and(StrongholdCore::is_invulnerable)
                && rocket.faction.is_hostile_to(combatant.faction)
                && !(combatant.faction == Faction::Player
                    && config.is_in_safe_zone(from_bevy_vec2(cpos.0)))
            {
                scratch.domain_candidates.push(TargetCandidate {
                    id: cand_entity.to_bits(),
                    position: from_bevy_vec2(cpos.0),
                });
            }
        }

        let target_pos = find_nearest_target_in_cone(
            from_bevy_vec2(pos.0),
            rocket.angle,
            FRAC_PI_2,
            ROCKET_ACQUISITION_RANGE,
            &scratch.domain_candidates,
        )
        .and_then(|id| scratch.domain_candidates.iter().find(|c| c.id == id))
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

        // Impact check against nearby hostile combatants via SpatialIndex
        spatial_index.query_radius(pos.0, rocket.impact_radius, &mut scratch.candidates);
        let mut hit_target: Option<Entity> = None;
        for &cand_entity in &scratch.candidates {
            if let Ok((_, combatant, cpos, health, _, _, _, _, _, _, _, boss, _, (sh_core, _, _))) =
                combatants_q.get(cand_entity)
                && combatant.is_targetable
                && !is_destroyed(health.current)
                && !boss.is_some_and(Boss::is_invulnerable)
                && !sh_core.is_some_and(StrongholdCore::is_invulnerable)
                && rocket.faction.is_hostile_to(combatant.faction)
                && check_circle_hit(
                    from_bevy_vec2(pos.0),
                    rocket.impact_radius,
                    from_bevy_vec2(cpos.0),
                    combatant.hit_radius,
                )
            {
                hit_target = Some(cand_entity);
                break;
            }
        }

        if let Some(target_entity) = hit_target {
            let approach = Vec2::new(rocket.angle.cos(), rocket.angle.sin());
            apply_combat_hit(
                CombatHitParams {
                    attacker_faction: rocket.faction,
                    owner_entity: None,
                    target_entity,
                    hit_origin: Some(pos.0 - approach * 16.0),
                    damage: rocket.damage,
                    ammo_type: LaserAmmoType::Plasma,
                },
                &hit_ctx,
                &mut combatants_q,
                &mut hit_msgs,
                &mut scratch.hit,
            );
        }

        if hit_target.is_some()
            || rocket.remaining_lifetime <= 0.0
            || !bounds.contains(from_bevy_vec2(pos.0))
        {
            rocket_messages.write(RocketExplodedMessage { pos: pos.0 });
            commands.entity(rocket_entity).despawn();
        }
    }
}
