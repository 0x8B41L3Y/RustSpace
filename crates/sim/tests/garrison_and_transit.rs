//! Headless integration tests for Task 21: Outpost Garrison Armies, Uncapped Shipyards,
//! Cross-Sector Troop Transit, and High-Scale 150+ Fleet Unit Battles.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::config::{alien_hit_radius, alien_stats};
use domain::fleet::{FleetAssignment, FleetUnitKind, fleet_unit_stats};
use domain::industry::{
    FactoryKind, ShipyardOutputMode, ShipyardRecipe, StructureKind, sector_asteroid_nodes,
};
use domain::models::{AlienBehavior, AlienType, Faction};
use domain::sector::SectorId;
use sim::{
    ActiveSector, Alien, AlienWander, AssignFleetToGarrisonMessage, Combatant,
    DispatchCrossSectorTransitMessage, FireCooldown, FleetCommandState, FleetOrder,
    FleetTransitRegistry, FleetUnit, Health, JumpGate, MiningHub, NextAlienId, OutpostFactory,
    PlaceOutpostStructureMessage, Player, PlayerInput, PlayerLoadout, PlayerProgression,
    Position2D, RecruitFleetUnitMessage, SIM_FIXED_HZ, SectorRegistry, SetFactoryRecipeMessage,
    SetShipyardOutputModeMessage, Shield, SimPlugin, StatusEffects, TransitSquadArrivedMessage,
};

fn build_headless_sim_app(shuffle_seed: u64) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(SimPlugin)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / SIM_FIXED_HZ,
        )));

    app.edit_schedule(FixedUpdate, |schedule| {
        schedule.set_executor(SingleThreadedExecutor::new());
        schedule.set_build_settings(ScheduleBuildSettings {
            ambiguity_detection: LogLevel::Error,
            shuffle_seed: Some(shuffle_seed),
            ..default()
        });
    });

    app.update();
    app
}

fn step_ticks(app: &mut App, ticks: usize) {
    for _ in 0..ticks {
        app.update();
    }
}

fn warp_to_sector(app: &mut App, destination: SectorId) {
    let gate_pos = {
        let mut q = app.world_mut().query::<(&Position2D, &JumpGate)>();
        q.iter(app.world())
            .find(|(_, g)| g.destination == destination)
            .expect("Active sector must have a JumpGate to destination")
            .0
            .0
    };
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = gate_pos;
    }
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .jump_gate_pressed = true;
    step_ticks(app, 2);
    assert_eq!(app.world().resource::<ActiveSector>().current, destination);
}

#[test]
fn test_shipyard_builds_uncapped_garrison_beyond_flagship_capacity() {
    let mut app = build_headless_sim_app(0x6A22_0001);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 500;
        prog.ore = 600;
    }

    // Fill DartMk1 Flagship Wing to 4/4 CMD
    let max_cmd = app.world().resource::<PlayerLoadout>().command_capacity();
    assert_eq!(max_cmd, 4);
    for _ in 0..4 {
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
    }
    step_ticks(&mut app, 2);

    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let wing_count = fq
            .iter(app.world())
            .filter(|u| u.assignment == FleetAssignment::FlagshipWing)
            .count();
        assert_eq!(wing_count, 4, "DartMk1 Flagship Wing must be full (4/4)");
    }

    // Build MiningHub + FleetShipyard
    let asteroid = sector_asteroid_nodes(SectorId::FrontierBay)[0].position;
    let hub_pos = Vec2::new(asteroid.x + 140.0, asteroid.y);
    let shipyard_pos = Vec2::new(hub_pos.x + 160.0, hub_pos.y);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);

    let hub_id = {
        let mut hq = app.world_mut().query::<&MiningHub>();
        hq.single(app.world()).unwrap().structure_id
    };

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Factory(FactoryKind::FleetShipyard),
        position: shipyard_pos,
    });
    step_ticks(&mut app, 2);

    let shipyard_id = {
        let mut fq = app.world_mut().query::<&OutpostFactory>();
        fq.single(app.world()).unwrap().structure_id
    };
    app.world_mut().write_message(SetFactoryRecipeMessage {
        structure_id: shipyard_id,
        forge_recipe: None,
        shipyard_recipe: Some(ShipyardRecipe::VanguardInterceptor),
    });
    app.world_mut().write_message(SetShipyardOutputModeMessage {
        structure_id: shipyard_id,
        output_mode: ShipyardOutputMode::LocalGarrison,
    });

    // Step 1_140 ticks (19.0s > 18.0s cycle) -> shipyard builds a Garrison ship despite full Flagship Wing!
    step_ticks(&mut app, 1_140);

    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let garrison_units: Vec<&FleetUnit> = fq
            .iter(app.world())
            .filter(|u| {
                u.assignment
                    == FleetAssignment::Garrison {
                        sector: SectorId::FrontierBay,
                        hub_id,
                    }
            })
            .collect();
        assert!(
            !garrison_units.is_empty(),
            "FleetShipyard must build garrison ships even when Flagship Wing is at 4/4 CMD"
        );
    }
}

