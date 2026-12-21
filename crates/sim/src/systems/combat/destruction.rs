//! Alien destruction rewards/cargo drops and player death/respawn sector transitions.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::{calculate_reward_healing, is_destroyed};
use domain::config::{BASE_SAFE_ZONE, KILL_REWARD_HP_GAIN, KILL_REWARD_SHIELD_GAIN, alien_stats};
use domain::fleet::FleetAssignment;
use domain::loot::{LootKind, roll_enemy_cargo_drop};
use domain::models::AlienType;
use domain::sector::{SectorId, sector_definition};

use crate::components::{
    Alien, CarrierSpawner, DashState, DefenseTurret, FleetUnit, Health, JuggernautBarrage,
    LastHitTime, LootPickup, MiningHub, MiteOwner, OutpostFactory, Player, Position2D,
    RaiderTarget, SectorScoped, Shield, SniperTelegraph, StrongholdGarrisonMember, SwarmerLunge,
};
use crate::messages::{AlienDestroyedMessage, PlayerDestroyedMessage, SectorChangedMessage};
use crate::resources::{
    ActiveSector, ConquestState, DefenseWaveState, EmpireReserveState, FleetCommandState,
    NextAlienId, NextSquadId, PendingAlienRespawns, PendingBonusBoxRespawns, PlayerInput,
    PlayerProgression, SectorRaidState, SectorRegistry, SimClockTimers, SimRng, WorldConfig,
};
use crate::to_bevy_vec2;

use super::super::industry::{demote_live_raid_to_offscreen, snapshot_active_sector_outposts};
use super::super::sectors::{
    CARGO_DROP_LIFETIME_SECS, SectorPopulateCtx, despawn_non_wing_fleet_units,
    despawn_sector_scoped, populate_sector_entities, reposition_flagship_wing,
};

#[derive(SystemParam)]
pub struct AlienDestructResources<'w> {
    active_sector: Res<'w, ActiveSector>,
    config: Res<'w, WorldConfig>,
    rng: ResMut<'w, SimRng>,
    progression: ResMut<'w, PlayerProgression>,
    respawns: ResMut<'w, PendingAlienRespawns>,
    destroyed_messages: MessageWriter<'w, AlienDestroyedMessage>,
}

type AlienDestructRow = (
    Entity,
    &'static Alien,
    &'static Position2D,
    &'static Health,
    Option<&'static MiteOwner>,
    Option<&'static StrongholdGarrisonMember>,
);

/// Processes destroyed aliens: awards XP/Credits/Scrap, applies kill-heal, spawns physical
/// Enemy Cargo Drops, schedules respawn, and despawns the alien.
pub fn alien_destruction_system(
    mut commands: Commands,
    res: AlienDestructResources,
    alien_q: Query<AlienDestructRow, Without<Player>>,
    mut carrier_q: Query<&mut CarrierSpawner, With<Alien>>,
    mut player_q: Query<(&mut Health, &mut Shield), With<Player>>,
) {
    let AlienDestructResources {
        active_sector,
        config,
        mut rng,
        mut progression,
        mut respawns,
        mut destroyed_messages,
    } = res;
    let sector_def = sector_definition(active_sector.current);

    for (entity, alien, pos, health, mite_owner, garrison_member) in &alien_q {
        if !is_destroyed(health.current) {
            continue;
        }

        let stats = alien_stats(alien.alien_type);
        let scaled_credits =
            (stats.credits_reward as f32 * sector_def.credit_multiplier).round() as u32;
        let scaled_scrap = (stats.scrap_reward as f32 * sector_def.scrap_multiplier).round() as u32;

        progression.aliens_defeated += 1;
        progression.xp = progression.xp.saturating_add(stats.experience_reward);
        progression.credits = progression.credits.saturating_add(scaled_credits);
        progression.scrap = progression.scrap.saturating_add(scaled_scrap);

        if let Ok((mut player_hp, mut player_shield)) = player_q.single_mut()
            && !is_destroyed(player_hp.current)
        {
            let healed = calculate_reward_healing(
                player_hp.current,
                player_shield.current,
                player_hp.max,
                player_shield.max,
                KILL_REWARD_HP_GAIN,
                KILL_REWARD_SHIELD_GAIN,
            );
            player_hp.current = healed.new_hp;
            player_shield.current = healed.new_shield;
        }

        if alien.alien_type != AlienType::Mite {
            let cargo_reward =
                roll_enemy_cargo_drop(alien.alien_type, active_sector.current, rng.next_f32());
            commands.spawn((
                SectorScoped,
                LootPickup {
                    kind: LootKind::CargoDrop,
                    reward: cargo_reward,
                    lifetime_secs: CARGO_DROP_LIFETIME_SECS,
                    is_being_pulled: false,
                },
                Position2D(pos.0),
                Transform::from_xyz(pos.0.x, pos.0.y, 4.0),
            ));
        }

        destroyed_messages.write(AlienDestroyedMessage {
            alien_entity: entity,
            alien_id: alien.id,
            alien_type: alien.alien_type,
            position: pos.0,
        });

        if let Some(owner) = mite_owner {
            if let Ok(mut spawner) = carrier_q.get_mut(owner.0) {
                spawner.active_mites = spawner.active_mites.saturating_sub(1);
            }
        } else if alien.alien_type != AlienType::Mite
            && garrison_member.is_none()
            && active_sector.current != SectorId::DefenseGate
        {
            respawns.timers.push(config.alien_respawn_delay_secs);
        }

        commands.entity(entity).despawn();
    }
}

