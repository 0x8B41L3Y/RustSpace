//! Headless integration tests for Modular Outpost Factories (`ScrapSmelter`, `MunitionsForge`,
//! `FleetShipyard`) and threat-driven contested-sector Alien Base Raids.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::defense::TurretKind;
use domain::fleet::{FleetAssignment, FleetUnitKind, fleet_unit_stats};
use domain::industry::{
    FactoryKind, ForgeRecipe, ShipyardOutputMode, ShipyardRecipe, StructureKind,
    sector_asteroid_nodes,
};
use domain::sector::SectorId;
use sim::{
    ActiveSector, AmmoStock, FleetUnit, JumpGate, LaserProjectile, OutpostFactory,
    OutpostRaidStartedMessage, PlaceOutpostStructureMessage, Player, PlayerInput, PlayerLoadout,
    PlayerProgression, Position2D, RaiderTarget, RecruitFleetUnitMessage, SIM_FIXED_HZ,
    SectorRaidEntry, SectorRaidState, SetFactoryRecipeMessage, SetShipyardOutputModeMessage,
    SimPlugin,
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
            .expect("active sector must have gate to destination")
            .0
            .0
    };
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = gate_pos;
    }
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .jump_gate_pressed = true;
    step_ticks(app, 2);
    assert_eq!(app.world().resource::<ActiveSector>().current, destination);
}

#[test]
fn test_smelter_and_munitions_forge_convert_ore_into_scrap_and_ammo() {
    let mut app = build_headless_sim_app(0xFAC7_0001);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 400;
        prog.ore = 600;
    }
    // Set rockets just 4 below max capacity so 1 cycle fills rockets, then pauses cleanly!
    let rockets_cap = app.world().resource::<AmmoStock>().rockets_capacity;
    app.world_mut().resource_mut::<AmmoStock>().rockets = rockets_cap.saturating_sub(4);

    let asteroid = sector_asteroid_nodes(SectorId::FrontierBay)[0].position;
    let hub_pos = Vec2::new(asteroid.x + 140.0, asteroid.y);
    let smelter_pos = Vec2::new(hub_pos.x + 150.0, hub_pos.y);
    let forge_pos = Vec2::new(hub_pos.x - 150.0, hub_pos.y + 110.0);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Factory(FactoryKind::ScrapSmelter),
        position: smelter_pos,
    });
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Factory(FactoryKind::MunitionsForge),
        position: forge_pos,
    });
    step_ticks(&mut app, 2);

    // Switch MunitionsForge recipe to HomingRockets
    let forge_id = {
        let mut fq = app.world_mut().query::<&OutpostFactory>();
        fq.iter(app.world())
            .find(|f| f.kind == FactoryKind::MunitionsForge)
            .expect("MunitionsForge must exist")
            .structure_id
    };
    app.world_mut().write_message(SetFactoryRecipeMessage {
        structure_id: forge_id,
        forge_recipe: Some(ForgeRecipe::HomingRockets),
        shipyard_recipe: None,
    });
    step_ticks(&mut app, 2);

    let credits_after_build = app.world().resource::<PlayerProgression>().credits;
    let scrap_after_build = app.world().resource::<PlayerProgression>().scrap;

    // Step 660 ticks (11.0s) -> completes 1 ScrapSmelter (8s) + 1 MunitionsForge (10s) cycle
    step_ticks(&mut app, 660);

    {
        let prog = app.world().resource::<PlayerProgression>();
        assert!(
            prog.credits >= credits_after_build + 1_800,
            "ScrapSmelter must award +1,800 Credits"
        );
        assert!(
            prog.scrap >= scrap_after_build + 12,
            "ScrapSmelter must award +12 Scrap"
        );
    }
    assert_eq!(
        app.world().resource::<AmmoStock>().rockets,
        rockets_cap,
        "MunitionsForge must fill rockets to capacity"
    );

    // Now confirm MunitionsForge pauses without advancing cycle_progress while rockets are full
    step_ticks(&mut app, 120);
    {
        let mut fq = app.world_mut().query::<&OutpostFactory>();
        let forge = fq
            .iter(app.world())
            .find(|f| f.kind == FactoryKind::MunitionsForge)
            .unwrap();
        assert!(
            forge.cycle_progress < 0.01,
            "MunitionsForge must stay paused while target ammo is full (got {})",
            forge.cycle_progress
        );
    }
}

