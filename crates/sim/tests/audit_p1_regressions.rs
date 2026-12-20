//! Headless integration regression tests for Batch 2 P1 simulation fixes:
//! - Orphaned garrison rebinding on hub loss/sell & dead-hub transit arrival (or docking to Reserve)
//! - Fleet command target validation (`AssignFleetToGarrisonMessage` rejected in `DefenseGate`)
//! - Reserve recall/deploy blocked during active live or off-screen raids
//! - Wave 10 `DefensePhase::Victory` hazard despawn & `StartDefenseWaveEarlyMessage` pause guard
//! - Same-frame duplicate `LaunchReplaySiegeMessage` stronghold deduplication

mod common;

use bevy::prelude::*;
use common::{build_headless_sim_app, step_ticks, warp_to_sector};
use domain::defense::DEFENSE_VICTORY_WAVE;
use domain::fleet::{EmpireReservePool, FleetAssignment, FleetUnitKind, TransitSquad};
use domain::industry::{
    ForgeRecipe, SavedSectorStructure, ShipyardOutputMode, ShipyardRecipe, StructureKind,
    sector_asteroid_nodes,
};
use domain::models::{Faction, LaserAmmoType, Position};
use domain::save::SavedFleetUnit;
use domain::sector::SectorId;
use sim::{
    ActiveOffscreenRaid, AssignFleetToGarrisonMessage, ConquestState, DefensePhase,
    DefenseWaveState, DeployFromReserveMessage, DevCommandMessage,
    DispatchCrossSectorTransitMessage, EmpireReserveState, FleetTransitRegistry, FleetUnit, Health,
    LaserProjectile, LaunchReplaySiegeMessage, MiningHub, PersistentSectorData,
    PlaceOutpostStructureMessage, PlayerProgression, Position2D, ProximityMine,
    RecallToReserveMessage, RecruitFleetUnitMessage, SectorRaidState, SectorRegistry, SectorScoped,
    SellOutpostStructureMessage, SimPaused, StartDefenseWaveEarlyMessage, StrongholdCore,
    to_bevy_vec2,
};

