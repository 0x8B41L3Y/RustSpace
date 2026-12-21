//! Galaxy Gate Tower Defense systems: Warp Core spawning, turret placement/selling,
//! turret combat & support AI (`turrets.rs`), escalating wave director, Wave 10 Warden boss finale,
//! Victory extraction vs Endless continuation, and core destruction evacuation.

mod cleanup;
mod turrets;

pub use turrets::{TurretAiScratch, defense_turret_destruction_system, defense_turret_system};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::boss::BossProfileId;
use domain::combat::is_destroyed;
use domain::defense::{
    DEFENSE_PREP_DURATION_SECS, DEFENSE_VICTORY_WAVE, GATE_VICTORY_CREDITS, GATE_VICTORY_ORE,
    GATE_VICTORY_ROCKETS, GATE_VICTORY_SCRAP, WARP_CORE_HIT_RADIUS, WARP_CORE_MAX_HP,
    WARP_CORE_MAX_SHIELD, WARP_CORE_POSITION, can_place_turret, generate_defense_wave,
    turret_sell_refund, turret_shield_mult, turret_stats, warden_boss_scale_for_wave,
    wave_clear_reward,
};
use domain::industry::StructureKind;
use domain::models::{Faction, Position};
use domain::movement::clamp_to_world_bounds;
use domain::sector::SectorId;