#[test]
fn test_fleet_shipyard_constructs_fleet_unit_up_to_command_cap() {
    let mut app = build_headless_sim_app(0xFAC7_0002);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 400;
        prog.ore = 500;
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
        fq.single(app.world())
            .expect("FleetShipyard must exist")
            .structure_id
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

    // Pre-fill all but 1 CMD slot on DartMk1 so the shipyard builds 1 VanguardInterceptor to hit max CMD
    let max_cmd = app.world().resource::<PlayerLoadout>().command_capacity();
    let vanguard_cmd = fleet_unit_stats(FleetUnitKind::VanguardInterceptor).command_cost;
    let pre_count = (max_cmd / vanguard_cmd).saturating_sub(1);
    for _ in 0..pre_count {
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
    }
    step_ticks(&mut app, 2);

    // Step 1_140 fixed ticks (19.0s) -> completes 18.0s VanguardInterceptor cycle into hub Garrison
    step_ticks(&mut app, 1_140);

    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let units: Vec<&FleetUnit> = fq.iter(app.world()).collect();
        assert_eq!(
            units.len(),
            (pre_count + 1) as usize,
            "FleetShipyard must construct 1 VanguardInterceptor into the hub garrison"
        );
        assert!(
            units
                .iter()
                .any(|u| matches!(u.assignment, FleetAssignment::Garrison { .. })),
            "Shipyard-built unit must be assigned to Garrison"
        );
    }

    // Step another 180 ticks -> shipyard continues building into Garrison beyond flagship Command Capacity
    step_ticks(&mut app, 180);
    {
        let mut fq = app.world_mut().query::<&OutpostFactory>();
        let shipyard = fq.single(app.world()).unwrap();
        assert!(
            shipyard.cycle_progress > 0.05,
            "FleetShipyard must continue constructing garrison ships when Ore is available (got {})",
            shipyard.cycle_progress
        );
    }
}

#[test]
fn test_contested_sector_raid_spawns_and_turrets_engage_raiders() {
    let mut app = build_headless_sim_app(0xFAC7_0003);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 400;
    }

    // Warp to AmberBelt (contested sector) and build a MiningHub + FlakBattery
    warp_to_sector(&mut app, SectorId::AmberBelt);
    let asteroid = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
    let hub_pos = Vec2::new(asteroid.x + 150.0, asteroid.y);
    let turret_pos = Vec2::new(hub_pos.x - 160.0, hub_pos.y + 80.0);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Turret(TurretKind::FlakBattery),
        position: turret_pos,
    });
    step_ticks(&mut app, 2);

    // Push AmberBelt raid threat to 99.9 so the next tick triggers a base raid
    app.world_mut()
        .resource_mut::<SectorRaidState>()
        .sectors
        .insert(
            SectorId::AmberBelt,
            SectorRaidEntry {
                threat: 99.9,
                raid_count: 0,
            },
        );

    let mut raid_started = false;
    let mut turret_fired = false;

    for _ in 0..360 {
        app.update();
        if !raid_started {
            let events = app
                .world()
                .resource::<Messages<OutpostRaidStartedMessage>>();
            let mut cursor = events.get_cursor();
            if cursor
                .read(events)
                .any(|m| m.sector == SectorId::AmberBelt && m.raider_count > 0)
            {
                raid_started = true;
                // Move one raider within FlakBattery range (380px) to verify immediate turret engagement
                let mut rq = app
                    .world_mut()
                    .query_filtered::<&mut Position2D, With<RaiderTarget>>();
                if let Some(mut rpos) = rq.iter_mut(app.world_mut()).next() {
                    rpos.0 = turret_pos + Vec2::new(220.0, 0.0);
                }
            }
        }
        if raid_started && !turret_fired {
            let mut pq = app.world_mut().query::<&LaserProjectile>();
            if pq
                .iter(app.world())
                .any(|p| p.faction == domain::models::Faction::Player)
            {
                turret_fired = true;
                break;
            }
        }
    }

    assert!(
        raid_started,
        "OutpostRaidStartedMessage must fire in AmberBelt"
    );
    assert!(
        turret_fired,
        "Open-sector FlakBattery must engage incoming base raiders"
    );
}