#[test]
fn test_garrison_persists_in_sector_while_flagship_wing_warps() {
    let mut app = build_headless_sim_app(0x6A22_0002);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 300_000;
        prog.scrap = 600;
        prog.ore = 400;
    }

    // Warp to AmberBelt and place a MiningHub
    warp_to_sector(&mut app, SectorId::AmberBelt);

    let asteroid = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
    let hub_pos = Vec2::new(asteroid.x + 140.0, asteroid.y);
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);

    let hub_id = {
        let mut hq = app.world_mut().query::<&MiningHub>();
        hq.single(app.world()).unwrap().structure_id
    };

    // Recruit 3 Vanguards and assign them to AmberBelt's hub garrison (frees flagship CMD!)
    for _ in 0..3 {
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
    }
    step_ticks(&mut app, 2);

    let first_three_ids: Vec<u64> = {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        fq.iter(app.world()).map(|u| u.id).collect()
    };
    assert_eq!(first_three_ids.len(), 3);

    app.world_mut().write_message(AssignFleetToGarrisonMessage {
        unit_ids: first_three_ids,
        hub_id,
    });
    step_ticks(&mut app, 2);

    // Recruit 2 more Vanguards to remain in FlagshipWing
    for _ in 0..2 {
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
    }
    step_ticks(&mut app, 2);

    // Warp back to FrontierBay
    warp_to_sector(&mut app, SectorId::FrontierBay);

    // Only the 2 FlagshipWing units should have warped; 3 garrison units must be persisted in SectorRegistry
    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let live_units: Vec<&FleetUnit> = fq.iter(app.world()).collect();
        assert_eq!(
            live_units.len(),
            2,
            "Only the 2 FlagshipWing units should warp to FrontierBay"
        );
        assert!(
            live_units
                .iter()
                .all(|u| u.assignment == FleetAssignment::FlagshipWing)
        );
    }
    {
        let reg = app.world().resource::<SectorRegistry>();
        let amber_garrison = &reg
            .sectors
            .get(&SectorId::AmberBelt)
            .expect("AmberBelt must be persisted")
            .garrison_units;
        assert_eq!(
            amber_garrison.len(),
            3,
            "All 3 garrison units must be persisted in AmberBelt's SectorRegistry entry"
        );
    }

    // Warp back to AmberBelt -> all 3 garrison units must be restored alongside the 2 wing units
    warp_to_sector(&mut app, SectorId::AmberBelt);

    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let wing_count = fq
            .iter(app.world())
            .filter(|u| u.assignment == FleetAssignment::FlagshipWing)
            .count();
        let garrison_count = fq
            .iter(app.world())
            .filter(|u| {
                u.assignment
                    == FleetAssignment::Garrison {
                        sector: SectorId::AmberBelt,
                        hub_id,
                    }
            })
            .count();
        assert_eq!(wing_count, 2);
        assert_eq!(
            garrison_count, 3,
            "All 3 garrison units must be restored upon returning to AmberBelt"
        );
    }
}

#[test]
fn test_cross_sector_transit_dispatches_and_arrives_at_destination_hub() {
    let mut app = build_headless_sim_app(0x6A22_0003);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 300_000;
        prog.scrap = 600;
    }

    // Build a MiningHub in FrontierBay and assign 4 Vanguards to its garrison
    let asteroid = sector_asteroid_nodes(SectorId::FrontierBay)[0].position;
    let fb_hub_pos = Vec2::new(asteroid.x + 140.0, asteroid.y);
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: fb_hub_pos,
    });
    step_ticks(&mut app, 2);

    let fb_hub_id = {
        let mut hq = app.world_mut().query::<&MiningHub>();
        hq.single(app.world()).unwrap().structure_id
    };

    for _ in 0..4 {
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
    }
    step_ticks(&mut app, 2);

    let unit_ids: Vec<u64> = {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        fq.iter(app.world()).map(|u| u.id).collect()
    };
    app.world_mut().write_message(AssignFleetToGarrisonMessage {
        unit_ids,
        hub_id: fb_hub_id,
    });
    step_ticks(&mut app, 2);

    // Seed destination hub #99 in AmberBelt and dispatch all 4 garrison units to it
    app.world_mut()
        .resource_mut::<SectorRegistry>()
        .sectors
        .insert(
            SectorId::AmberBelt,
            sim::PersistentSectorData {
                structures: vec![domain::industry::SavedSectorStructure {
                    structure_id: 99,
                    kind: StructureKind::MiningHub,
                    position: domain::models::Position::new(2_160.0, 2_860.0),
                    hp: 14_000.0,
                    shield: 8_000.0,
                    tier: 1,
                    parent_hub_id: 0,
                    forge_recipe: domain::industry::ForgeRecipe::default(),
                    shipyard_recipe: domain::industry::ShipyardRecipe::default(),
                    paused: false,
                    output_mode: domain::industry::ShipyardOutputMode::default(),
                    cycle_progress: 0.0,
                    ore_remainder: 0.0,
                }],
                last_sim_elapsed_secs: 0.0,
                ..Default::default()
            },
        );
    app.world_mut()
        .write_message(DispatchCrossSectorTransitMessage {
            from_sector: SectorId::FrontierBay,
            from_hub_id: Some(fb_hub_id),
            to_sector: SectorId::AmberBelt,
            to_hub_id: 99,
            vanguards: 4,
            aegis_drones: 0,
            frigates: 0,
        });
    step_ticks(&mut app, 2);

    // Verify they left FrontierBay and entered FleetTransitRegistry (8.0s adjacent trip)
    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        assert_eq!(fq.iter(app.world()).count(), 0);
    }
    {
        let transit = app.world().resource::<FleetTransitRegistry>();
        assert_eq!(transit.squads.len(), 1);
        assert_eq!(transit.squads[0].units.len(), 4);
        assert_eq!(transit.squads[0].total_secs, 8.0);
    }

    // Step 510 ticks (8.5s > 8.0s) and watch for TransitSquadArrivedMessage
    let mut arrived_events: Vec<TransitSquadArrivedMessage> = Vec::new();
    let mut cursor = app
        .world()
        .resource::<Messages<TransitSquadArrivedMessage>>()
        .get_cursor();
    for _ in 0..510 {
        app.update();
        let msgs = app
            .world()
            .resource::<Messages<TransitSquadArrivedMessage>>();
        arrived_events.extend(cursor.read(msgs).copied());
    }

    assert_eq!(arrived_events.len(), 1);
    assert_eq!(arrived_events[0].to_sector, SectorId::AmberBelt);
    assert_eq!(arrived_events[0].hub_id, Some(99));
    assert_eq!(arrived_events[0].unit_count, 4);

    assert!(
        app.world()
            .resource::<FleetTransitRegistry>()
            .squads
            .is_empty()
    );
    let amber_garrison = &app
        .world()
        .resource::<SectorRegistry>()
        .sectors
        .get(&SectorId::AmberBelt)
        .expect("AmberBelt entry must exist")
        .garrison_units;
    assert_eq!(amber_garrison.len(), 4);
    assert!(amber_garrison.iter().all(|u| u.hub_id == 99));
}