#[test]
fn hub_loss_and_dead_hub_transit_rebind_to_surviving_hub_or_dock_to_reserve() {
    let mut app = build_headless_sim_app(0xB2F1_0001);
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 500_000;
        prog.scrap = 500;
        prog.ore = 500;
    }

    // Build Hub #1 and Hub #2 in FrontierBay
    let asteroids = sector_asteroid_nodes(SectorId::FrontierBay);
    let hub1_pos = to_bevy_vec2(Position::new(
        asteroids[0].position.x + 140.0,
        asteroids[0].position.y,
    ));
    let hub2_pos = to_bevy_vec2(Position::new(
        asteroids[3].position.x + 140.0,
        asteroids[3].position.y,
    ));
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub1_pos,
    });
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub2_pos,
    });
    step_ticks(&mut app, 2);

    let mut hub_ids: Vec<u64> = {
        let mut q = app.world_mut().query::<&MiningHub>();
        q.iter(app.world()).map(|h| h.structure_id).collect()
    };
    hub_ids.sort_unstable();
    assert_eq!(hub_ids.len(), 2);
    let (hub1_id, hub2_id) = (hub_ids[0], hub_ids[1]);

    // Recruit 2 Vanguards and assign them to Hub #1
    for _ in 0..2 {
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
    }
    step_ticks(&mut app, 2);
    let unit_ids: Vec<u64> = {
        let mut q = app.world_mut().query::<&FleetUnit>();
        q.iter(app.world()).map(|u| u.id).collect()
    };
    app.world_mut().write_message(AssignFleetToGarrisonMessage {
        unit_ids,
        hub_id: hub1_id,
    });
    step_ticks(&mut app, 2);

    // Queue an inbound transit squad targeting Hub #1 (which is about to be sold)
    app.world_mut()
        .resource_mut::<FleetTransitRegistry>()
        .squads
        .push(TransitSquad {
            id: 77,
            from_sector: SectorId::AmberBelt,
            to_sector: SectorId::FrontierBay,
            target_hub_id: Some(hub1_id),
            units: vec![SavedFleetUnit {
                kind: FleetUnitKind::SiegeFrigate,
                hp: 8_500.0,
                shield: 6_500.0,
            }],
            remaining_secs: 0.05,
            total_secs: 8.0,
        });

    // Sell Hub #1 -> existing Hub #1 garrisons and arriving transit squad must rebind to Hub #2
    app.world_mut().write_message(SellOutpostStructureMessage {
        structure_id: hub1_id,
    });
    step_ticks(&mut app, 10);

    {
        let mut q = app.world_mut().query::<(&FleetUnit, &Health)>();
        let live: Vec<_> = q
            .iter(app.world())
            .filter(|(_, hp)| hp.current > 0.0)
            .map(|(u, _)| (u.kind, u.assignment))
            .collect();
        assert_eq!(
            live.len(),
            3,
            "2 rebound garrisons + 1 arrived transit frigate must all live"
        );
        assert!(live.iter().all(|(_, a)| {
            *a == FleetAssignment::Garrison {
                sector: SectorId::FrontierBay,
                hub_id: hub2_id,
            }
        }));
    }

    // Queue another transit squad targeting Hub #2, then destroy Hub #2 (last hub in sector)
    app.world_mut()
        .resource_mut::<FleetTransitRegistry>()
        .squads
        .push(TransitSquad {
            id: 78,
            from_sector: SectorId::AmberBelt,
            to_sector: SectorId::FrontierBay,
            target_hub_id: Some(hub2_id),
            units: vec![SavedFleetUnit {
                kind: FleetUnitKind::AegisSupportDrone,
                hp: 4_000.0,
                shield: 5_500.0,
            }],
            remaining_secs: 0.05,
            total_secs: 8.0,
        });
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Health, With<MiningHub>>();
        for mut hp in q.iter_mut(app.world_mut()) {
            hp.current = 0.0;
        }
    }
    step_ticks(&mut app, 10);

    // Zero hubs remain -> all 3 live garrisons + 1 arriving transit drone dock into Reserve
    {
        let mut q = app.world_mut().query::<&FleetUnit>();
        assert_eq!(
            q.iter(app.world()).count(),
            0,
            "No orphaned garrison entities may remain after last hub falls"
        );
    }
    let pool = app.world().resource::<EmpireReserveState>().pool;
    assert_eq!(pool.vanguards, 2);
    assert_eq!(pool.frigates, 1);
    assert_eq!(pool.aegis_drones, 1);
}

#[test]
fn assign_fleet_to_garrison_is_rejected_in_defense_gate_and_dead_hub_transit_rejected() {
    let mut app = build_headless_sim_app(0xB2F1_0002);
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 200;
    }

    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    step_ticks(&mut app, 2);

    let unit_id = {
        let mut q = app.world_mut().query::<&FleetUnit>();
        q.single(app.world()).expect("unit").id
    };

    // Attempt transit dispatch to a dead/non-existent hub in AmberBelt -> rejected
    app.world_mut()
        .write_message(DispatchCrossSectorTransitMessage {
            from_sector: SectorId::FrontierBay,
            from_hub_id: None,
            to_sector: SectorId::AmberBelt,
            to_hub_id: 999,
            vanguards: 1,
            aegis_drones: 0,
            frigates: 0,
        });
    step_ticks(&mut app, 2);
    assert!(
        app.world()
            .resource::<FleetTransitRegistry>()
            .squads
            .is_empty(),
        "Transit dispatch to non-existent hub must be rejected"
    );

    // Enter DefenseGate and attempt to assign flagship wingman to a garrison -> rejected
    warp_to_sector(&mut app, SectorId::DefenseGate);
    app.world_mut().write_message(AssignFleetToGarrisonMessage {
        unit_ids: vec![unit_id],
        hub_id: 1,
    });
    step_ticks(&mut app, 2);

    let assignment = {
        let mut q = app.world_mut().query::<&FleetUnit>();
        q.single(app.world()).expect("unit").assignment
    };
    assert_eq!(
        assignment,
        FleetAssignment::FlagshipWing,
        "AssignFleetToGarrisonMessage must be rejected inside DefenseGate"
    );
}

