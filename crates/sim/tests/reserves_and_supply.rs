//! Headless integration tests for Docked Empire Reserves, Global Supply Cap,
//! Shipyard Pause / Output Routing, and Deploy / Recall workflows.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::fleet::{
    EmpireReservePool, FleetAssignment, FleetUnitKind, calculate_global_supply_cap,
};
use domain::industry::{
    FactoryKind, ShipyardOutputMode, ShipyardRecipe, StructureKind, sector_asteroid_nodes,
};
use domain::save::{decode_and_validate_save, encode_save};
use domain::sector::SectorId;
use sim::{
    Alien, DeployFromReserveMessage, EmpireReserveState, FleetUnit, LoadSaveDataMessage, MiningHub,
    OutpostFactory, PlaceOutpostStructureMessage, PlayerProgression, RecallToReserveMessage,
    ResetProgressMessage, SIM_FIXED_HZ, SetFactoryPausedMessage, SetFactoryRecipeMessage,
    SetGlobalShipyardPauseMessage, SetShipyardOutputModeMessage, SimPlugin,
    extract_save_data_from_world,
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

#[test]
fn test_shipyard_routes_to_reserve_and_respects_pause_and_supply_cap() {
    let mut app = build_headless_sim_app(0x2E5E_0001);

    // Clear initial FrontierBay aliens so wandering NPCs cannot destroy the undefended shipyard mid-test
    let alien_entities: Vec<Entity> = {
        let mut aq = app.world_mut().query_filtered::<Entity, With<Alien>>();
        aq.iter(app.world()).collect()
    };
    for e in alien_entities {
        app.world_mut().despawn(e);
    }

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 400;
        prog.ore = 1_000;
    }

    let asteroid = sector_asteroid_nodes(SectorId::FrontierBay)[0].position;
    let hub_pos = Vec2::new(asteroid.x + 140.0, asteroid.y);
    let shipyard_pos = Vec2::new(hub_pos.x + 160.0, hub_pos.y);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Factory(FactoryKind::FleetShipyard),
        position: shipyard_pos,
    });
    step_ticks(&mut app, 2);

    let shipyard_id = {
        let mut fq = app.world_mut().query::<&OutpostFactory>();
        let f = fq.single(app.world()).expect("FleetShipyard must exist");
        assert_eq!(f.output_mode, ShipyardOutputMode::Reserve);
        assert!(!f.paused);
        f.structure_id
    };

    // 1. Step 1_140 ticks (19.0s > 18.0s cycle) -> 1 Vanguard enters EmpireReserveState.pool, 0 on map
    step_ticks(&mut app, 1_140);
    {
        let reserve = app.world().resource::<EmpireReserveState>();
        assert_eq!(
            reserve.pool.vanguards, 1,
            "Default Reserve mode must dock newly built Vanguard into EmpireReserveState"
        );
        let mut fq = app.world_mut().query::<&FleetUnit>();
        assert_eq!(
            fq.iter(app.world()).count(),
            0,
            "Reserve-routed ship must not spawn onto the map"
        );
    }

    // 2. Pause individual factory -> progress freezes and Ore is not spent by the shipyard
    let progress_before_pause = {
        let mut fq = app.world_mut().query::<&OutpostFactory>();
        fq.single(app.world()).unwrap().cycle_progress
    };
    app.world_mut().write_message(SetFactoryPausedMessage {
        structure_id: shipyard_id,
        paused: true,
    });
    step_ticks(&mut app, 1);
    let ore_at_pause = app.world().resource::<PlayerProgression>().ore;
    let vanguards_at_pause = app.world().resource::<EmpireReserveState>().pool.vanguards;
    step_ticks(&mut app, 1_200);
    {
        let mut fq = app.world_mut().query::<&OutpostFactory>();
        let f = fq.single(app.world()).unwrap();
        assert!(f.paused);
        assert!(
            (f.cycle_progress - progress_before_pause).abs() < 0.05,
            "Paused shipyard must preserve cycle_progress"
        );
        assert_eq!(
            app.world().resource::<EmpireReserveState>().pool.vanguards,
            vanguards_at_pause
        );
        assert!(
            app.world().resource::<PlayerProgression>().ore >= ore_at_pause,
            "Paused shipyard must not spend Ore"
        );
    }

    // 3. Resume individual factory but engage Global Shipyard Pause -> still frozen
    app.world_mut().write_message(SetFactoryPausedMessage {
        structure_id: shipyard_id,
        paused: false,
    });
    app.world_mut()
        .write_message(SetGlobalShipyardPauseMessage { paused: true });
    step_ticks(&mut app, 600);
    assert_eq!(
        app.world().resource::<EmpireReserveState>().pool.vanguards,
        vanguards_at_pause,
        "Global shipyard pause must halt production"
    );

    // 4. Fill reserve to global_supply_cap (1 hub -> 30 + 25 = 55) and resume -> pauses at cap without wasting Ore
    let supply_cap = calculate_global_supply_cap(1, 0);
    {
        let mut reserve = app.world_mut().resource_mut::<EmpireReserveState>();
        reserve.pool.vanguards = supply_cap as u32;
    }
    app.world_mut()
        .write_message(SetGlobalShipyardPauseMessage { paused: false });
    step_ticks(&mut app, 2);
    let ore_at_cap = app.world().resource::<PlayerProgression>().ore;
    step_ticks(&mut app, 1_200);
    {
        let reserve = app.world().resource::<EmpireReserveState>();
        assert_eq!(
            reserve.pool.total(),
            supply_cap,
            "Shipyard must not exceed global_supply_cap"
        );
        assert!(
            app.world().resource::<PlayerProgression>().ore >= ore_at_cap,
            "Shipyard at global supply cap must not waste Ore"
        );
    }
}

