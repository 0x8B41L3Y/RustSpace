//! Multi-sector population, Jump Gate transitions, tractor-beam loot collection,
//! and Bonus Box respawn systems.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::fleet::{FleetAssignment, calculate_escort_slot_position};
use domain::loot::{LootKind, calculate_tractor_pull_step, roll_bonus_box_reward};
use domain::models::{AlienType, WorldBounds};
use domain::movement::clamp_to_world_bounds;
use domain::quests::QuestId;
use domain::sector::{SectorId, determine_sector_alien_type_with_caps, sector_definition};
use domain::spawn::{
    SectorSquadRequest, calculate_squad_member_offset, choose_sector_squad,
    generate_random_position, is_advanced_alien, sector_uses_squads, validate_spawn_position,
};

use crate::components::{
    AimState, Alien, AlliedShieldTether, BaseSafeZone, DashState, DefenseTurret, FleetOrder,
    FleetUnit, Health, JumpGate, LootPickup, MiningHub, OutpostFactory, Player, Position2D,
    RaiderTarget, SectorScoped, Shield, SquadMember,
};
use crate::messages::{LootCollectedMessage, SectorChangedMessage};
use crate::resources::{
    ActiveSector, AmmoStock, ConquestState, DefensePhase, DefenseWaveState, EmpireReserveState,
    FleetCommandState, NextAlienId, NextSquadId, PendingAlienRespawns, PendingBonusBoxRespawns,
    PlayerInput, PlayerLoadout, PlayerProgression, SectorRaidState, SectorRegistry, SimClockTimers,
    SimRng, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::defense::spawn_warp_core;
use super::industry::{
    demote_live_raid_to_offscreen, promote_offscreen_raid_to_live, restore_sector_outposts,
    snapshot_active_sector_outposts, spawn_sector_asteroids,
};
use super::npc_roles::spawn_frontier_ambient_ships;
use super::quests::QuestTracker;
use super::{pick_valid_alien_spawn, spawn_alien_entity};

pub const JUMP_GATE_RADIUS: f32 = 110.0;
pub const CARGO_DROP_LIFETIME_SECS: f32 = 45.0;
pub const BONUS_BOX_RESPAWN_SECS: f32 = 20.0;
pub const TRACTOR_COLLECT_RADIUS: f32 = 32.0;

/// Despawns all non-player entities marked with [`SectorScoped`].
pub(super) fn despawn_sector_scoped(
    commands: &mut Commands,
    entities: impl IntoIterator<Item = Entity>,
) {
    for entity in entities {
        commands.entity(entity).despawn();
    }
}

/// Despawns all live [`FleetUnit`] entities that belong to the departed sector
/// (`Garrison` and `SectorSweep`), preserving only `FlagshipWing` units.
pub(super) fn despawn_non_wing_fleet_units<'a>(
    commands: &mut Commands,
    fleet_units: impl IntoIterator<Item = (Entity, &'a FleetUnit)>,
) {
    for (entity, unit) in fleet_units {
        if matches!(
            unit.assignment,
            FleetAssignment::Garrison { .. } | FleetAssignment::SectorSweep { .. }
        ) {
            commands.entity(entity).despawn();
        }
    }
}

/// Repositions all living [`FleetAssignment::FlagshipWing`] units into escort formation around
/// `center` facing `facing_angle`, clamping to `bounds`, clearing shield tethers, and optionally
/// restoring shields to full.
pub(super) fn reposition_flagship_wing<'a>(
    commands: &mut Commands,
    center: Vec2,
    facing_angle: f32,
    bounds: WorldBounds,
    restore_shields: bool,
    fleet_units: impl IntoIterator<
        Item = (
            Entity,
            Mut<'a, FleetUnit>,
            Mut<'a, Position2D>,
            Mut<'a, Transform>,
            Mut<'a, Shield>,
            &'a Health,
        ),
    >,
) {
    let mut wing: Vec<_> = fleet_units
        .into_iter()
        .filter(|(_, u, _, _, _, hp)| {
            !is_destroyed(hp.current) && u.assignment == FleetAssignment::FlagshipWing
        })
        .collect();
    let total_wing = wing.len();
    for (slot, (entity, unit, fpos, ftf, fshield, _)) in wing.iter_mut().enumerate() {
        unit.slot_index = slot;
        unit.order = FleetOrder::EscortFlagship;
        unit.heading = facing_angle;
        let raw_slot =
            calculate_escort_slot_position(from_bevy_vec2(center), facing_angle, slot, total_wing);
        let clamped = to_bevy_vec2(clamp_to_world_bounds(raw_slot, bounds));
        fpos.0 = clamped;
        ftf.translation.x = clamped.x;
        ftf.translation.y = clamped.y;
        ftf.rotation = Quat::from_rotation_z(facing_angle);
        if restore_shields {
            fshield.current = fshield.max;
        }
        commands.entity(*entity).remove::<AlliedShieldTether>();
    }
}