#[test]
fn test_high_scale_150_fleet_units_runs_cleanly() {
    let mut app = build_headless_sim_app(0x6A22_0004);

    // Spawn 150 mixed fleet units + 40 enemies directly into the active sector
    let kinds = [
        FleetUnitKind::VanguardInterceptor,
        FleetUnitKind::AegisSupportDrone,
        FleetUnitKind::SiegeFrigate,
    ];
    for i in 0..150usize {
        let kind = kinds[i % kinds.len()];
        let stats = fleet_unit_stats(kind);
        let id = app
            .world_mut()
            .resource_mut::<FleetCommandState>()
            .allocate_unit_id();
        let x = 2_400.0 + ((i % 15) as f32) * 45.0;
        let y = 1_800.0 + ((i / 15) as f32) * 45.0;
        let pos = Vec2::new(x, y);
        app.world_mut().spawn((
            FleetUnit {
                id,
                kind,
                heading: 0.0,
                order: FleetOrder::AttackMove(Vec2::new(3_400.0, 2_100.0)),
                slot_index: i,
                assignment: FleetAssignment::Garrison {
                    sector: SectorId::FrontierBay,
                    hub_id: 1,
                },
                sweep_patrol_index: 0,
            },
            Combatant {
                faction: Faction::Player,
                hit_radius: stats.hit_radius,
                is_targetable: true,
            },
            Position2D(pos),
            Transform::from_xyz(pos.x, pos.y, 7.0),
            Health {
                current: stats.hp,
                max: stats.hp,
            },
            Shield {
                current: stats.shield,
                max: stats.shield,
            },
            FireCooldown(0.0),
        ));
    }

    for i in 0..40usize {
        let alien_type = if i % 4 == 0 {
            AlienType::Skirmisher
        } else {
            AlienType::Swarmer
        };
        let stats = alien_stats(alien_type);
        let id = app.world_mut().resource_mut::<NextAlienId>().allocate();
        let pos = Vec2::new(
            3_300.0 + ((i % 8) as f32) * 55.0,
            1_950.0 + ((i / 8) as f32) * 55.0,
        );
        app.world_mut().spawn((
            Alien {
                id,
                alien_type,
                behavior: AlienBehavior::Wandering,
                orbit_direction: 1.0,
                heading: 0.0,
            },
            Combatant {
                faction: Faction::Enemy,
                hit_radius: alien_hit_radius(alien_type),
                is_targetable: true,
            },
            Position2D(pos),
            Transform::from_xyz(pos.x, pos.y, 5.0),
            Health {
                current: stats.hp,
                max: stats.hp,
            },
            Shield {
                current: stats.shield,
                max: stats.shield,
            },
            FireCooldown(0.2),
            StatusEffects::default(),
            AlienWander {
                heading: 0.0,
                retarget_timer: 2.0,
            },
        ));
    }

    // Step 60 fixed ticks (1.0s of 190-ship battle) -> zero panics, bounded execution
    step_ticks(&mut app, 60);

    let mut fq = app.world_mut().query::<&FleetUnit>();
    assert!(
        fq.iter(app.world()).count() > 100,
        "High-scale fleet battle should run cleanly without panics"
    );
}