use crate::components::{
    Alien, Boss, BossShieldPylon, CombatDamageTimer, Combatant, DefenseTurret, FleetUnit, Health,
    LaserProjectile, Player, Position2D, ProximityMine, SectorScoped, Shield, WarpCore,
};
use crate::messages::{
    ContinueDefenseEndlessMessage, DefenseCoreDestroyedMessage, DefenseGateVictoryMessage,
    DefenseWaveClearedMessage, DefenseWaveStartedMessage, DevCommandMessage,
    ExtractDefenseGateMessage, OutpostStructurePlacedMessage, PlaceTurretMessage,
    SectorChangedMessage, SellTurretMessage, StartDefenseWaveEarlyMessage,
};
use crate::resources::{
    ActiveSector, AmmoStock, ConquestState, DefensePhase, DefenseWaveState, EmpireReserveState,
    FleetCommandState, NextAlienId, NextSquadId, PendingAlienRespawns, PendingBonusBoxRespawns,
    PlayerInput, PlayerProgression, SectorRegistry, SimPaused, SimRng, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::boss::spawn_boss_entity_scaled;
use super::industry::spawn_outpost_turret;
use super::spawn_alien_entity;
use cleanup::{
    EvacuateFleetQuery, EvacuatePlayerQuery, EvacuateWorld, despawn_hostile_arena_hazards,
    evacuate_defense_gate_to_frontier_bay,
};

/// Four perimeter rift spawn anchors around the `3200 x 2400` Defense Gate arena.
const PERIMETER_RIFTS: [Vec2; 4] = [
    Vec2::new(1_600.0, 2_280.0), // North Rift
    Vec2::new(1_600.0, 120.0),   // South Rift
    Vec2::new(140.0, 1_200.0),   // West Rift
    Vec2::new(3_060.0, 1_200.0), // East Rift
];

/// Spawns the central `WarpCore` entity in `SectorId::DefenseGate`.
pub(in crate::systems) fn spawn_warp_core(commands: &mut Commands) {
    let pos = to_bevy_vec2(WARP_CORE_POSITION);
    commands.spawn((
        SectorScoped,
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
    commands: &mut Commands,
    defense_state: &mut DefenseWaveState,
    next_alien_id: &mut NextAlienId,
    rng: &mut SimRng,
    wave_started_msgs: &mut MessageWriter<DefenseWaveStartedMessage>,
) {
    let wave = defense_state.wave_number.max(1);
    let plan = generate_defense_wave(wave);
    defense_state.wave_number = wave;
    defense_state.phase = DefensePhase::Combat;
    defense_state.enemies_remaining_to_spawn = plan.enemies;
    defense_state.spawn_interval_secs = plan.spawn_interval_secs;
    defense_state.spawn_timer = 0.0;

    if plan.warden_boss {
        let scale = warden_boss_scale_for_wave(wave);
        spawn_boss_entity_scaled(
            commands,
            BossProfileId::GalaxyGateWarden,
            PERIMETER_RIFTS[0],
            scale,
            next_alien_id,
            rng,
        );
    }

    wave_started_msgs.write(DefenseWaveStartedMessage { wave });
}

#[derive(SystemParam)]
pub struct DefenseCommandResources<'w> {
    sim_paused: Res<'w, SimPaused>,
    active_sector: ResMut<'w, ActiveSector>,
    player_input: ResMut<'w, PlayerInput>,
    config: ResMut<'w, WorldConfig>,
    rng: ResMut<'w, SimRng>,
    next_alien_id: ResMut<'w, NextAlienId>,
    next_squad_id: ResMut<'w, NextSquadId>,
    alien_respawns: ResMut<'w, PendingAlienRespawns>,
    box_respawns: ResMut<'w, PendingBonusBoxRespawns>,
    progression: ResMut<'w, PlayerProgression>,
    defense_state: ResMut<'w, DefenseWaveState>,
    conquest_state: ResMut<'w, ConquestState>,
    sector_registry: ResMut<'w, SectorRegistry>,
    fleet_state: ResMut<'w, FleetCommandState>,
    reserve_state: ResMut<'w, EmpireReserveState>,
}

#[derive(SystemParam)]
pub struct DefenseCommandMessages<'w, 's> {
    place_msgs: MessageReader<'w, 's, PlaceTurretMessage>,
    sell_msgs: MessageReader<'w, 's, SellTurretMessage>,
    start_early_msgs: MessageReader<'w, 's, StartDefenseWaveEarlyMessage>,
    extract_msgs: MessageReader<'w, 's, ExtractDefenseGateMessage>,
    continue_endless_msgs: MessageReader<'w, 's, ContinueDefenseEndlessMessage>,
    dev_cmds: MessageReader<'w, 's, DevCommandMessage>,
    wave_started_msgs: MessageWriter<'w, DefenseWaveStartedMessage>,
    sector_changed_msgs: MessageWriter<'w, SectorChangedMessage>,
    structure_placed_msgs: MessageWriter<'w, OutpostStructurePlacedMessage>,
}

type DefenseCorePosFilter = (
    With<WarpCore>,
    Without<DefenseTurret>,
    Without<Player>,
    Without<FleetUnit>,
);

type DefenseTurretRow = (
    Entity,
    &'static DefenseTurret,
    &'static Position2D,
    &'static Health,
);
type DefenseTurretFilter = (Without<WarpCore>, Without<Player>, Without<FleetUnit>);
type DefenseHostileFilter = Or<(With<Alien>, With<Boss>, With<BossShieldPylon>)>;

#[derive(SystemParam)]
pub struct DefenseCommandQueries<'w, 's> {
    core_q: Query<'w, 's, &'static Position2D, DefenseCorePosFilter>,
    turrets_q: Query<'w, 's, DefenseTurretRow, DefenseTurretFilter>,
    player_q: EvacuatePlayerQuery<'w, 's>,
    fleet_q: EvacuateFleetQuery<'w, 's>,
    hostiles_q: Query<'w, 's, Entity, DefenseHostileFilter>,
    arena_entities_q: Query<'w, 's, Entity, With<SectorScoped>>,
}

/// Processes [`PlaceTurretMessage`], [`SellTurretMessage`], [`StartDefenseWaveEarlyMessage`],
/// [`ExtractDefenseGateMessage`], [`ContinueDefenseEndlessMessage`], and [`DevCommandMessage::SkipToDefenseWave10`].
/// Runs in `Update` so placement clicks and modal buttons respond on the same frame (even while paused).
pub fn process_defense_commands_system(
    mut commands: Commands,
    mut res: DefenseCommandResources,
    mut msgs: DefenseCommandMessages,
    q: DefenseCommandQueries,
) {
    let DefenseCommandQueries {
        core_q,
        turrets_q,
        mut player_q,
        mut fleet_q,
        hostiles_q,
        arena_entities_q,
    } = q;
    if res.active_sector.current != SectorId::DefenseGate {
        msgs.place_msgs.clear();
        msgs.sell_msgs.clear();
        msgs.start_early_msgs.clear();
        msgs.extract_msgs.clear();
        msgs.continue_endless_msgs.clear();
        msgs.dev_cmds.clear();
        return;
    }

    // Ensure defense state is initialized if player just entered DefenseGate this frame
    if !res.defense_state.active {
        res.defense_state.active = true;
        res.defense_state.wave_number = 1;
        res.defense_state.endless_mode = false;
        res.defense_state.victory_claimed_this_run = false;
        res.defense_state.phase = DefensePhase::Prep {
            remaining_secs: DEFENSE_PREP_DURATION_SECS,
        };
        res.defense_state.enemies_remaining_to_spawn.clear();
        res.defense_state.spawn_timer = 0.0;
    }

    let allow_turret_edits = res.defense_state.phase != DefensePhase::Victory;

    // 1. Sell / Dismantle Turrets (70% refund)
    let mut sold_entities: Vec<Entity> = Vec::new();
    for msg in msgs.sell_msgs.read() {
        if !allow_turret_edits || sold_entities.contains(&msg.entity) {
            continue;
        }
        if let Ok((entity, turret, _, hp)) = turrets_q.get(msg.entity)
            && !is_destroyed(hp.current)
        {
            let (c_ref, s_ref) = turret_sell_refund(turret.kind);
            res.progression.credits = res.progression.credits.saturating_add(c_ref);
            res.progression.scrap = res.progression.scrap.saturating_add(s_ref);
            commands.entity(entity).despawn();
            sold_entities.push(entity);
        }
    }

    // 2. Place New Defense Turrets (with Mastery shield bonus if unlocked)
    let core_pos = core_q
        .single()
        .map_or(WARP_CORE_POSITION, |p| from_bevy_vec2(p.0));
    let bounds = res.config.world_bounds();
    let has_mastery = res.defense_state.has_mastery();

    let mut existing_positions: Vec<Position> = turrets_q
        .iter()
        .filter(|(e, _, _, hp)| !is_destroyed(hp.current) && !sold_entities.contains(e))
        .map(|(_, _, p, _)| from_bevy_vec2(p.0))
        .collect();

    for msg in msgs.place_msgs.read() {
        if !allow_turret_edits {
            continue;
        }
        let stats = turret_stats(msg.kind);
        if res.progression.credits < stats.credit_cost || res.progression.scrap < stats.scrap_cost {
            continue;
        }
        let candidate = from_bevy_vec2(msg.position);
        if can_place_turret(candidate, core_pos, &existing_positions, bounds).is_err() {
            continue;
        }

        res.progression.credits -= stats.credit_cost;
        res.progression.scrap -= stats.scrap_cost;
        existing_positions.push(candidate);

        spawn_outpost_turret(
            &mut commands,
            0,
            msg.kind,
            msg.position,
            None,
            None,
            has_mastery,
        );
        msgs.structure_placed_msgs
            .write(OutpostStructurePlacedMessage {
                kind: domain::industry::StructureKind::Turret(msg.kind),
                position: msg.position,
            });
    }

    // 3. Dev Bar: Skip straight to Wave 10 Prep (Warden Boss quick-test)
    let mut skip_to_wave_10 = false;
    for cmd in msgs.dev_cmds.read() {
        if *cmd == DevCommandMessage::SkipToDefenseWave10 {
            skip_to_wave_10 = true;
        }
    }
    if skip_to_wave_10 {
        for entity in &hostiles_q {
            commands.entity(entity).despawn();
        }
        res.defense_state.active = true;
        res.defense_state.wave_number = DEFENSE_VICTORY_WAVE;
        res.defense_state.endless_mode = false;
        res.defense_state.victory_claimed_this_run = false;
        res.defense_state.enemies_remaining_to_spawn.clear();
        res.defense_state.spawn_timer = 0.0;
        res.defense_state.phase = DefensePhase::Prep {
            remaining_secs: DEFENSE_PREP_DURATION_SECS,
        };
    }

    // 4. Start Defense Wave Early (ignored while paused; always drain reader)
    let wants_start_early = msgs.start_early_msgs.read().count() > 0;
    if wants_start_early
        && !res.sim_paused.0
        && matches!(res.defense_state.phase, DefensePhase::Prep { .. })
    {
        begin_defense_wave(
            &mut commands,
            &mut res.defense_state,
            &mut res.next_alien_id,
            &mut res.rng,
            &mut msgs.wave_started_msgs,
        );
    }

    // 5. Gate Cleared Victory Modal Choices: Extract vs Continue Endless
    let wants_extract = msgs.extract_msgs.read().count() > 0;
    let wants_continue = msgs.continue_endless_msgs.read().count() > 0;

    if res.defense_state.phase == DefensePhase::Victory {
        if wants_extract {
            evacuate_defense_gate_to_frontier_bay(
                &mut commands,
                EvacuateWorld {
                    active_sector: &mut res.active_sector,
                    player_input: &mut res.player_input,
                    config: &mut res.config,
                    rng: &mut res.rng,
                    next_alien_id: &mut res.next_alien_id,
                    next_squad_id: &mut res.next_squad_id,
                    alien_respawns: &mut res.alien_respawns,
                    box_respawns: &mut res.box_respawns,
                    defense_state: &mut res.defense_state,
                    conquest_state: &mut res.conquest_state,
                    sector_registry: &res.sector_registry,
                    fleet_state: &mut res.fleet_state,
                    reserve_state: &mut res.reserve_state,
                },
                &mut msgs.sector_changed_msgs,
                arena_entities_q.iter(),
                player_q.single_mut().ok(),
                fleet_q.iter_mut(),
            );
        } else if wants_continue {
            res.defense_state.endless_mode = true;
            res.defense_state.wave_number = DEFENSE_VICTORY_WAVE + 1;
            res.defense_state.enemies_remaining_to_spawn.clear();
            res.defense_state.spawn_timer = 0.0;
            res.defense_state.phase = DefensePhase::Prep {
                remaining_secs: DEFENSE_PREP_DURATION_SECS,
            };
        }
    }
}

#[derive(SystemParam)]
pub struct DefenseDirectorResources<'w> {
    active_sector: ResMut<'w, ActiveSector>,
    player_input: ResMut<'w, PlayerInput>,
    config: ResMut<'w, WorldConfig>,
    rng: ResMut<'w, SimRng>,
    next_alien_id: ResMut<'w, NextAlienId>,
    next_squad_id: ResMut<'w, NextSquadId>,
    alien_respawns: ResMut<'w, PendingAlienRespawns>,
    box_respawns: ResMut<'w, PendingBonusBoxRespawns>,
    progression: ResMut<'w, PlayerProgression>,
    ammo: ResMut<'w, AmmoStock>,
    defense_state: ResMut<'w, DefenseWaveState>,
    conquest_state: ResMut<'w, ConquestState>,
    sector_registry: ResMut<'w, SectorRegistry>,
    fleet_state: ResMut<'w, FleetCommandState>,
    reserve_state: ResMut<'w, EmpireReserveState>,
}

#[derive(SystemParam)]
pub struct DefenseDirectorMessages<'w> {
    wave_started: MessageWriter<'w, DefenseWaveStartedMessage>,
    wave_cleared: MessageWriter<'w, DefenseWaveClearedMessage>,
    gate_victory: MessageWriter<'w, DefenseGateVictoryMessage>,
    core_destroyed: MessageWriter<'w, DefenseCoreDestroyedMessage>,
    sector_changed: MessageWriter<'w, SectorChangedMessage>,
}