/// World state references passed to [`populate_sector_entities`].
pub(super) struct SectorPopulateCtx<'a> {
    pub sector_id: SectorId,
    pub config: &'a mut WorldConfig,
    pub rng: &'a mut SimRng,
    pub next_alien_id: &'a mut NextAlienId,
    pub next_squad_id: &'a mut NextSquadId,
    pub registry: &'a SectorRegistry,
    pub fleet_state: &'a mut FleetCommandState,
    pub reserve_state: &'a mut EmpireReserveState,
    pub live_wing_count: usize,
    pub has_mastery: bool,
    pub conquest: &'a ConquestState,
}

/// Updates `WorldConfig` for `sector_id` and spawns its Base Safe Zone (if any),
/// Jump Gates, deterministic Asteroid Resource Nodes, persisted open-sector structures,
/// sector-weighted aliens (or coordinated squads in Amber Belt & Crimson Rift), and Bonus Boxes.
pub(super) fn populate_sector_entities(commands: &mut Commands, ctx: SectorPopulateCtx<'_>) {
    let SectorPopulateCtx {
        sector_id,
        config,
        rng,
        next_alien_id,
        next_squad_id,
        registry,
        fleet_state,
        reserve_state,
        live_wing_count,
        has_mastery,
        conquest,
    } = ctx;
    let def = sector_definition(sector_id);
    config.width = def.world_bounds.max_x;
    config.height = def.world_bounds.max_y;
    config.has_safe_zone = def.safe_zone.is_some();
    config.alien_initial_count = def.alien_cap;
    config.alien_max_juggernauts = def.max_juggernauts;

    if let Some(sz) = def.safe_zone {
        config.safe_zone_x = sz.x;
        config.safe_zone_y = sz.y;
        config.safe_zone_width = sz.width;
        config.safe_zone_height = sz.height;
        let center = to_bevy_vec2(sz.center());
        commands.spawn((
            SectorScoped,
            BaseSafeZone,
            Position2D(center),
            Transform::from_xyz(center.x, center.y, -10.0),
        ));
    }

    for gate in &def.jump_gates {
        let pos = to_bevy_vec2(gate.position);
        commands.spawn((
            SectorScoped,
            JumpGate {
                destination: gate.destination,
                arrival_pos: to_bevy_vec2(gate.arrival_position),
                radius: JUMP_GATE_RADIUS,
                label: gate.label.to_string(),
            },
            Position2D(pos),
            Transform::from_xyz(pos.x, pos.y, -5.0),
        ));
    }

    let mut juggernaut_count = 0usize;
    let mut carrier_count = 0usize;
    if sector_uses_squads(sector_id) {
        let mut remaining = def.alien_cap;
        let bounds = config.world_bounds();
        while remaining > 0 {
            let squad_members = choose_sector_squad(SectorSquadRequest {
                sector: sector_id,
                remaining_slots: remaining,
                juggernauts: juggernaut_count,
                max_juggernauts: def.max_juggernauts,
                carriers: carrier_count,
                max_carriers: def.max_carriers,
                roll: rng.next_f32(),
                extra_swarmer_roll: rng.next_f32(),
            });
            if squad_members.is_empty() {
                break;
            }
            let squad_id = next_squad_id.allocate();
            let anchor = pick_valid_alien_spawn(config, rng);
            let total = squad_members.len();
            for (idx, alien_type) in squad_members.into_iter().enumerate() {
                if is_advanced_alien(alien_type) {
                    juggernaut_count += 1;
                }
                if alien_type == AlienType::HiveCarrier {
                    carrier_count += 1;
                }
                let offset = to_bevy_vec2(calculate_squad_member_offset(idx, total, 95.0));
                let pos = to_bevy_vec2(clamp_to_world_bounds(
                    from_bevy_vec2(anchor + offset),
                    bounds,
                ));
                let entity = spawn_alien_entity(commands, alien_type, pos, next_alien_id, rng);
                commands.entity(entity).insert(SquadMember { squad_id });
                remaining -= 1;
            }
        }
    } else {
        for _ in 0..def.alien_cap {
            let alien_type = determine_sector_alien_type_with_caps(
                sector_id,
                juggernaut_count,
                carrier_count,
                rng.next_f32(),
            );
            if is_advanced_alien(alien_type) {
                juggernaut_count += 1;
            }
            if alien_type == AlienType::HiveCarrier {
                carrier_count += 1;
            }
            let pos = pick_valid_alien_spawn(config, rng);
            spawn_alien_entity(commands, alien_type, pos, next_alien_id, rng);
        }
    }

    for _ in 0..def.bonus_box_cap {
        spawn_bonus_box(commands, sector_id, config, rng);
    }

    if sector_id == SectorId::FrontierBay {
        spawn_frontier_ambient_ships(commands);
    }
    if sector_id == SectorId::DefenseGate {
        spawn_warp_core(commands);
    }

    spawn_sector_asteroids(commands, sector_id);
    restore_sector_outposts(
        commands,
        sector_id,
        registry,
        fleet_state,
        reserve_state,
        live_wing_count,
        has_mastery,
    );
    if conquest.should_spawn_stronghold(sector_id) {
        super::stronghold::spawn_sector_stronghold(
            commands,
            sector_id,
            conquest.is_replay_active(sector_id),
        );
    }
}