#[test]
fn reserve_recall_and_deploy_are_blocked_during_active_raids() {
    let mut app = build_headless_sim_app(0xB2F1_0003);
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 200;
    }
    app.world_mut().resource_mut::<EmpireReserveState>().pool = EmpireReservePool {
        vanguards: 5,
        aegis_drones: 0,
        frigates: 0,
    };

    // Seed off-screen AmberBelt hub #10 with 2 garrison units and an active off-screen raid
    app.world_mut()
        .resource_mut::<SectorRegistry>()
        .sectors
        .insert(
            SectorId::AmberBelt,
            PersistentSectorData {
                structures: vec![SavedSectorStructure {
                    structure_id: 10,
                    kind: StructureKind::MiningHub,
                    position: Position::new(2_160.0, 2_860.0),
                    hp: 14_000.0,
                    shield: 8_000.0,
                    tier: 1,
                    parent_hub_id: 0,
                    forge_recipe: ForgeRecipe::default(),
                    shipyard_recipe: ShipyardRecipe::default(),
                    paused: false,
                    output_mode: ShipyardOutputMode::default(),
                    cycle_progress: 0.0,
                    ore_remainder: 0.0,
                }],
                garrison_units: vec![
                    domain::fleet::SavedGarrisonUnit {
                        kind: FleetUnitKind::VanguardInterceptor,
                        hp: 500.0,
                        shield: 0.0,
                        hub_id: 10,
                    };
                    2
                ],
                ..Default::default()
            },
        );
    app.world_mut()
        .resource_mut::<SectorRaidState>()
        .offscreen_raids
        .push(ActiveOffscreenRaid {
            sector: SectorId::AmberBelt,
            target_hub_id: 10,
            raider_power: 90.0,
            initial_raider_power: 90.0,
            remaining_raiders: 3,
            alert_cooldown: 10.0,
            low_hp_alerted: false,
        });

    // Attempt both recall and deploy against raided AmberBelt -> both must be blocked
    app.world_mut().write_message(RecallToReserveMessage {
        sector: SectorId::AmberBelt,
        hub_id: Some(10),
        unit_ids: None,
        recall_all_garrison: true,
    });
    app.world_mut().write_message(DeployFromReserveMessage {
        sector: SectorId::AmberBelt,
        hub_id: 10,
        vanguards: 3,
        aegis_drones: 0,
        frigates: 0,
    });
    step_ticks(&mut app, 2);

    assert_eq!(
        app.world().resource::<EmpireReserveState>().pool.vanguards,
        5,
        "Reserve pool must remain unchanged while sector is under off-screen raid"
    );
    assert_eq!(
        app.world()
            .resource::<SectorRegistry>()
            .sectors
            .get(&SectorId::AmberBelt)
            .unwrap()
            .garrison_units
            .len(),
        2,
        "Garrison units must not be recalled or deployed during an active raid"
    );
}

