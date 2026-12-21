//! Tactical NPC role systems (`AegisWeaver` shield tether, `HiveCarrier` mite spawning,
//! `Sapper` proximity mines) and neutral `AmbientShip` cruising in Frontier Bay.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::prelude::*;
use domain::ai::{
    ShieldHealCandidate, calculate_mine_trigger, calculate_strafe_velocity,
    find_best_shield_heal_target,
};
use domain::combat::is_destroyed;
use domain::config::{BASE_SAFE_ZONE, PLAYER_HIT_RADIUS, alien_hit_radius, alien_stats};
use domain::models::{AlienType, Faction, LaserAmmoType, Position};
use domain::movement::clamp_to_world_bounds;
use domain::sector::{SectorId, sector_definition};
use domain::status_effects::calculate_effective_enemy_speed;

use crate::components::{
    Alien, AmbientShip, AmbientShipKind, Boss, CarrierSpawner, Combatant, DashState, FireCooldown,
    Health, MineLayerCooldown, MiteOwner, Position2D, ProximityMine, SectorScoped, Shield,
    ShieldTether, SquadMember, StatusEffects,
};
use crate::messages::MineDetonatedMessage;
use crate::resources::{NextAlienId, PlayerLoadout, SimRng, SpatialIndex, WorldConfig};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::combat::{
    CombatHitContext, CombatHitMessages, CombatHitParams, CombatHitScratch, CombatantHitQuery,
    apply_combat_hit,
};
use super::spawn_alien_entity;

pub const WEAVER_HEAL_RANGE: f32 = 360.0;
pub const WEAVER_HEAL_PER_SEC: f32 = 450.0;

pub const CARRIER_SPAWN_RANGE: f32 = 750.0;
pub const CARRIER_SPAWN_COOLDOWN_SECS: f32 = 6.5;
pub const CARRIER_MITES_PER_WAVE: u8 = 2;
pub const CARRIER_MAX_ACTIVE_MITES: u8 = 6;

pub const SAPPER_MINE_COOLDOWN_SECS: f32 = 3.5;
pub const MINE_ARM_TIME_SECS: f32 = 1.0;
pub const MINE_LIFETIME_SECS: f32 = 14.0;
pub const MINE_TRIGGER_RADIUS: f32 = 65.0;
pub const MINE_BLAST_RADIUS: f32 = 110.0;
pub const MINE_DAMAGE: f32 = 2_800.0;

/// Spawns neutral `CargoFreighter`s and `BasePatrolDrone`s for `FrontierBay`.
pub(super) fn spawn_frontier_ambient_ships(commands: &mut Commands) {
    let base_center = to_bevy_vec2(BASE_SAFE_ZONE.center());
    let gate_pos = sector_definition(SectorId::FrontierBay)
        .jump_gates
        .first()
        .map_or(Vec2::new(650.0, 3_350.0), |g| to_bevy_vec2(g.position));

    // 2 Cargo Freighters cruising between Base Safe Zone and Sector 1 Jump Gate
    let freighters = [
        (base_center.lerp(gate_pos, 0.22), true, 92.0_f32),
        (base_center.lerp(gate_pos, 0.72), false, 84.0_f32),
    ];
    for (start_pos, heading_to_b, speed) in freighters {
        let target = if heading_to_b { gate_pos } else { base_center };
        let delta = target - start_pos;
        let heading = delta.y.atan2(delta.x);
        commands.spawn((
            SectorScoped,
            AmbientShip {
                kind: AmbientShipKind::CargoFreighter,
                waypoint_a: base_center,
                waypoint_b: gate_pos,
                heading_to_b,
                orbit_angle: 0.0,
                speed,
                heading,
            },
            Position2D(start_pos),
            Transform::from_xyz(start_pos.x, start_pos.y, 2.0)
                .with_rotation(Quat::from_rotation_z(heading)),
        ));
    }

    // 2 Base Patrol Drones orbiting the Safe Zone perimeter
    for angle in [0.0_f32, PI] {
        let offset = Vec2::new(angle.cos() * 470.0, angle.sin() * 365.0);
        let pos = base_center + offset;
        let heading = angle + FRAC_PI_2;
        commands.spawn((
            SectorScoped,
            AmbientShip {
                kind: AmbientShipKind::BasePatrolDrone,
                waypoint_a: base_center,
                waypoint_b: base_center,
                heading_to_b: true,
                orbit_angle: angle,
                speed: 0.35,
                heading,
            },
            Position2D(pos),
            Transform::from_xyz(pos.x, pos.y, 2.5).with_rotation(Quat::from_rotation_z(heading)),
        ));
    }
}