/// Spawns a single collectible `BonusBox` outside any active safe zone.
pub(super) fn spawn_bonus_box(
    commands: &mut Commands,
    sector_id: SectorId,
    config: &WorldConfig,
    rng: &mut SimRng,
) {
    let bounds = config.world_bounds();
    let excluded: Vec<_> = config.active_safe_zone().into_iter().collect();

    let mut pos = Vec2::new(bounds.max_x * 0.5, bounds.max_y * 0.5);
    for _ in 0..64 {
        let rx = 0.03 + rng.next_f32() * 0.94;
        let ry = 0.05 + rng.next_f32() * 0.90;
        let candidate = generate_random_position(bounds, rx, ry);
        let validated = validate_spawn_position(candidate, bounds, &excluded);
        if validated.is_valid {
            pos = to_bevy_vec2(validated.pos);
            break;
        }
    }

    let reward = roll_bonus_box_reward(sector_id, rng.next_f32());
    commands.spawn((
        SectorScoped,
        LootPickup {
            kind: LootKind::BonusBox,
            reward,
            lifetime_secs: f32::INFINITY,
            is_being_pulled: false,
        },
        Position2D(pos),
        Transform::from_xyz(pos.x, pos.y, 4.0),
    ));
}

#[derive(SystemParam)]
pub struct JumpGateResources<'w> {
    input: ResMut<'w, PlayerInput>,
    active_sector: ResMut<'w, ActiveSector>,
    config: ResMut<'w, WorldConfig>,
    rng: ResMut<'w, SimRng>,
    next_alien_id: ResMut<'w, NextAlienId>,
    next_squad_id: ResMut<'w, NextSquadId>,
    alien_respawns: ResMut<'w, PendingAlienRespawns>,
    box_respawns: ResMut<'w, PendingBonusBoxRespawns>,
    defense_state: ResMut<'w, DefenseWaveState>,
    conquest_state: ResMut<'w, ConquestState>,
    sector_registry: ResMut<'w, SectorRegistry>,
    clock_timers: Res<'w, SimClockTimers>,
    raid_state: ResMut<'w, SectorRaidState>,
    fleet_state: ResMut<'w, FleetCommandState>,
    reserve_state: ResMut<'w, EmpireReserveState>,
}

type JumpFleetRow = (
    Entity,
    &'static mut FleetUnit,
    &'static mut Position2D,
    &'static mut Transform,
    &'static mut Shield,
    &'static Health,
);
type JumpTurretFilter = (
    Without<Player>,
    Without<FleetUnit>,
    Without<JumpGate>,
    Without<MiningHub>,
    Without<OutpostFactory>,
);
type JumpFactoryFilter = (
    Without<Player>,
    Without<FleetUnit>,
    Without<JumpGate>,
    Without<MiningHub>,
    Without<DefenseTurret>,
);

type JumpGatesQuery<'w, 's> =
    Query<'w, 's, (&'static Position2D, &'static JumpGate), (Without<Player>, Without<FleetUnit>)>;
type JumpHubsQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static MiningHub,
        &'static Position2D,
        &'static Health,
        &'static Shield,
    ),
    (Without<Player>, Without<FleetUnit>, Without<JumpGate>),
>;

#[derive(SystemParam)]
pub struct JumpGateQueries<'w, 's> {
    player_q: Query<
        'w,
        's,
        (
            &'static mut Position2D,
            &'static mut DashState,
            &'static AimState,
        ),
        With<Player>,
    >,
    gates_q: JumpGatesQuery<'w, 's>,
    fleet_q: Query<'w, 's, JumpFleetRow, (Without<Player>, Without<JumpGate>)>,
    hubs_q: JumpHubsQuery<'w, 's>,
    turrets_q: Query<
        'w,
        's,
        (
            &'static DefenseTurret,
            &'static Position2D,
            &'static Health,
            &'static Shield,
        ),
        JumpTurretFilter,
    >,
    factories_q: Query<
        'w,
        's,
        (
            &'static OutpostFactory,
            &'static Position2D,
            &'static Health,
            &'static Shield,
        ),
        JumpFactoryFilter,
    >,
    raiders_q: Query<'w, 's, (&'static Alien, &'static RaiderTarget, &'static Health)>,
    old_entities_q: Query<'w, 's, Entity, With<SectorScoped>>,
}

/// Activates a Jump Gate when `PlayerInput.jump_gate_pressed` is set and the player
/// is within a gate's interaction radius, snapshotting open-sector outposts and transitioning
/// to the destination sector.
pub fn jump_gate_system(
    mut commands: Commands,
    mut res: JumpGateResources,
    mut sector_msgs: MessageWriter<SectorChangedMessage>,
    q: JumpGateQueries,
) {
    let JumpGateQueries {
        mut player_q,
        gates_q,
        mut fleet_q,
        hubs_q,
        turrets_q,
        factories_q,
        raiders_q,
        old_entities_q,
    } = q;
    if !res.input.jump_gate_pressed {
        return;
    }
    res.input.jump_gate_pressed = false;

    // Return gate in DefenseGate is locked during active combat waves or Victory modal (available during Prep)
    if res.active_sector.current == SectorId::DefenseGate
        && matches!(
            res.defense_state.phase,
            DefensePhase::Combat | DefensePhase::Victory
        )
    {
        return;
    }

    let Ok((mut player_pos, mut dash, aim)) = player_q.single_mut() else {
        return;
    };

    let matched = gates_q
        .iter()
        .find(|(gate_pos, gate)| player_pos.0.distance(gate_pos.0) <= gate.radius)
        .map(|(_, gate)| (gate.destination, gate.arrival_pos));

    let Some((destination, arrival_pos)) = matched else {
        return;
    };

    res.input.autopilot_target = None;
    let from = res.active_sector.current;
    snapshot_active_sector_outposts(
        from,
        res.clock_timers.sim_elapsed_secs,
        &mut res.sector_registry,
        hubs_q.iter(),
        turrets_q.iter(),
        factories_q.iter(),
        fleet_q.iter().map(|(_, u, _, _, sh, hp)| (u, hp, sh)),
    );

    if res.raid_state.active_raid_sector == Some(from) {
        demote_live_raid_to_offscreen(
            from,
            &mut res.raid_state,
            &res.conquest_state,
            hubs_q.iter().map(|(h, p, hp, _)| (h, p, hp)),
            raiders_q.iter(),
        );
    }

    despawn_sector_scoped(&mut commands, old_entities_q.iter());
    despawn_non_wing_fleet_units(&mut commands, fleet_q.iter().map(|(e, u, ..)| (e, u)));

    res.alien_respawns.timers.clear();
    res.box_respawns.timers.clear();
    res.defense_state.reset_run_state();
    res.conquest_state.clear_transient_siege_for_sector(from);

    res.active_sector.current = destination;

    player_pos.0 = arrival_pos;
    dash.active_timer = 0.0;
    dash.start = arrival_pos;
    dash.end = arrival_pos;

    let live_wing_count = fleet_q
        .iter()
        .filter(|(_, u, _, _, _, hp)| {
            !is_destroyed(hp.current) && u.assignment == FleetAssignment::FlagshipWing
        })
        .count();
    let has_mastery = res.defense_state.has_mastery();
    populate_sector_entities(
        &mut commands,
        SectorPopulateCtx {
            sector_id: destination,
            config: &mut res.config,
            rng: &mut res.rng,
            next_alien_id: &mut res.next_alien_id,
            next_squad_id: &mut res.next_squad_id,
            registry: &res.sector_registry,
            fleet_state: &mut res.fleet_state,
            reserve_state: &mut res.reserve_state,
            live_wing_count,
            has_mastery,
            conquest: &res.conquest_state,
        },
    );

    // Seamless Live Join: if destination had an active off-screen raid, promote remaining raiders into live Aliens
    promote_offscreen_raid_to_live(
        &mut commands,
        destination,
        arrival_pos,
        &mut res.raid_state,
        &res.sector_registry,
        &mut res.next_alien_id,
        &mut res.rng,
    );

    // Reposition only FlagshipWing units into escort formation around arrival_pos
    reposition_flagship_wing(
        &mut commands,
        arrival_pos,
        aim.angle,
        res.config.world_bounds(),
        false,
        fleet_q.iter_mut(),
    );

    sector_msgs.write(SectorChangedMessage {
        from,
        to: destination,
        arrival_pos,
    });
}

#[derive(SystemParam)]
pub struct LootTractorResources<'w> {
    time: Res<'w, Time<Fixed>>,
    active_sector: Res<'w, ActiveSector>,
    config: Res<'w, WorldConfig>,
    loadout: Res<'w, PlayerLoadout>,
    rng: ResMut<'w, SimRng>,
    progression: ResMut<'w, PlayerProgression>,
    ammo: ResMut<'w, AmmoStock>,
    box_respawns: ResMut<'w, PendingBonusBoxRespawns>,
    loot_msgs: MessageWriter<'w, LootCollectedMessage>,
}