#[derive(SystemParam)]
pub struct PlayerRespawnResources<'w> {
    active_sector: ResMut<'w, ActiveSector>,
    player_input: ResMut<'w, PlayerInput>,
    config: ResMut<'w, WorldConfig>,
    rng: ResMut<'w, SimRng>,
    next_alien_id: ResMut<'w, NextAlienId>,
    next_squad_id: ResMut<'w, NextSquadId>,
    alien_respawns: ResMut<'w, PendingAlienRespawns>,
    box_respawns: ResMut<'w, PendingBonusBoxRespawns>,
    defense_state: ResMut<'w, DefenseWaveState>,
    sector_registry: ResMut<'w, SectorRegistry>,
    clock_timers: Res<'w, SimClockTimers>,
    raid_state: ResMut<'w, SectorRaidState>,
    fleet_state: ResMut<'w, FleetCommandState>,
    reserve_state: ResMut<'w, EmpireReserveState>,
    conquest_state: ResMut<'w, ConquestState>,
}

type RespawnPlayerRow = (
    &'static mut Position2D,
    &'static mut Health,
    &'static mut Shield,
    &'static mut DashState,
    &'static mut LastHitTime,
);

type RespawnFleetRow = (
    Entity,
    &'static mut FleetUnit,
    &'static mut Position2D,
    &'static mut Transform,
    &'static mut Shield,
    &'static Health,
);

type RespawnTurretFilter = (
    Without<Player>,
    Without<FleetUnit>,
    Without<MiningHub>,
    Without<OutpostFactory>,
);

type RespawnFactoryFilter = (
    Without<Player>,
    Without<FleetUnit>,
    Without<MiningHub>,
    Without<DefenseTurret>,
);

type RespawnHubsQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static MiningHub,
        &'static Position2D,
        &'static Health,
        &'static Shield,
    ),
    (Without<Player>, Without<FleetUnit>),
>;