#[derive(Default)]
pub struct WeaverScratch {
    weavers: Vec<(Entity, Faction, Vec2, f32, bool, Option<u64>)>,
    nearby: Vec<Entity>,
    local_candidates: Vec<(Entity, ShieldHealCandidate)>,
    domain_candidates: Vec<ShieldHealCandidate>,
    heal_ops: Vec<(Entity, f32)>,
    tether_updates: Vec<(Entity, Option<(Entity, Vec2)>)>,
}

impl WeaverScratch {
    fn clear_for_tick(&mut self) {
        self.weavers.clear();
        self.nearby.clear();
        self.local_candidates.clear();
        self.domain_candidates.clear();
        self.heal_ops.clear();
        self.tether_updates.clear();
    }
}

type WeaverCombatantRow = (
    Entity,
    &'static Combatant,
    &'static mut Position2D,
    &'static Health,
    &'static mut Shield,
    Option<&'static mut Alien>,
    Option<&'static mut ShieldTether>,
    Option<&'static SquadMember>,
    Option<&'static Boss>,
    Option<&'static StatusEffects>,
);

/// `AegisWeaver` support drone system: queries nearby allied [`Combatant`]s within `360px` via
/// [`SpatialIndex`], orbits the best injured ally, regenerates `450 shield/sec`, and maintains
/// `ShieldTether` for VFX. Never heals or tethers to an invulnerable [`Boss`].
pub fn aegis_weaver_support_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    spatial_index: Res<SpatialIndex>,
    mut scratch: Local<WeaverScratch>,
    mut combatant_q: Query<WeaverCombatantRow>,
) {
    let dt = time.delta_secs();
    let frame_scale = dt * 60.0;
    let bounds = config.world_bounds();

    scratch.clear_for_tick();
    let scratch = &mut *scratch;

    for (e, c, p, hp, _, alien, tether, squad, _, _) in &combatant_q {
        if let Some(a) = alien
            && a.alien_type == AlienType::AegisWeaver
            && !is_destroyed(hp.current)
        {
            scratch.weavers.push((
                e,
                c.faction,
                p.0,
                a.orbit_direction,
                tether.is_some(),
                squad.map(|s| s.squad_id),
            ));
        }
    }

    for i in 0..scratch.weavers.len() {
        let (weaver_entity, weaver_faction, weaver_pos, orbit_dir, had_tether, weaver_squad) =
            scratch.weavers[i];
        spatial_index.query_radius(weaver_pos, WEAVER_HEAL_RANGE, &mut scratch.nearby);
        scratch.local_candidates.clear();
        scratch.domain_candidates.clear();

        for &cand_entity in &scratch.nearby {
            if let Ok((
                _,
                cand_c,
                cand_pos,
                cand_hp,
                cand_sh,
                cand_alien,
                _,
                cand_squad,
                cand_boss,
                _,
            )) = combatant_q.get(cand_entity)
                && cand_c.is_targetable
                && !is_destroyed(cand_hp.current)
                && weaver_faction.is_allied_with(cand_c.faction)
                && !cand_boss.is_some_and(Boss::is_invulnerable)
            {
                let same_squad = weaver_squad.is_some()
                    && cand_squad.is_some_and(|s| Some(s.squad_id) == weaver_squad);
                let cand = ShieldHealCandidate {
                    id: cand_entity.to_bits(),
                    alien_type: cand_alien.map_or(AlienType::Swarmer, |a| a.alien_type),
                    position: from_bevy_vec2(cand_pos.0),
                    shield_current: cand_sh.current,
                    shield_max: cand_sh.max,
                    same_squad,
                };
                scratch.local_candidates.push((cand_entity, cand));
                scratch.domain_candidates.push(cand);
            }
        }

        let best_id = find_best_shield_heal_target(
            weaver_entity.to_bits(),
            from_bevy_vec2(weaver_pos),
            WEAVER_HEAL_RANGE,
            &scratch.domain_candidates,
        );

        if let Some(target_id) = best_id
            && let Some(&(target_entity, target_cand)) = scratch
                .local_candidates
                .iter()
                .find(|(_, c)| c.id == target_id)
        {
            let target_pos = to_bevy_vec2(target_cand.position);
            scratch
                .heal_ops
                .push((target_entity, WEAVER_HEAL_PER_SEC * dt));
            scratch
                .tether_updates
                .push((weaver_entity, Some((target_entity, target_pos))));

            // Move weaver around healed ally only when it already had a tether (avoiding double-step
            // on the transition tick where alien_ai_system already stepped this entity).
            if had_tether
                && let Ok((
                    _,
                    _,
                    mut weaver_pos_comp,
                    _,
                    _,
                    Some(mut weaver_alien),
                    _,
                    _,
                    _,
                    weaver_status,
                )) = combatant_q.get_mut(weaver_entity)
            {
                let base_speed = alien_stats(AlienType::AegisWeaver).chase_speed;
                let effective_speed = weaver_status.map_or(base_speed, |st| {
                    calculate_effective_enemy_speed(base_speed, &st.active)
                });
                let step_speed = effective_speed * frame_scale;
                let vel = calculate_strafe_velocity(
                    from_bevy_vec2(weaver_pos_comp.0),
                    target_cand.position,
                    125.0,
                    step_speed,
                    orbit_dir,
                    25.0,
                );
                let next = clamp_to_world_bounds(
                    Position::new(weaver_pos_comp.0.x + vel.dx, weaver_pos_comp.0.y + vel.dy),
                    bounds,
                );
                if !config.is_in_safe_zone(next) {
                    weaver_pos_comp.0 = to_bevy_vec2(next);
                }
                let delta = target_pos - weaver_pos_comp.0;
                if delta.length_squared() > 1e-4 {
                    weaver_alien.heading = delta.y.atan2(delta.x);
                }
            }
        } else if had_tether {
            scratch.tether_updates.push((weaver_entity, None));
        }
    }

    for &(target_entity, amount) in &scratch.heal_ops {
        if let Ok((_, _, _, hp, mut shield, ..)) = combatant_q.get_mut(target_entity)
            && !is_destroyed(hp.current)
        {
            shield.current = (shield.current + amount).min(shield.max);
        }
    }

    for &(weaver_entity, maybe_tether) in &scratch.tether_updates {
        if let Some((target_entity, target_pos)) = maybe_tether {
            if let Ok((_, _, _, _, _, _, Some(mut existing), ..)) =
                combatant_q.get_mut(weaver_entity)
            {
                existing.target_entity = target_entity;
                existing.target_pos = target_pos;
            } else {
                commands.entity(weaver_entity).insert(ShieldTether {
                    target_entity,
                    target_pos,
                });
            }
        } else {
            commands.entity(weaver_entity).remove::<ShieldTether>();
        }
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct CarrierSpawnResources<'w> {
    time: Res<'w, Time<Fixed>>,
    config: Res<'w, WorldConfig>,
    spatial_index: Res<'w, SpatialIndex>,
    rng: ResMut<'w, SimRng>,
    next_id: ResMut<'w, NextAlienId>,
}

type CarrierRow = (
    Entity,
    &'static Combatant,
    &'static Position2D,
    &'static Health,
    &'static mut CarrierSpawner,
);

/// `HiveCarrier` system: periodically deploys up to `2` `Mite` drones (capped at `6` active per carrier)
/// whenever any hostile [`Combatant`] is within `750px` (outside any active safe zone) via [`SpatialIndex`].
pub fn hive_carrier_spawn_system(
    mut commands: Commands,
    res: CarrierSpawnResources,
    mut nearby: Local<Vec<Entity>>,
    target_q: Query<(&Combatant, &Position2D, &Health), Without<CarrierSpawner>>,
    mut carrier_q: Query<CarrierRow>,
) {
    let CarrierSpawnResources {
        time,
        config,
        spatial_index,
        mut rng,
        mut next_id,
    } = res;
    let dt = time.delta_secs();
    let bounds = config.world_bounds();

    for (carrier_entity, carrier_combatant, carrier_pos, hp, mut spawner) in &mut carrier_q {
        if is_destroyed(hp.current) {
            continue;
        }
        spawner.cooldown = (spawner.cooldown - dt).max(0.0);
        if spawner.cooldown > 0.0 || spawner.active_mites >= CARRIER_MAX_ACTIVE_MITES {
            continue;
        }

        spatial_index.query_radius(carrier_pos.0, CARRIER_SPAWN_RANGE, &mut nearby);
        let has_hostile_in_range = nearby.iter().any(|&cand| {
            let Ok((cand_c, cand_pos, cand_hp)) = target_q.get(cand) else {
                return false;
            };
            cand_c.is_targetable
                && !is_destroyed(cand_hp.current)
                && carrier_combatant.faction.is_hostile_to(cand_c.faction)
                && !(cand_c.faction == Faction::Player
                    && config.is_in_safe_zone(from_bevy_vec2(cand_pos.0)))
                && carrier_pos.0.distance(cand_pos.0) <= CARRIER_SPAWN_RANGE
        });

        if !has_hostile_in_range {
            continue;
        }

        let remaining_cap = CARRIER_MAX_ACTIVE_MITES.saturating_sub(spawner.active_mites);
        let to_spawn = CARRIER_MITES_PER_WAVE.min(remaining_cap);

        for _ in 0..to_spawn {
            let angle = rng.next_f32() * TAU;
            let raw_pos = carrier_pos.0 + Vec2::new(angle.cos(), angle.sin()) * 46.0;
            let clamped = to_bevy_vec2(clamp_to_world_bounds(from_bevy_vec2(raw_pos), bounds));

            let mite_entity = spawn_alien_entity(
                &mut commands,
                AlienType::Mite,
                clamped,
                &mut next_id,
                &mut rng,
            );
            commands.entity(mite_entity).insert((
                MiteOwner(carrier_entity),
                Combatant {
                    faction: carrier_combatant.faction,
                    hit_radius: alien_hit_radius(AlienType::Mite),
                    is_targetable: true,
                },
                Transform::from_xyz(clamped.x, clamped.y, 5.5)
                    .with_rotation(Quat::from_rotation_z(angle)),
                FireCooldown(0.4 + rng.next_f32() * 0.5),
            ));

            spawner.active_mites = spawner.active_mites.saturating_add(1);
        }

        spawner.cooldown = CARRIER_SPAWN_COOLDOWN_SECS;
    }
}

#[derive(Default)]
pub struct SapperScratch {
    nearby: Vec<Entity>,
    blast_targets: Vec<Entity>,
    hit: CombatHitScratch,
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct SapperMineResources<'w> {
    time: Res<'w, Time<Fixed>>,
    config: Res<'w, WorldConfig>,
    loadout: Res<'w, PlayerLoadout>,
    spatial_index: Res<'w, SpatialIndex>,
    mine_det_msgs: MessageWriter<'w, MineDetonatedMessage>,
}

/// `Sapper` mine-laying & `ProximityMine` arming/detonation system using [`SpatialIndex`]
/// to detect and damage any hostile [`Combatant`] in trigger/blast radius.
pub fn sapper_mine_system(
    mut commands: Commands,
    mut res: SapperMineResources,
    mut hit_msgs: CombatHitMessages,
    mut scratch: Local<SapperScratch>,
    mut sapper_cd_q: Query<(Entity, &mut MineLayerCooldown)>,
    mut mines_q: Query<(Entity, &Position2D, &mut ProximityMine)>,
    mut combatants_q: CombatantHitQuery,
) {
    let time = &res.time;
    let config = &res.config;
    let loadout = &res.loadout;
    let spatial_index = &res.spatial_index;
    let mine_det_msgs = &mut res.mine_det_msgs;
    let dt = time.delta_secs();
    let now_secs = time.elapsed_secs_f64();
    let hit_ctx = CombatHitContext {
        now_secs,
        config,
        player_shield_damage_ratio: loadout.shield_damage_ratio(),
        player_thorns_ratio: loadout.thorns_damage_ratio(),
        spatial_index,
    };
    let scratch = &mut *scratch;

    // 1. Sappers deploy proximity mines while engaged with any hostile Combatant
    for (sapper_entity, mut cd) in &mut sapper_cd_q {
        let Ok((_, sapper_c, sapper_pos, sapper_hp, ..)) = combatants_q.get(sapper_entity) else {
            continue;
        };
        if is_destroyed(sapper_hp.current) {
            continue;
        }
        cd.0 = (cd.0 - dt).max(0.0);
        if cd.0 > 0.0 {
            continue;
        }

        let sapper_pos_v = sapper_pos.0;
        let sapper_faction = sapper_c.faction;
        spatial_index.query_radius(
            sapper_pos_v,
            config.alien_detection_range,
            &mut scratch.nearby,
        );
        let has_hostile = scratch.nearby.iter().any(|&cand| {
            let Ok((_, cand_c, cand_pos, cand_hp, ..)) = combatants_q.get(cand) else {
                return false;
            };
            cand_c.is_targetable
                && !is_destroyed(cand_hp.current)
                && sapper_faction.is_hostile_to(cand_c.faction)
                && !(cand_c.faction == Faction::Player
                    && config.is_in_safe_zone(from_bevy_vec2(cand_pos.0)))
                && sapper_pos_v.distance(cand_pos.0) <= config.alien_detection_range
        });

        if has_hostile {
            commands.spawn((
                SectorScoped,
                ProximityMine {
                    faction: sapper_faction,
                    arm_timer: MINE_ARM_TIME_SECS,
                    lifetime: MINE_LIFETIME_SECS,
                    trigger_radius: MINE_TRIGGER_RADIUS,
                    blast_radius: MINE_BLAST_RADIUS,
                    damage: MINE_DAMAGE,
                },
                Position2D(sapper_pos_v),
                Transform::from_xyz(sapper_pos_v.x, sapper_pos_v.y, 4.5),
            ));
            cd.0 = SAPPER_MINE_COOLDOWN_SECS;
        }
    }

    // 2. Tick active mines and detonate on armed hostile Combatant proximity
    for (mine_entity, mine_pos, mut mine) in &mut mines_q {
        mine.arm_timer = (mine.arm_timer - dt).max(0.0);
        mine.lifetime -= dt;

        if mine.lifetime <= 0.0 {
            commands.entity(mine_entity).despawn();
            continue;
        }

        if mine.arm_timer > 0.0 {
            continue;
        }

        spatial_index.query_radius(mine_pos.0, mine.trigger_radius + 64.0, &mut scratch.nearby);
        let triggered_entity = scratch.nearby.iter().copied().find(|&cand| {
            let Ok((_, cand_c, cand_pos, cand_hp, _, _, _, cand_dash, ..)) = combatants_q.get(cand)
            else {
                return false;
            };
            if !cand_c.is_targetable
                || is_destroyed(cand_hp.current)
                || !mine.faction.is_hostile_to(cand_c.faction)
                || cand_dash.is_some_and(DashState::is_dashing)
                || (cand_c.faction == Faction::Player
                    && config.is_in_safe_zone(from_bevy_vec2(cand_pos.0)))
            {
                return false;
            }
            let effective_trigger =
                (mine.trigger_radius + (cand_c.hit_radius - PLAYER_HIT_RADIUS)).max(24.0);
            calculate_mine_trigger(
                from_bevy_vec2(mine_pos.0),
                from_bevy_vec2(cand_pos.0),
                mine.arm_timer,
                effective_trigger,
            )
        });

        if let Some(trigger_target) = triggered_entity {
            spatial_index.query_radius(mine_pos.0, mine.blast_radius, &mut scratch.nearby);
            scratch.blast_targets.clear();
            for &cand in &scratch.nearby {
                if let Ok((_, cand_c, cand_pos, cand_hp, ..)) = combatants_q.get(cand)
                    && cand_c.is_targetable
                    && !is_destroyed(cand_hp.current)
                    && mine.faction.is_hostile_to(cand_c.faction)
                    && (cand == trigger_target
                        || mine_pos.0.distance(cand_pos.0) <= mine.blast_radius)
                {
                    scratch.blast_targets.push(cand);
                }
            }
            if !scratch.blast_targets.contains(&trigger_target) {
                scratch.blast_targets.push(trigger_target);
            }

            for &target_entity in &scratch.blast_targets {
                apply_combat_hit(
                    CombatHitParams {
                        attacker_faction: mine.faction,
                        owner_entity: None,
                        target_entity,
                        hit_origin: Some(mine_pos.0),
                        damage: mine.damage,
                        ammo_type: LaserAmmoType::Plasma,
                    },
                    &hit_ctx,
                    &mut combatants_q,
                    &mut hit_msgs,
                    &mut scratch.hit,
                );
            }

            mine_det_msgs.write(MineDetonatedMessage {
                pos: mine_pos.0,
                radius: mine.blast_radius,
            });
            commands.entity(mine_entity).despawn();
        }
    }
}

/// Steps neutral `AmbientShip`s cruising in Frontier Bay (`CargoFreighter`s & `BasePatrolDrone`s).
pub fn ambient_ships_system(
    time: Res<Time<Fixed>>,
    mut ships_q: Query<(&mut AmbientShip, &mut Position2D)>,
) {
    let dt = time.delta_secs();

    for (mut ship, mut pos) in &mut ships_q {
        match ship.kind {
            AmbientShipKind::CargoFreighter => {
                let target = if ship.heading_to_b {
                    ship.waypoint_b
                } else {
                    ship.waypoint_a
                };
                let to_target = target - pos.0;
                let dist = to_target.length();
                if dist <= 40.0 {
                    ship.heading_to_b = !ship.heading_to_b;
                } else {
                    let dir = to_target / dist;
                    pos.0 += dir * (ship.speed * dt).min(dist);
                    ship.heading = dir.y.atan2(dir.x);
                }
            }
            AmbientShipKind::BasePatrolDrone => {
                ship.orbit_angle = (ship.orbit_angle + ship.speed * dt).rem_euclid(TAU);
                let rx = 470.0_f32;
                let ry = 365.0_f32;
                pos.0 = ship.waypoint_a
                    + Vec2::new(ship.orbit_angle.cos() * rx, ship.orbit_angle.sin() * ry);
                let tangent = Vec2::new(-ship.orbit_angle.sin() * rx, ship.orbit_angle.cos() * ry);
                ship.heading = tangent.y.atan2(tangent.x);
            }
        }
    }
}