/// Pulls nearby `LootPickup` entities toward the player with the tractor beam,
/// collects them on contact, ticks cargo-drop lifetimes, and respawns collected Bonus Boxes.
pub fn step_loot_and_tractor_system(
    mut commands: Commands,
    res: LootTractorResources,
    mut quest: QuestTracker,
    player_q: Query<&Position2D, With<Player>>,
    mut loot_q: Query<(Entity, &mut Position2D, &mut LootPickup), Without<Player>>,
) {
    let LootTractorResources {
        time,
        active_sector,
        config,
        loadout,
        mut rng,
        mut progression,
        mut ammo,
        mut box_respawns,
        mut loot_msgs,
    } = res;
    let dt = time.delta_secs();
    let Ok(player_pos_comp) = player_q.single() else {
        return;
    };
    let player_pos = from_bevy_vec2(player_pos_comp.0);

    for (entity, mut loot_pos_comp, mut pickup) in &mut loot_q {
        if pickup.lifetime_secs.is_finite() {
            pickup.lifetime_secs -= dt;
            if pickup.lifetime_secs <= 0.0 {
                commands.entity(entity).despawn();
                continue;
            }
        }

        let step = calculate_tractor_pull_step(
            from_bevy_vec2(loot_pos_comp.0),
            player_pos,
            loadout.tractor_pull_radius(),
            TRACTOR_COLLECT_RADIUS,
            loadout.tractor_pull_speed(),
            dt,
        );

        loot_pos_comp.0 = to_bevy_vec2(step.position);
        pickup.is_being_pulled = step.is_pulling;

        if step.collected {
            progression.credits = progression.credits.saturating_add(pickup.reward.credits);
            progression.scrap = progression.scrap.saturating_add(pickup.reward.scrap);
            if let Some((ammo_type, amount)) = pickup.reward.ammo {
                ammo.add(ammo_type, amount);
            }
            if pickup.reward.rockets > 0 {
                ammo.add_rockets(pickup.reward.rockets);
            }

            loot_msgs.write(LootCollectedMessage {
                pos: player_pos_comp.0,
                kind: pickup.kind,
                reward: pickup.reward,
            });
            quest.complete(QuestId::LootAndSalvage);

            if pickup.kind == LootKind::BonusBox {
                box_respawns.timers.push(BONUS_BOX_RESPAWN_SECS);
            }

            commands.entity(entity).despawn();
        }
    }

    if !box_respawns.timers.is_empty() {
        let mut ready_count = 0usize;
        box_respawns.timers.retain_mut(|timer| {
            *timer -= dt;
            if *timer <= 0.0 {
                ready_count += 1;
                false
            } else {
                true
            }
        });
        for _ in 0..ready_count {
            spawn_bonus_box(&mut commands, active_sector.current, &config, &mut rng);
        }
    }
}
