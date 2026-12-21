//! Galaxy Gate Defense Arena evacuation and Victory-transition hazard cleanup helpers.

use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::config::BASE_SAFE_ZONE;
use domain::fleet::FleetAssignment;
use domain::models::Faction;
use domain::sector::SectorId;

use crate::components::{
    DashState, DefenseTurret, FleetUnit, Health, LaserProjectile, LastHitTime, Player, Position2D,
    ProximityMine, Shield, WarpCore,
};
use crate::messages::SectorChangedMessage;
use crate::resources::{
    ActiveSector, ConquestState, DefenseWaveState, EmpireReserveState, FleetCommandState,
    NextAlienId, NextSquadId, PendingAlienRespawns, PendingBonusBoxRespawns, PlayerInput,
    SectorRegistry, SimRng, WorldConfig,
};
use crate::to_bevy_vec2;

use super::super::sectors::{
    SectorPopulateCtx, despawn_sector_scoped, populate_sector_entities, reposition_flagship_wing,
};

pub(super) type EvacuatePlayerQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Position2D,
        &'static mut Transform,
        &'static mut DashState,
        &'static mut LastHitTime,
        &'static mut Shield,
    ),
    (With<Player>, Without<DefenseTurret>, Without<FleetUnit>),
>;

pub(super) type EvacuateFleetQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut FleetUnit,
        &'static mut Position2D,
        &'static mut Transform,
        &'static mut Shield,
        &'static Health,
    ),
    (Without<Player>, Without<DefenseTurret>, Without<WarpCore>),
>;

pub(super) type EvacuatePlayerTuple<'a> = (
    Mut<'a, Position2D>,
    Mut<'a, Transform>,
    Mut<'a, DashState>,
    Mut<'a, LastHitTime>,
    Mut<'a, Shield>,
);

pub(super) struct EvacuateWorld<'a> {
    pub active_sector: &'a mut ActiveSector,
    pub player_input: &'a mut PlayerInput,
    pub config: &'a mut WorldConfig,
    pub rng: &'a mut SimRng,
    pub next_alien_id: &'a mut NextAlienId,
    pub next_squad_id: &'a mut NextSquadId,
    pub alien_respawns: &'a mut PendingAlienRespawns,
    pub box_respawns: &'a mut PendingBonusBoxRespawns,
    pub defense_state: &'a mut DefenseWaveState,
    pub conquest_state: &'a mut ConquestState,
    pub sector_registry: &'a SectorRegistry,
    pub fleet_state: &'a mut FleetCommandState,
    pub reserve_state: &'a mut EmpireReserveState,
}

/// Despawns all hostile [`LaserProjectile`] and [`ProximityMine`] hazards in the Defense Gate
/// arena when entering [`crate::DefensePhase::Victory`] so lingering Phase 3 Boss projectiles or
/// mines cannot destroy the [`WarpCore`] during the Victory modal or bleed into Endless Wave 11.
pub(super) fn despawn_hostile_arena_hazards<'a>(
    commands: &mut Commands,
    projectiles: impl IntoIterator<Item = (Entity, &'a LaserProjectile)>,
    mines: impl IntoIterator<Item = (Entity, &'a ProximityMine)>,
) {
    for (entity, proj) in projectiles {
        if Faction::Player.is_hostile_to(proj.faction) {
            commands.entity(entity).despawn();
        }
    }
    for (entity, mine) in mines {
        if Faction::Player.is_hostile_to(mine.faction) {
            commands.entity(entity).despawn();
        }
    }
}

/// Evacuates the player and surviving `FlagshipWing` units safely from `DefenseGate` back to
/// `FrontierBay`'s Base Safe Zone, resetting transient arena state and repopulating Frontier Bay.
pub(super) fn evacuate_defense_gate_to_frontier_bay<'a>(
    commands: &mut Commands,
    world: EvacuateWorld<'_>,
    sector_changed: &mut MessageWriter<SectorChangedMessage>,
    arena_entities: impl IntoIterator<Item = Entity>,
    mut player_opt: Option<EvacuatePlayerTuple<'a>>,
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
    despawn_sector_scoped(commands, arena_entities);
    world.alien_respawns.timers.clear();
    world.box_respawns.timers.clear();
    world.defense_state.reset_run_state();
    world
        .conquest_state
        .clear_transient_siege_for_sector(SectorId::DefenseGate);

    let fleet_vec: Vec<_> = fleet_units.into_iter().collect();
    let live_wing_count = fleet_vec
        .iter()
        .filter(|(_, u, _, _, _, hp)| {
            !is_destroyed(hp.current) && u.assignment == FleetAssignment::FlagshipWing
        })
        .count();

    world.active_sector.current = SectorId::FrontierBay;
    populate_sector_entities(
        commands,
        SectorPopulateCtx {
            sector_id: SectorId::FrontierBay,
            config: world.config,
            rng: world.rng,
            next_alien_id: world.next_alien_id,
            next_squad_id: world.next_squad_id,
            registry: world.sector_registry,
            fleet_state: world.fleet_state,
            reserve_state: world.reserve_state,
            live_wing_count,
            has_mastery: world.defense_state.has_mastery(),
            conquest: world.conquest_state,
        },
    );

    let respawn_pos = to_bevy_vec2(BASE_SAFE_ZONE.center());
    world.player_input.autopilot_target = None;
    if let Some((ref mut p_pos, ref mut tf, ref mut dash, ref mut last_hit, ref mut shield)) =
        player_opt
    {
        p_pos.0 = respawn_pos;
        tf.translation.x = respawn_pos.x;
        tf.translation.y = respawn_pos.y;
        **dash = DashState::default();
        last_hit.0 = -100.0;
        shield.current = shield.max;
    }

    reposition_flagship_wing(
        commands,
        respawn_pos,
        0.0,
        world.config.world_bounds(),
        true,
        fleet_vec,
    );

    sector_changed.write(SectorChangedMessage {
        from: SectorId::DefenseGate,
        to: SectorId::FrontierBay,
        arrival_pos: respawn_pos,
    });
}
