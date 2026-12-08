//! Galaxy Gate Tower Defense systems: Warp Core spawning, turret placement/selling,
//! turret combat & support AI, escalating wave director, and core destruction evacuation.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::{is_destroyed, line_segment_intersects_circle};
use domain::config::BASE_SAFE_ZONE;
use domain::defense::{
    DEFENSE_PREP_DURATION_SECS, TurretKind, WARP_CORE_HIT_RADIUS, WARP_CORE_MAX_HP,
    WARP_CORE_MAX_SHIELD, WARP_CORE_POSITION, can_place_turret, generate_defense_wave,
    turret_sell_refund, turret_stats, wave_clear_reward,
};
use domain::fleet::calculate_escort_slot_position;
use domain::industry::StructureKind;
use domain::models::{Faction, LaserAmmoType, Position};
use domain::movement::clamp_to_world_bounds;
use domain::projectile::calculate_spread_angle;
use domain::sector::SectorId;

use crate::components::{
    Alien, AlliedShieldTether, AmbientShip, AsteroidNode, BaseSafeZone, CombatDamageTimer,
    Combatant, DashState, DefenseTurret, FireCooldown, FleetOrder, FleetUnit, Health, HomingRocket,
    JumpGate, LaserProjectile, LastHitTime, LootPickup, MiningBot, MiningHub, OutpostFactory,
    Player, Position2D, ProximityMine, Shield, WarpCore,
};
use crate::messages::{
    DefenseCoreDestroyedMessage, DefenseWaveClearedMessage, DefenseWaveStartedMessage,
    EmpBurstMessage, OutpostStructureDestroyedMessage, PlaceTurretMessage, RailgunFiredMessage,
    SectorChangedMessage, SellTurretMessage, StartDefenseWaveEarlyMessage,
};
use crate::resources::{
    ActiveSector, AmmoStock, DefensePhase, DefenseWaveState, FleetCommandState, NextAlienId,
    PendingAlienRespawns, PendingBonusBoxRespawns, PlayerLoadout, PlayerProgression,
    SectorRegistry, SimRng, SpatialIndex, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::combat::{CombatHitMessages, CombatantHitQuery, apply_combat_hit};
use super::sectors::populate_sector_entities;
use super::spawn_alien_entity;

const FLAK_BOLT_COUNT: usize = 4;
const FLAK_SPREAD_RAD: f32 = 0.24;
const RAILGUN_BEAM_HALF_WIDTH: f32 = 16.0;

/// Four perimeter rift spawn anchors around the `3200 x 2400` Defense Gate arena.
const PERIMETER_RIFTS: [Vec2; 4] = [
    Vec2::new(1_600.0, 2_280.0), // North Rift
    Vec2::new(1_600.0, 120.0),   // South Rift
    Vec2::new(140.0, 1_200.0),   // West Rift
    Vec2::new(3_060.0, 1_200.0), // East Rift
];

/// Spawns the central `WarpCore` entity in `SectorId::DefenseGate`.
pub(super) fn spawn_warp_core(commands: &mut Commands) {
    let pos = to_bevy_vec2(WARP_CORE_POSITION);
    commands.spawn((
        WarpCore,
        Combatant {
            faction: Faction::Player,
            hit_radius: WARP_CORE_HIT_RADIUS,
            is_targetable: true,
        },
        Position2D(pos),
        Transform::from_xyz(pos.x, pos.y, 6.0),
        Health {
            current: WARP_CORE_MAX_HP,
            max: WARP_CORE_MAX_HP,
        },
        Shield {
            current: WARP_CORE_MAX_SHIELD,
            max: WARP_CORE_MAX_SHIELD,
        },
        CombatDamageTimer::default(),
    ));
}

fn begin_defense_wave(
    defense_state: &mut DefenseWaveState,
    wave_started_msgs: &mut MessageWriter<DefenseWaveStartedMessage>,
) {
    let wave = defense_state.wave_number.max(1);
    let plan = generate_defense_wave(wave);
    defense_state.wave_number = wave;
    defense_state.phase = DefensePhase::Combat;
    defense_state.enemies_remaining_to_spawn = plan.enemies;
    defense_state.spawn_interval_secs = plan.spawn_interval_secs;
    defense_state.spawn_timer = 0.0;
    wave_started_msgs.write(DefenseWaveStartedMessage { wave });
}

/// Processes [`PlaceTurretMessage`], [`SellTurretMessage`], and [`StartDefenseWaveEarlyMessage`].
/// Runs in `Update` so placement clicks and UI buttons respond on the same frame.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn process_defense_commands_system(
    mut commands: Commands,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    mut progression: ResMut<PlayerProgression>,
    mut defense_state: ResMut<DefenseWaveState>,
    mut place_msgs: MessageReader<PlaceTurretMessage>,
    mut sell_msgs: MessageReader<SellTurretMessage>,
    mut start_early_msgs: MessageReader<StartDefenseWaveEarlyMessage>,
    mut wave_started_msgs: MessageWriter<DefenseWaveStartedMessage>,
    core_q: Query<&Position2D, With<WarpCore>>,
    turrets_q: Query<(Entity, &DefenseTurret, &Position2D, &Health), Without<WarpCore>>,
) {
    if active_sector.current != SectorId::DefenseGate {
        place_msgs.clear();
        sell_msgs.clear();
        start_early_msgs.clear();
        return;
    }

    // Ensure defense state is initialized if player just entered DefenseGate this frame
    if !defense_state.active {
        defense_state.active = true;
        defense_state.wave_number = 1;
        defense_state.phase = DefensePhase::Prep {
            remaining_secs: DEFENSE_PREP_DURATION_SECS,
        };
        defense_state.enemies_remaining_to_spawn.clear();
        defense_state.spawn_timer = 0.0;
    }

    // 1. Sell / Dismantle Turrets (70% refund)
    let mut sold_entities: Vec<Entity> = Vec::new();
    for msg in sell_msgs.read() {
        if sold_entities.contains(&msg.entity) {
            continue;
        }
        if let Ok((entity, turret, _, hp)) = turrets_q.get(msg.entity)
            && !is_destroyed(hp.current)
        {
            let (c_ref, s_ref) = turret_sell_refund(turret.kind);
            progression.credits = progression.credits.saturating_add(c_ref);
            progression.scrap = progression.scrap.saturating_add(s_ref);
            commands.entity(entity).despawn();
            sold_entities.push(entity);
        }
    }

    // 2. Place New Defense Turrets
    let core_pos = core_q
        .single()
        .map_or(WARP_CORE_POSITION, |p| from_bevy_vec2(p.0));
    let bounds = config.world_bounds();

    let mut existing_positions: Vec<Position> = turrets_q
        .iter()
        .filter(|(e, _, _, hp)| !is_destroyed(hp.current) && !sold_entities.contains(e))
        .map(|(_, _, p, _)| from_bevy_vec2(p.0))
        .collect();

    for msg in place_msgs.read() {
        let stats = turret_stats(msg.kind);
        if progression.credits < stats.credit_cost || progression.scrap < stats.scrap_cost {
            continue;
        }
        let candidate = from_bevy_vec2(msg.position);
        if can_place_turret(candidate, core_pos, &existing_positions, bounds).is_err() {
            continue;
        }

        progression.credits -= stats.credit_cost;
        progression.scrap -= stats.scrap_cost;
        existing_positions.push(candidate);

        commands.spawn((
            DefenseTurret {
                structure_id: 0,
                kind: msg.kind,
                aim_angle: 0.0,
                pulse_timer: 0.0,
            },
            Combatant {
                faction: Faction::Player,
                hit_radius: stats.hit_radius,
                is_targetable: true,
            },
            Position2D(msg.position),
            Transform::from_xyz(msg.position.x, msg.position.y, 6.5),
            Health {
                current: stats.hp,
                max: stats.hp,
            },
            Shield {
                current: stats.shield,
                max: stats.shield,
            },
            CombatDamageTimer::default(),
            FireCooldown(0.0),
        ));
    }

    // 3. Start Defense Wave Early
    if start_early_msgs.read().next().is_some()
        && matches!(defense_state.phase, DefensePhase::Prep { .. })
    {
        begin_defense_wave(&mut defense_state, &mut wave_started_msgs);
    }
}

