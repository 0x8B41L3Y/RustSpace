//! Multi-sector population, Jump Gate transitions, tractor-beam loot collection,
//! and Bonus Box respawn systems.

use bevy::prelude::*;
use domain::fleet::calculate_escort_slot_position;
use domain::loot::{LootKind, calculate_tractor_pull_step, roll_bonus_box_reward};
use domain::models::AlienType;
use domain::movement::clamp_to_world_bounds;
use domain::sector::{SectorId, determine_sector_alien_type_with_caps, sector_definition};
use domain::spawn::{generate_random_position, is_advanced_alien, validate_spawn_position};

use crate::components::{
    AimState, Alien, AlliedShieldTether, AmbientShip, BaseSafeZone, DashState, DefenseTurret,
    FleetOrder, FleetUnit, HomingRocket, JumpGate, LaserProjectile, LootPickup, Player, Position2D,
    ProximityMine, WarpCore,
};
use crate::messages::{LootCollectedMessage, SectorChangedMessage};
use crate::resources::{
    ActiveSector, AmmoStock, DefensePhase, DefenseWaveState, NextAlienId, PendingAlienRespawns,
    PendingBonusBoxRespawns, PlayerInput, PlayerLoadout, PlayerProgression, SimRng, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::defense::spawn_warp_core;
use super::npc_roles::spawn_frontier_ambient_ships;
use super::{pick_valid_alien_spawn, spawn_alien_entity};

pub const JUMP_GATE_RADIUS: f32 = 110.0;
pub const CARGO_DROP_LIFETIME_SECS: f32 = 45.0;
pub const BONUS_BOX_RESPAWN_SECS: f32 = 20.0;
pub const TRACTOR_PULL_RADIUS: f32 = 120.0;
pub const TRACTOR_COLLECT_RADIUS: f32 = 32.0;
pub const TRACTOR_PULL_SPEED: f32 = 380.0;

/// Updates `WorldConfig` for `sector_id` and spawns its Base Safe Zone (if any),
/// Jump Gates, sector-weighted aliens, and initial Bonus Boxes.
pub(super) fn populate_sector_entities(
    commands: &mut Commands,
    sector_id: SectorId,
    config: &mut WorldConfig,
    rng: &mut SimRng,
    next_alien_id: &mut NextAlienId,
) {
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
            BaseSafeZone,
            Position2D(center),
            Transform::from_xyz(center.x, center.y, -10.0),
        ));
    }

    for gate in &def.jump_gates {
        let pos = to_bevy_vec2(gate.position);
        commands.spawn((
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

    for _ in 0..def.bonus_box_cap {
        spawn_bonus_box(commands, sector_id, config, rng);
    }

    if sector_id == SectorId::FrontierBay {
        spawn_frontier_ambient_ships(commands);
    }
    if sector_id == SectorId::DefenseGate {
        spawn_warp_core(commands);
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

/// Activates a Jump Gate when `PlayerInput.jump_gate_pressed` is set and the player
/// is within a gate's interaction radius, transitioning to the destination sector.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn jump_gate_system(
    mut commands: Commands,
    mut input: ResMut<PlayerInput>,
    mut active_sector: ResMut<ActiveSector>,
    mut config: ResMut<WorldConfig>,
    mut rng: ResMut<SimRng>,
    mut next_alien_id: ResMut<NextAlienId>,
    mut alien_respawns: ResMut<PendingAlienRespawns>,
    mut box_respawns: ResMut<PendingBonusBoxRespawns>,
    mut defense_state: ResMut<DefenseWaveState>,
    mut sector_msgs: MessageWriter<SectorChangedMessage>,
    mut player_q: Query<(&mut Position2D, &mut DashState, &AimState), With<Player>>,
    gates_q: Query<(&Position2D, &JumpGate), (Without<Player>, Without<FleetUnit>)>,
    mut fleet_q: Query<
        (Entity, &mut FleetUnit, &mut Position2D, &mut Transform),
        (Without<Player>, Without<JumpGate>),
    >,
    old_entities_q: Query<
        Entity,
        Or<(
            With<Alien>,
            With<WarpCore>,
            With<DefenseTurret>,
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
    if !input.jump_gate_pressed {
        return;
    }
    input.jump_gate_pressed = false;

    // Return gate in DefenseGate is locked during active combat waves (available during Prep)
    if active_sector.current == SectorId::DefenseGate && defense_state.phase == DefensePhase::Combat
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

    for entity in &old_entities_q {
        commands.entity(entity).despawn();
    }

    alien_respawns.timers.clear();
    box_respawns.timers.clear();
    defense_state.active = false;
    defense_state.phase = DefensePhase::Inactive;
    defense_state.enemies_remaining_to_spawn.clear();

    let from = active_sector.current;
    active_sector.current = destination;

    player_pos.0 = arrival_pos;
    dash.active_timer = 0.0;
    dash.start = arrival_pos;
    dash.end = arrival_pos;

    populate_sector_entities(
        &mut commands,
        destination,
        &mut config,
        &mut rng,
        &mut next_alien_id,
    );

    // Reposition all living Personal Fleet units into escort formation around arrival_pos
    let total_fleet = fleet_q.iter().count();
    let new_bounds = config.world_bounds();
    for (idx, (entity, mut unit, mut fpos, mut ftf)) in fleet_q.iter_mut().enumerate() {
        unit.slot_index = idx;
        unit.order = FleetOrder::EscortFlagship;
        unit.heading = aim.angle;
        let raw_slot = calculate_escort_slot_position(
            from_bevy_vec2(arrival_pos),
            aim.angle,
            idx,
            total_fleet,
        );
        let clamped = to_bevy_vec2(clamp_to_world_bounds(raw_slot, new_bounds));
        fpos.0 = clamped;
        ftf.translation.x = clamped.x;
        ftf.translation.y = clamped.y;
        ftf.rotation = Quat::from_rotation_z(aim.angle);
        commands.entity(entity).remove::<AlliedShieldTether>();
    }

    sector_msgs.write(SectorChangedMessage {
        from,
        to: destination,
        arrival_pos,
    });
}

/// Pulls nearby `LootPickup` entities toward the player with the tractor beam,
/// collects them on contact, ticks cargo-drop lifetimes, and respawns collected Bonus Boxes.
#[allow(clippy::too_many_arguments)]
pub fn step_loot_and_tractor_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    loadout: Res<PlayerLoadout>,
    mut rng: ResMut<SimRng>,
    mut progression: ResMut<PlayerProgression>,
    mut ammo: ResMut<AmmoStock>,
    mut box_respawns: ResMut<PendingBonusBoxRespawns>,
    mut loot_msgs: MessageWriter<LootCollectedMessage>,
    player_q: Query<&Position2D, With<Player>>,
    mut loot_q: Query<(Entity, &mut Position2D, &mut LootPickup), Without<Player>>,
) {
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