type CoreHealthFilter = (
    With<WarpCore>,
    Without<Alien>,
    Without<Boss>,
    Without<BossShieldPylon>,
);
type AlienHealthFilter = (
    With<Alien>,
    Without<WarpCore>,
    Without<Boss>,
    Without<BossShieldPylon>,
);
type BossHealthFilter = (
    With<Boss>,
    Without<Alien>,
    Without<WarpCore>,
    Without<BossShieldPylon>,
);
type PylonHealthFilter = (
    With<BossShieldPylon>,
    Without<Boss>,
    Without<Alien>,
    Without<WarpCore>,
);
type DefenseTurretShieldFilter = (Without<Player>, Without<FleetUnit>, Without<WarpCore>);

#[derive(SystemParam)]
pub struct DefenseDirectorQueries<'w, 's> {
    core_q: Query<'w, 's, &'static Health, CoreHealthFilter>,
    aliens_q: Query<'w, 's, &'static Health, AlienHealthFilter>,
    bosses_q: Query<'w, 's, &'static Health, BossHealthFilter>,
    pylons_q: Query<'w, 's, &'static Health, PylonHealthFilter>,
    turrets_q:
        Query<'w, 's, (&'static DefenseTurret, &'static mut Shield), DefenseTurretShieldFilter>,
    player_q: EvacuatePlayerQuery<'w, 's>,
    fleet_q: EvacuateFleetQuery<'w, 's>,
    projectiles_q: Query<'w, 's, (Entity, &'static LaserProjectile)>,
    mines_q: Query<'w, 's, (Entity, &'static ProximityMine)>,
    arena_entities_q: Query<'w, 's, Entity, With<SectorScoped>>,
}

/// Manages Galaxy Gate Tower Defense prep countdowns, perimeter wave spawning, Wave 10 Boss Finale,
/// Victory payout & Mastery unlock, and safe evacuation back to Frontier Bay if the `WarpCore` falls.
pub fn defense_wave_director_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut res: DefenseDirectorResources,
    mut msgs: DefenseDirectorMessages,
    q: DefenseDirectorQueries,
) {
    let DefenseDirectorQueries {
        core_q,
        aliens_q,
        bosses_q,
        pylons_q,
        mut turrets_q,
        mut player_q,
        mut fleet_q,
        projectiles_q,
        mines_q,
        arena_entities_q,
    } = q;
    if res.active_sector.current != SectorId::DefenseGate {
        if res.defense_state.active {
            res.defense_state.reset_run_state();
        }
        return;
    }

    let dt = time.delta_secs();

    if !res.defense_state.active {
        res.defense_state.active = true;
        res.defense_state.wave_number = 1;
        res.defense_state.endless_mode = false;
        res.defense_state.victory_claimed_this_run = false;
        res.defense_state.phase = DefensePhase::Prep {
            remaining_secs: DEFENSE_PREP_DURATION_SECS,
        };
        res.defense_state.enemies_remaining_to_spawn.clear();
        res.defense_state.spawn_timer = 0.0;
    }

    // 1. Check Warp Core survival -> evacuate safely to Frontier Bay on 0 HP (no Victory/Mastery)
    let core_hp_ratio = match core_q.single() {
        Ok(core_hp) if !is_destroyed(core_hp.current) => {
            if core_hp.max > 0.0 {
                (core_hp.current / core_hp.max).clamp(0.0, 1.0)
            } else {
                0.0
            }
        }
        _ => {
            let wave_reached = res.defense_state.wave_number;
            msgs.core_destroyed
                .write(DefenseCoreDestroyedMessage { wave_reached });
            evacuate_defense_gate_to_frontier_bay(
                &mut commands,
                EvacuateWorld {
                    active_sector: &mut res.active_sector,
                    player_input: &mut res.player_input,
                    config: &mut res.config,
                    rng: &mut res.rng,
                    next_alien_id: &mut res.next_alien_id,
                    next_squad_id: &mut res.next_squad_id,
                    alien_respawns: &mut res.alien_respawns,
                    box_respawns: &mut res.box_respawns,
                    defense_state: &mut res.defense_state,
                    conquest_state: &mut res.conquest_state,
                    sector_registry: &res.sector_registry,
                    fleet_state: &mut res.fleet_state,
                    reserve_state: &mut res.reserve_state,
                },
                &mut msgs.sector_changed,
                arena_entities_q.iter(),
                player_q.single_mut().ok(),
                fleet_q.iter_mut(),
            );
            return;
        }
    };

    // 2. Step Prep Countdown or Combat Spawning & Boss-Aware Clear Check
    match res.defense_state.phase {
        DefensePhase::Prep { mut remaining_secs } => {
            remaining_secs = (remaining_secs - dt).max(0.0);
            if remaining_secs <= 0.0 {
                begin_defense_wave(
                    &mut commands,
                    &mut res.defense_state,
                    &mut res.next_alien_id,
                    &mut res.rng,
                    &mut msgs.wave_started,
                );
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
                let live_bosses = bosses_q
                    .iter()
                    .filter(|hp| !is_destroyed(hp.current))
                    .count();
                let live_pylons = pylons_q
                    .iter()
                    .filter(|hp| !is_destroyed(hp.current))
                    .count();

                if live_aliens == 0 && live_bosses == 0 && live_pylons == 0 {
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

                    if cleared_wave == DEFENSE_VICTORY_WAVE
                        && !res.defense_state.endless_mode
                        && !res.defense_state.victory_claimed_this_run
                    {
                        res.defense_state.victory_claimed_this_run = true;
                        res.defense_state.phase = DefensePhase::Victory;
                        despawn_hostile_arena_hazards(
                            &mut commands,
                            projectiles_q.iter(),
                            mines_q.iter(),
                        );
                        let first_time_mastery = res.defense_state.defense_gate_clears == 0;
                        res.defense_state.defense_gate_clears =
                            res.defense_state.defense_gate_clears.saturating_add(1);

                        res.progression.credits =
                            res.progression.credits.saturating_add(GATE_VICTORY_CREDITS);
                        res.progression.scrap =
                            res.progression.scrap.saturating_add(GATE_VICTORY_SCRAP);
                        res.progression.ore = res.progression.ore.saturating_add(GATE_VICTORY_ORE);
                        res.ammo.add_rockets(GATE_VICTORY_ROCKETS);

                        if first_time_mastery {
                            let mult = turret_shield_mult(true);
                            for (turret, mut sh) in &mut turrets_q {
                                let new_max = turret_stats(turret.kind).shield * mult;
                                let delta = (new_max - sh.max).max(0.0);
                                sh.max = new_max;
                                sh.current = (sh.current + delta).min(sh.max);
                            }
                            for data in res.sector_registry.sectors.values_mut() {
                                for st in &mut data.structures {
                                    if let StructureKind::Turret(tk) = st.kind
                                        && st.hp > 0.0
                                    {
                                        let base_max = turret_stats(tk).shield;
                                        let new_max = base_max * mult;
                                        let delta = (new_max - base_max).max(0.0);
                                        st.shield = (st.shield + delta).min(new_max);
                                    }
                                }
                            }
                        }

                        msgs.gate_victory.write(DefenseGateVictoryMessage {
                            first_time_mastery,
                            total_clears: res.defense_state.defense_gate_clears,
                            core_hp_ratio,
                            credits: GATE_VICTORY_CREDITS,
                            scrap: GATE_VICTORY_SCRAP,
                            ore: GATE_VICTORY_ORE,
                            rockets: GATE_VICTORY_ROCKETS,
                        });
                    } else {
                        res.defense_state.wave_number = cleared_wave + 1;
                        res.defense_state.phase = DefensePhase::Prep {
                            remaining_secs: DEFENSE_PREP_DURATION_SECS,
                        };
                    }
                }
            }
        }
        DefensePhase::Victory | DefensePhase::Inactive | DefensePhase::Defeated => {}
    }
}