#[test]
fn defense_gate_victory_despawns_hostile_hazards_and_start_early_respects_sim_paused() {
    let mut app = build_headless_sim_app(0xB2F1_0004);
    warp_to_sector(&mut app, SectorId::DefenseGate);

    // 1. StartDefenseWaveEarlyMessage must be ignored while SimPaused(true)
    app.world_mut().resource_mut::<SimPaused>().0 = true;
    app.world_mut().write_message(StartDefenseWaveEarlyMessage);
    app.update();
    assert!(
        matches!(
            app.world().resource::<DefenseWaveState>().phase,
            DefensePhase::Prep { .. }
        ),
        "StartDefenseWaveEarlyMessage must be ignored while SimPaused(true)"
    );
    // Unpausing must not retroactively fire the drained message
    app.world_mut().resource_mut::<SimPaused>().0 = false;
    app.update();
    assert!(matches!(
        app.world().resource::<DefenseWaveState>().phase,
        DefensePhase::Prep { .. }
    ));

    // 2. Skip to Wave 10 Combat with lingering hostile mine & hostile projectile, then clear -> Victory
    app.world_mut()
        .write_message(DevCommandMessage::SkipToDefenseWave10);
    app.update();
    {
        let mut ds = app.world_mut().resource_mut::<DefenseWaveState>();
        ds.wave_number = DEFENSE_VICTORY_WAVE;
        ds.phase = DefensePhase::Combat;
        ds.enemies_remaining_to_spawn.clear();
        ds.endless_mode = false;
        ds.victory_claimed_this_run = false;
    }

    // Spawn lingering hostile Phase 3 ProximityMine & hostile LaserProjectile
    app.world_mut().spawn((
        SectorScoped,
        ProximityMine {
            faction: Faction::Enemy,
            arm_timer: 1.0,
            lifetime: 10.0,
            trigger_radius: 65.0,
            blast_radius: 110.0,
            damage: 2_800.0,
        },
        Position2D(Vec2::new(1_600.0, 1_200.0)),
        Transform::from_xyz(1_600.0, 1_200.0, 4.5),
    ));
    app.world_mut().spawn((
        SectorScoped,
        LaserProjectile {
            faction: Faction::Enemy,
            owner_entity: None,
            ammo_type: LaserAmmoType::Plasma,
            angle: 0.0,
            speed: 500.0,
            traveled: 0.0,
            max_range: 1_000.0,
            damage: 900.0,
            is_mortar: false,
            splash_radius: 0.0,
        },
        Position2D(Vec2::new(1_550.0, 1_200.0)),
        Transform::from_xyz(1_550.0, 1_200.0, 8.0),
    ));

    step_ticks(&mut app, 2);

    assert_eq!(
        app.world().resource::<DefenseWaveState>().phase,
        DefensePhase::Victory
    );
    let remaining_hostile_mines = {
        let mut q = app.world_mut().query::<&ProximityMine>();
        q.iter(app.world())
            .filter(|m| Faction::Player.is_hostile_to(m.faction))
            .count()
    };
    let remaining_hostile_projectiles = {
        let mut q = app.world_mut().query::<&LaserProjectile>();
        q.iter(app.world())
            .filter(|p| Faction::Player.is_hostile_to(p.faction))
            .count()
    };
    assert_eq!(
        remaining_hostile_mines, 0,
        "Hostile mines must be despawned on Victory transition"
    );
    assert_eq!(
        remaining_hostile_projectiles, 0,
        "Hostile projectiles must be despawned on Victory transition"
    );
}

#[test]
fn duplicate_same_frame_launch_replay_siege_spawns_only_one_stronghold() {
    let mut app = build_headless_sim_app(0xB2F1_0005);

    // Liberate AmberBelt and warp into it (no stronghold initially)
    app.world_mut()
        .resource_mut::<ConquestState>()
        .liberated_sectors
        .push(SectorId::AmberBelt);
    warp_to_sector(&mut app, SectorId::AmberBelt);

    // Send TWO LaunchReplaySiegeMessage in the exact same frame
    app.world_mut().write_message(LaunchReplaySiegeMessage {
        sector: SectorId::AmberBelt,
    });
    app.world_mut().write_message(LaunchReplaySiegeMessage {
        sector: SectorId::AmberBelt,
    });
    step_ticks(&mut app, 2);

    let core_count = {
        let mut q = app.world_mut().query::<&StrongholdCore>();
        q.iter(app.world()).count()
    };
    assert_eq!(
        core_count, 1,
        "Duplicate same-frame LaunchReplaySiegeMessage must spawn exactly one StrongholdCore"
    );
}