#[test]
fn test_deploy_from_reserve_and_recall_to_reserve() {
    let mut app = build_headless_sim_app(0x2E5E_0002);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 100_000;
        prog.scrap = 200;
    }
    {
        let mut reserve = app.world_mut().resource_mut::<EmpireReserveState>();
        reserve.pool = EmpireReservePool {
            vanguards: 10,
            aegis_drones: 0,
            frigates: 4,
        };
    }

    let asteroid = sector_asteroid_nodes(SectorId::FrontierBay)[0].position;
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

    // Deploy 5 Vanguards + 2 Frigates to hub garrison
    app.world_mut().write_message(DeployFromReserveMessage {
        sector: SectorId::FrontierBay,
        hub_id,
        vanguards: 5,
        aegis_drones: 0,
        frigates: 2,
    });
    step_ticks(&mut app, 2);

    {
        let reserve = app.world().resource::<EmpireReserveState>();
        assert_eq!(reserve.pool.vanguards, 5);
        assert_eq!(reserve.pool.frigates, 2);

        let mut fq = app.world_mut().query::<&FleetUnit>();
        let spawned: Vec<&FleetUnit> = fq.iter(app.world()).collect();
        assert_eq!(spawned.len(), 7);
        assert!(spawned.iter().all(|u| {
            u.assignment
                == FleetAssignment::Garrison {
                    sector: SectorId::FrontierBay,
                    hub_id,
                }
        }));
        assert_eq!(
            spawned
                .iter()
                .filter(|u| u.kind == FleetUnitKind::VanguardInterceptor)
                .count(),
            5
        );
        assert_eq!(
            spawned
                .iter()
                .filter(|u| u.kind == FleetUnitKind::SiegeFrigate)
                .count(),
            2
        );
    }

    // Recall all garrison units at this hub back to EmpireReserveState.pool
    app.world_mut().write_message(RecallToReserveMessage {
        sector: SectorId::FrontierBay,
        hub_id: Some(hub_id),
        unit_ids: None,
        recall_all_garrison: true,
    });
    step_ticks(&mut app, 2);

    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        assert_eq!(
            fq.iter(app.world()).count(),
            0,
            "All recalled garrison units must despawn from map"
        );
        let reserve = app.world().resource::<EmpireReserveState>();
        assert_eq!(reserve.pool.vanguards, 10);
        assert_eq!(reserve.pool.frigates, 4);
    }
}

#[test]
fn test_reserve_and_shipyard_controls_persist_across_save_load() {
    let mut app = build_headless_sim_app(0x2E5E_0003);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 400;
        prog.ore = 600;
    }
    {
        let mut reserve = app.world_mut().resource_mut::<EmpireReserveState>();
        reserve.pool = EmpireReservePool {
            vanguards: 12,
            aegis_drones: 5,
            frigates: 3,
        };
    }

    let asteroid = sector_asteroid_nodes(SectorId::FrontierBay)[0].position;
    let hub_pos = Vec2::new(asteroid.x + 140.0, asteroid.y);
    let shipyard_pos = Vec2::new(hub_pos.x + 160.0, hub_pos.y);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);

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
        shipyard_recipe: Some(ShipyardRecipe::SiegeFrigate),
    });
    app.world_mut().write_message(SetFactoryPausedMessage {
        structure_id: shipyard_id,
        paused: true,
    });
    app.world_mut().write_message(SetShipyardOutputModeMessage {
        structure_id: shipyard_id,
        output_mode: ShipyardOutputMode::LocalGarrison,
    });
    app.world_mut()
        .write_message(SetGlobalShipyardPauseMessage { paused: true });
    step_ticks(&mut app, 2);

    // Save -> encode -> decode -> reset -> load
    let saved = extract_save_data_from_world(app.world_mut()).expect("extract must succeed");
    let encoded = encode_save(&saved, 1_733_700_000).expect("encode must succeed");
    let decoded = decode_and_validate_save(&encoded).expect("decode must succeed");

    app.world_mut().write_message(ResetProgressMessage);
    step_ticks(&mut app, 2);

    {
        let reserve = app.world().resource::<EmpireReserveState>();
        assert!(reserve.pool.is_empty());
        assert!(!reserve.shipyards_globally_paused);
    }

    app.world_mut()
        .write_message(LoadSaveDataMessage { data: decoded });
    step_ticks(&mut app, 3);

    {
        let reserve = app.world().resource::<EmpireReserveState>();
        assert_eq!(
            reserve.pool,
            EmpireReservePool {
                vanguards: 12,
                aegis_drones: 5,
                frigates: 3,
            }
        );
        assert!(reserve.shipyards_globally_paused);

        let mut fq = app.world_mut().query::<&OutpostFactory>();
        let shipyard = fq
            .single(app.world())
            .expect("FleetShipyard must be restored");
        assert_eq!(shipyard.shipyard_recipe, ShipyardRecipe::SiegeFrigate);
        assert!(shipyard.paused);
        assert_eq!(shipyard.output_mode, ShipyardOutputMode::LocalGarrison);
    }
}
