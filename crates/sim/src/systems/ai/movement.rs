//! Alien behavior selection, squad aggro propagation, and archetype steering.

use std::f32::consts::TAU;

use bevy::prelude::*;
use domain::ai::{
    SNIPER_RANGE, SWARMER_LUNGE_SPEED_MULT, calculate_chase_velocity, calculate_strafe_velocity,
    determine_alien_behavior,
};
use domain::combat::is_destroyed;
use domain::config::alien_stats;
use domain::defense::WARP_CORE_POSITION;
use domain::math::calculate_angle;
use domain::models::{AlienBehavior, AlienType, Faction, Position};
use domain::movement::clamp_to_world_bounds;
use domain::sector::SectorId;
use domain::spawn::SQUAD_SHARED_AGGRO_RANGE;
use domain::status_effects::calculate_effective_enemy_speed;

use crate::components::{
    Alien, AlienWander, CombatDamageTimer, Combatant, FireCooldown, Health, JuggernautBarrage,
    Position2D, RaiderTarget, ShieldTether, SniperTelegraph, SquadMember, StatusEffects,
    SwarmerLunge,
};
use crate::messages::TelegraphCueMessage;
use crate::resources::{ActiveSector, SimRng, SpatialIndex, WorldConfig};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::attacks::{AlienAttackContext, AlienAttackState, run_alien_attacks};

const FRONTIER_BAY_DAMAGE_SCALE: f32 = 0.75;
const SQUAD_AGGRO_DAMAGE_MEMORY_SECS: f32 = 2.0;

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

struct HostileTargetProbe {
    origin: Vec2,
    faction: Faction,
    radius: f32,
    active_safe_zone: Option<domain::Rect>,
}

fn find_nearest_hostile_target(
    probe: HostileTargetProbe,
    spatial_index: &SpatialIndex,
    target_q: &AlienAiTargetQuery,
    candidates: &mut Vec<Entity>,
) -> Option<Vec2> {
    let HostileTargetProbe {
        origin,
        faction,
        radius,
        active_safe_zone,
    } = probe;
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

#[derive(bevy::ecs::system::SystemParam)]
pub struct AlienAiResources<'w> {
    time: Res<'w, Time<Fixed>>,
    active_sector: Res<'w, ActiveSector>,
    config: Res<'w, WorldConfig>,
    spatial_index: Res<'w, SpatialIndex>,
    rng: ResMut<'w, SimRng>,
    telegraph_msgs: MessageWriter<'w, TelegraphCueMessage>,
}

/// Updates alien AI state (chasing, strafing, wandering, safe-zone retreat, Cryo chill slow, heading),
/// propagates `900px` shared squad aggro, fixes `AegisWeaver` double-movement when tethered, and executes
/// per-archetype telegraphed attacks.
pub fn alien_ai_system(
    mut commands: Commands,
    res: AlienAiResources,
    target_q: AlienAiTargetQuery,
    mut alien_q: AlienAiEntityQuery,
    mut scratch: Local<AlienAiScratch>,
) {
    let AlienAiResources {
        time,
        active_sector,
        config,
        spatial_index,
        mut rng,
        mut telegraph_msgs,
    } = res;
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
            HostileTargetProbe {
                origin: pos.0,
                faction: combatant.faction,
                radius: probe_radius,
                active_safe_zone,
            },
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
        jugg_barrage,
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
            HostileTargetProbe {
                origin: alien_pos_comp.0,
                faction: alien_combatant.faction,
                radius: direct_radius,
                active_safe_zone,
            },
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

        run_alien_attacks(
            &mut commands,
            &mut telegraph_msgs,
            &AlienAttackContext {
                entity,
                faction: alien_combatant.faction,
                alien_type: alien.alien_type,
                sector: active_sector.current,
                dt,
                current_pos: alien_pos_comp.0,
                updated_pos: updated_alien_pos,
                nearest_target,
                effective_range,
                frontier_dmg_scale,
                laser_speed: config.laser_speed,
                alien_damage: config.alien_damage,
                shooting_range: config.shooting_range,
            },
            AlienAttackState {
                cooldown,
                telegraph,
                swarmer_lunge,
                jugg_barrage,
            },
        );
    }
}