#[derive(SystemParam)]
pub struct PlayerRespawnQueries<'w, 's> {
    player_q: Query<'w, 's, RespawnPlayerRow, With<Player>>,
    sniper_telegraphs: Query<'w, 's, Entity, (With<Alien>, With<SniperTelegraph>)>,
    swarmer_lunges: Query<'w, 's, Entity, (With<Alien>, With<SwarmerLunge>)>,
    jugg_barrages: Query<'w, 's, &'static mut JuggernautBarrage, With<Alien>>,
    fleet_q: Query<'w, 's, RespawnFleetRow, Without<Player>>,
    hubs_q: RespawnHubsQuery<'w, 's>,
    turrets_q: Query<
        'w,
        's,
        (
            &'static DefenseTurret,
            &'static Position2D,
            &'static Health,
            &'static Shield,
        ),
        RespawnTurretFilter,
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
        RespawnFactoryFilter,
    >,
    raiders_q:
        Query<'w, 's, (&'static Alien, &'static RaiderTarget, &'static Health), Without<Player>>,
    old_sector_entities: Query<'w, 's, Entity, With<SectorScoped>>,
}

/// Handles player destruction: emits `PlayerDestroyedMessage`, respawns at Frontier Bay's
/// Base Safe Zone with full HP/Shield (snapshotting outposts & repopulating Frontier Bay and
/// emitting `SectorChangedMessage` if destroyed in a deep sector), resets `DashState` &
/// `LastHitTime`, and clears `SniperTelegraph` locks.
pub fn player_death_and_respawn_system(
    mut commands: Commands,
    mut res: PlayerRespawnResources,
    mut destroyed_messages: MessageWriter<PlayerDestroyedMessage>,
    mut sector_messages: MessageWriter<SectorChangedMessage>,
    q: PlayerRespawnQueries,
) {
    let PlayerRespawnQueries {
        mut player_q,
        sniper_telegraphs,
        swarmer_lunges,
        mut jugg_barrages,
        mut fleet_q,
        hubs_q,
        turrets_q,
        factories_q,
        raiders_q,
        old_sector_entities,
    } = q;
    let Ok((mut player_pos, mut player_hp, mut player_shield, mut dash, mut last_hit)) =
        player_q.single_mut()
    else {
        return;
    };

    if !is_destroyed(player_hp.current) {
        return;
    }

    res.player_input.autopilot_target = None;
    destroyed_messages.write(PlayerDestroyedMessage {
        position: player_pos.0,
    });

    if res.active_sector.current != SectorId::FrontierBay {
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
        despawn_sector_scoped(&mut commands, old_sector_entities.iter());
        despawn_non_wing_fleet_units(&mut commands, fleet_q.iter().map(|(e, u, ..)| (e, u)));
        res.alien_respawns.timers.clear();
        res.box_respawns.timers.clear();
        res.defense_state.reset_run_state();
        res.conquest_state.clear_transient_siege_for_sector(from);

        let live_wing_count = fleet_q
            .iter()
            .filter(|(_, u, _, _, _, hp)| {
                !is_destroyed(hp.current) && u.assignment == FleetAssignment::FlagshipWing
            })
            .count();
        res.active_sector.current = SectorId::FrontierBay;
        let has_mastery = res.defense_state.has_mastery();
        populate_sector_entities(
            &mut commands,
            SectorPopulateCtx {
                sector_id: SectorId::FrontierBay,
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

        let respawn_pos = to_bevy_vec2(BASE_SAFE_ZONE.center());
        player_pos.0 = respawn_pos;
        sector_messages.write(SectorChangedMessage {
            from,
            to: SectorId::FrontierBay,
            arrival_pos: respawn_pos,
        });
    } else {
        player_pos.0 = to_bevy_vec2(res.config.safe_zone_rect().center());
        for alien_entity in &sniper_telegraphs {
            commands.entity(alien_entity).remove::<SniperTelegraph>();
        }
        for alien_entity in &swarmer_lunges {
            commands.entity(alien_entity).remove::<SwarmerLunge>();
        }
        for mut barrage in &mut jugg_barrages {
            barrage.telegraph_timer = 0.0;
        }
    }

    player_hp.current = player_hp.max;
    player_shield.current = player_shield.max;
    *dash = DashState::default();
    last_hit.0 = -100.0;

    // Warp surviving FlagshipWing units back to Frontier Bay Base Safe Zone and restore shields
    reposition_flagship_wing(
        &mut commands,
        player_pos.0,
        0.0,
        res.config.world_bounds(),
        true,
        fleet_q.iter_mut(),
    );
}