struct TurretSnapshot {
    entity: Entity,
    kind: TurretKind,
    pos: Vec2,
    fire_cd: f32,
    pulse_timer: f32,
}

/// Runs combat & support AI for all [`DefenseTurret`]s in `SimSet::Weapons` via [`SpatialIndex`].
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn defense_turret_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    loadout: Res<PlayerLoadout>,
    spatial_index: Res<SpatialIndex>,
    mut hit_msgs: CombatHitMessages,
    mut railgun_msgs: MessageWriter<RailgunFiredMessage>,
    mut emp_msgs: MessageWriter<EmpBurstMessage>,
    mut turrets_q: Query<(Entity, &mut DefenseTurret, &mut FireCooldown)>,
    mut combatants_q: CombatantHitQuery,
) {
    let dt = time.delta_secs();
    let now_secs = time.elapsed_secs_f64();
    let thorns_ratio = loadout.stats.thorns_damage_ratio;

    let snapshots: Vec<TurretSnapshot> = turrets_q
        .iter()
        .filter_map(|(e, t, cd)| {
            let (_, _, p, hp, ..) = combatants_q.get(e).ok()?;
            if is_destroyed(hp.current) {
                return None;
            }
            Some(TurretSnapshot {
                entity: e,
                kind: t.kind,
                pos: p.0,
                fire_cd: (cd.0 - dt).max(0.0),
                pulse_timer: (t.pulse_timer - dt).max(0.0),
            })
        })
        .collect();

    if snapshots.is_empty() {
        return;
    }

    let mut nearby: Vec<Entity> = Vec::with_capacity(32);
    let mut turret_updates: Vec<(Entity, Option<f32>, f32, f32)> =
        Vec::with_capacity(snapshots.len());
    let mut shield_heals: Vec<(Entity, f32)> = Vec::new();

    for snap in snapshots {
        let stats = turret_stats(snap.kind);
        let mut next_angle: Option<f32> = None;
        let mut next_cd = snap.fire_cd;
        let mut next_pulse = snap.pulse_timer;

        match snap.kind {
            TurretKind::FlakBattery => {
                spatial_index.query_radius(snap.pos, stats.range, &mut nearby);
                let target = find_nearest_hostile(snap.pos, stats.range, &nearby, &combatants_q);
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
                                LaserProjectile {
                                    faction: Faction::Player,
                                    owner_entity: Some(snap.entity),
                                    ammo_type: LaserAmmoType::Plasma,
                                    angle: bolt_angle,
                                    speed: config.laser_speed * 0.95,
                                    traveled: 0.0,
                                    max_range: stats.range + 45.0,
                                    damage: stats.damage,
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
                spatial_index.query_radius(snap.pos, stats.range, &mut nearby);
                let target = find_nearest_hostile(snap.pos, stats.range, &nearby, &combatants_q);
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
                            &mut nearby,
                        );
                        let mut pierced: Vec<Entity> = Vec::new();
                        for &cand in &nearby {
                            if let Ok((_, cand_c, cand_pos, cand_hp, ..)) = combatants_q.get(cand)
                                && cand_c.is_targetable
                                && !is_destroyed(cand_hp.current)
                                && Faction::Player.is_hostile_to(cand_c.faction)
                                && line_segment_intersects_circle(
                                    from_bevy_vec2(snap.pos),
                                    from_bevy_vec2(beam_end),
                                    from_bevy_vec2(cand_pos.0),
                                    cand_c.hit_radius + RAILGUN_BEAM_HALF_WIDTH,
                                )
                            {
                                pierced.push(cand);
                            }
                        }
                        for hit_entity in pierced {
                            apply_combat_hit(
                                Faction::Player,
                                Some(snap.entity),
                                hit_entity,
                                stats.damage,
                                LaserAmmoType::Plasma,
                                now_secs,
                                &config,
                                thorns_ratio,
                                &spatial_index,
                                &mut combatants_q,
                                &mut hit_msgs,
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
                    spatial_index.query_radius(snap.pos, stats.range, &mut nearby);
                    let mut targets: Vec<Entity> = Vec::new();
                    for &cand in &nearby {
                        if let Ok((_, cand_c, cand_pos, cand_hp, ..)) = combatants_q.get(cand)
                            && cand_c.is_targetable
                            && !is_destroyed(cand_hp.current)
                            && Faction::Player.is_hostile_to(cand_c.faction)
                            && snap.pos.distance(cand_pos.0) <= stats.range
                        {
                            targets.push(cand);
                        }
                    }
                    if !targets.is_empty() {
                        for target_entity in targets {
                            apply_combat_hit(
                                Faction::Player,
                                Some(snap.entity),
                                target_entity,
                                stats.damage,
                                LaserAmmoType::Cryo,
                                now_secs,
                                &config,
                                thorns_ratio,
                                &spatial_index,
                                &mut combatants_q,
                                &mut hit_msgs,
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
                spatial_index.query_radius(snap.pos, stats.range, &mut nearby);
                let heal_amount = stats.shield_heal_rate * dt;
                for &cand in &nearby {
                    if let Ok((_, cand_c, cand_pos, cand_hp, cand_sh, ..)) = combatants_q.get(cand)
                        && cand_c.is_targetable
                        && !is_destroyed(cand_hp.current)
                        && cand_c.faction == Faction::Player
                        && cand_sh.max > 0.0
                        && cand_sh.current < cand_sh.max
                        && snap.pos.distance(cand_pos.0) <= stats.range
                    {
                        shield_heals.push((cand, heal_amount));
                    }
                }
            }
        }

        turret_updates.push((snap.entity, next_angle, next_cd, next_pulse));
    }

    for (entity, maybe_angle, next_cd, next_pulse) in turret_updates {
        if let Ok((_, mut turret, mut cd)) = turrets_q.get_mut(entity) {
            if let Some(angle) = maybe_angle {
                turret.aim_angle = angle;
            }
            turret.pulse_timer = next_pulse;
            cd.0 = next_cd;
        }
    }

    for (ally_entity, amount) in shield_heals {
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
    let mut best: Option<(Entity, Vec2, f32)> = None;
    for &cand in nearby {
        if let Ok((_, cand_c, cand_pos, cand_hp, ..)) = combatants_q.get(cand)
            && cand_c.is_targetable
            && !is_destroyed(cand_hp.current)
            && Faction::Player.is_hostile_to(cand_c.faction)
        {
            let dist = origin.distance(cand_pos.0);
            if dist <= range && best.is_none_or(|(_, _, d)| dist < d) {
                best = Some((cand, cand_pos.0, dist));
            }
        }
    }
    best.map(|(e, p, _)| (e, p))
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

#[derive(SystemParam)]
pub struct DefenseDirectorResources<'w> {
    active_sector: ResMut<'w, ActiveSector>,
    config: ResMut<'w, WorldConfig>,
    rng: ResMut<'w, SimRng>,
    next_alien_id: ResMut<'w, NextAlienId>,
    alien_respawns: ResMut<'w, PendingAlienRespawns>,
    box_respawns: ResMut<'w, PendingBonusBoxRespawns>,
    progression: ResMut<'w, PlayerProgression>,
    ammo: ResMut<'w, AmmoStock>,
    defense_state: ResMut<'w, DefenseWaveState>,
    sector_registry: Res<'w, SectorRegistry>,
    fleet_state: ResMut<'w, FleetCommandState>,
}

#[derive(SystemParam)]
pub struct DefenseDirectorMessages<'w> {
    wave_started: MessageWriter<'w, DefenseWaveStartedMessage>,
    wave_cleared: MessageWriter<'w, DefenseWaveClearedMessage>,
    core_destroyed: MessageWriter<'w, DefenseCoreDestroyedMessage>,
    sector_changed: MessageWriter<'w, SectorChangedMessage>,
}

/// Manages Galaxy Gate Tower Defense prep countdowns, perimeter wave spawning, wave-clear rewards,
/// and safe evacuation back to Frontier Bay if the central `WarpCore` is destroyed.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn defense_wave_director_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut res: DefenseDirectorResources,
    mut msgs: DefenseDirectorMessages,
    core_q: Query<&Health, With<WarpCore>>,
    aliens_q: Query<&Health, With<Alien>>,
    mut player_q: Query<
        (
            &mut Position2D,
            &mut DashState,
            &mut LastHitTime,
            &mut Shield,
        ),
        With<Player>,
    >,
    mut fleet_q: Query<
        (
            Entity,
            &mut FleetUnit,
            &mut Position2D,
            &mut Transform,
            &mut Shield,
            &Health,
        ),
        Without<Player>,
    >,
    arena_entities_q: Query<
        Entity,
        Or<(
            With<Alien>,
            With<WarpCore>,
            With<DefenseTurret>,
            With<MiningHub>,
            With<OutpostFactory>,
            With<MiningBot>,
            With<AsteroidNode>,
            With<LaserProjectile>,
            With<HomingRocket>,
            With<JumpGate>,
            With<LootPickup>,
            With<BaseSafeZone>,
            With<ProximityMine>,
            With<AmbientShip>,
        )>,
    >,
) {
    if res.active_sector.current != SectorId::DefenseGate {
        if res.defense_state.active {
            res.defense_state.active = false;
            res.defense_state.phase = DefensePhase::Inactive;
            res.defense_state.enemies_remaining_to_spawn.clear();
        }
        return;
    }

    let dt = time.delta_secs();

    if !res.defense_state.active {
        res.defense_state.active = true;
        res.defense_state.wave_number = 1;
        res.defense_state.phase = DefensePhase::Prep {
            remaining_secs: DEFENSE_PREP_DURATION_SECS,
        };
        res.defense_state.enemies_remaining_to_spawn.clear();
        res.defense_state.spawn_timer = 0.0;
    }

    // 1. Check Warp Core survival -> evacuate safely to Frontier Bay on 0 HP
    let core_destroyed = match core_q.single() {
        Ok(core_hp) => is_destroyed(core_hp.current),
        Err(_) => true,
    };
    if core_destroyed {
        let wave_reached = res.defense_state.wave_number;
        msgs.core_destroyed
            .write(DefenseCoreDestroyedMessage { wave_reached });

        for entity in &arena_entities_q {
            commands.entity(entity).despawn();
        }
        res.alien_respawns.timers.clear();
        res.box_respawns.timers.clear();

        res.defense_state.active = false;
        res.defense_state.phase = DefensePhase::Inactive;
        res.defense_state.enemies_remaining_to_spawn.clear();

        res.active_sector.current = SectorId::FrontierBay;
        populate_sector_entities(
            &mut commands,
            SectorId::FrontierBay,
            &mut res.config,
            &mut res.rng,
            &mut res.next_alien_id,
            &res.sector_registry,
            &mut res.fleet_state,
        );

        let respawn_pos = to_bevy_vec2(BASE_SAFE_ZONE.center());
        if let Ok((mut p_pos, mut dash, mut last_hit, mut shield)) = player_q.single_mut() {
            p_pos.0 = respawn_pos;
            *dash = DashState::default();
            last_hit.0 = -100.0;
            shield.current = shield.max;
        }

        let bounds = res.config.world_bounds();
        let total_fleet = fleet_q
            .iter()
            .filter(|(_, _, _, _, _, hp)| !is_destroyed(hp.current))
            .count();
        let mut slot = 0usize;
        for (entity, mut unit, mut fpos, mut ftf, mut fshield, fhp) in &mut fleet_q {
            if is_destroyed(fhp.current) {
                continue;
            }
            unit.slot_index = slot;
            unit.order = FleetOrder::EscortFlagship;
            let raw_slot =
                calculate_escort_slot_position(from_bevy_vec2(respawn_pos), 0.0, slot, total_fleet);
            let clamped = to_bevy_vec2(clamp_to_world_bounds(raw_slot, bounds));
            fpos.0 = clamped;
            ftf.translation.x = clamped.x;
            ftf.translation.y = clamped.y;
            fshield.current = fshield.max;
            commands.entity(entity).remove::<AlliedShieldTether>();
            slot += 1;
        }

        msgs.sector_changed.write(SectorChangedMessage {
            from: SectorId::DefenseGate,
            to: SectorId::FrontierBay,
            arrival_pos: respawn_pos,
        });
        return;
    }

    // 2. Step Prep Countdown or Combat Spawning & Clear Check
    match res.defense_state.phase {
        DefensePhase::Prep { mut remaining_secs } => {
            remaining_secs = (remaining_secs - dt).max(0.0);
            if remaining_secs <= 0.0 {
                begin_defense_wave(&mut res.defense_state, &mut msgs.wave_started);
            } else {
                res.defense_state.phase = DefensePhase::Prep { remaining_secs };
            }
        }
        DefensePhase::Combat => {
            if !res.defense_state.enemies_remaining_to_spawn.is_empty() {
                res.defense_state.spawn_timer -= dt;
                if res.defense_state.spawn_timer <= 0.0 {
                    let alien_type = res.defense_state.enemies_remaining_to_spawn.remove(0);
                    let rift_idx = (res.rng.next_u64() as usize) % PERIMETER_RIFTS.len();
                    let jitter = Vec2::new(
                        (res.rng.next_f32() - 0.5) * 180.0,
                        (res.rng.next_f32() - 0.5) * 180.0,
                    );
                    let raw_pos = PERIMETER_RIFTS[rift_idx] + jitter;
                    let spawn_pos = to_bevy_vec2(clamp_to_world_bounds(
                        from_bevy_vec2(raw_pos),
                        res.config.world_bounds(),
                    ));
                    spawn_alien_entity(
                        &mut commands,
                        alien_type,
                        spawn_pos,
                        &mut res.next_alien_id,
                        &mut res.rng,
                    );
                    res.defense_state.spawn_timer = res.defense_state.spawn_interval_secs.max(0.25);
                }
            } else {
                let live_aliens = aliens_q
                    .iter()
                    .filter(|hp| !is_destroyed(hp.current))
                    .count();
                if live_aliens == 0 {
                    let cleared_wave = res.defense_state.wave_number;
                    let (credits, scrap, rockets) = wave_clear_reward(cleared_wave);
                    res.progression.credits = res.progression.credits.saturating_add(credits);
                    res.progression.scrap = res.progression.scrap.saturating_add(scrap);
                    res.ammo.add_rockets(rockets);

                    res.defense_state.highest_wave_cleared =
                        res.defense_state.highest_wave_cleared.max(cleared_wave);
                    msgs.wave_cleared.write(DefenseWaveClearedMessage {
                        wave: cleared_wave,
                        credits,
                        scrap,
                        rockets,
                    });

                    res.defense_state.wave_number = cleared_wave + 1;
                    res.defense_state.phase = DefensePhase::Prep {
                        remaining_secs: DEFENSE_PREP_DURATION_SECS,
                    };
                }
            }
        }
        DefensePhase::Inactive | DefensePhase::Defeated => {}
    }
}
