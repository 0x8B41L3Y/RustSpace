//! Headless integration tests for persistent `SectorRegistry`, Asteroid Resource Nodes,
//! open-sector Mining Hubs & Defense Turrets across Jump Gate warps and Save/Load.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::defense::TurretKind;
use domain::industry::{StructureKind, sector_asteroid_nodes};
use domain::save::{decode_and_validate_save, encode_save};
use domain::sector::SectorId;
use sim::{
    ActiveSector, AsteroidNode, CombatDamageTimer, DefenseTurret, Health, JumpGate,
    LoadSaveDataMessage, MiningHub, PlaceOutpostStructureMessage, Player, PlayerInput,
    PlayerProgression, Position2D, ResetProgressMessage, SIM_FIXED_HZ, Shield, SimPlugin,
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
fn test_mining_hub_and_turret_persist_across_jump_gate_warps() {
    let mut app = build_headless_sim_app(0x0079_0001);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 100_000;
        prog.scrap = 200;
    }

    // Warp FrontierBay -> AmberBelt
    warp_to_sector(&mut app, SectorId::AmberBelt);

    // Verify AmberBelt asteroid nodes spawned
    {
        let mut aq = app.world_mut().query::<&AsteroidNode>();
        assert_eq!(aq.iter(app.world()).count(), 10);
    }

    // Place a MiningHub near an AmberBelt asteroid and a FlakBattery within its perimeter
    let asteroid_pos = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
    let hub_pos = Vec2::new(asteroid_pos.x + 150.0, asteroid_pos.y);
    let turret_pos = Vec2::new(hub_pos.x + 160.0, hub_pos.y + 40.0);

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

    // Damage both slightly to verify exact HP & Shield preservation across warp
    let expected_hub_hp = 11_250.0;
    let expected_hub_shield = 4_800.0;
    let expected_turret_hp = 3_900.0;
    let expected_turret_shield = 1_600.0;
    {
        let mut hq = app
            .world_mut()
            .query_filtered::<(&mut Health, &mut Shield, &mut CombatDamageTimer), With<MiningHub>>(
            );
        let (mut hp, mut sh, mut timer) = hq
            .single_mut(app.world_mut())
            .expect("MiningHub must exist");
        hp.current = expected_hub_hp;
        sh.current = expected_hub_shield;
        timer.secs_since_damage = 0.0;
    }
    {
        let mut tq = app
            .world_mut()
            .query_filtered::<(&mut Health, &mut Shield, &mut CombatDamageTimer), With<DefenseTurret>>();
        let (mut hp, mut sh, mut timer) = tq
            .single_mut(app.world_mut())
            .expect("FlakBattery must exist");
        hp.current = expected_turret_hp;
        sh.current = expected_turret_shield;
        timer.secs_since_damage = 0.0;
    }

    // Warp AmberBelt -> FrontierBay
    warp_to_sector(&mut app, SectorId::FrontierBay);

    // Verify AmberBelt structures are despawned from live world
    {
        let mut hq = app.world_mut().query::<&MiningHub>();
        assert_eq!(hq.iter(app.world()).count(), 0);
        let mut tq = app.world_mut().query::<&DefenseTurret>();
        assert_eq!(tq.iter(app.world()).count(), 0);
    }

    // Warp FrontierBay -> AmberBelt
    warp_to_sector(&mut app, SectorId::AmberBelt);

    // Assert both MiningHub and FlakBattery are restored at exact coordinates with preserved HP/shield
    {
        let mut hq = app
            .world_mut()
            .query::<(&MiningHub, &Position2D, &Health, &Shield)>();
        let (_, pos, hp, sh) = hq
            .single(app.world())
            .expect("MiningHub must be restored in AmberBelt");
        assert!(pos.0.distance(hub_pos) < 0.01);
        assert!((hp.current - expected_hub_hp).abs() < 0.01);
        assert!(
            sh.current >= expected_hub_shield - 0.01 && sh.current <= expected_hub_shield + 40.0
        );
    }
    {
        let mut tq = app
            .world_mut()
            .query::<(&DefenseTurret, &Position2D, &Health, &Shield)>();
        let (turret, pos, hp, sh) = tq
            .single(app.world())
            .expect("FlakBattery must be restored in AmberBelt");
        assert_eq!(turret.kind, TurretKind::FlakBattery);
        assert!(turret.structure_id > 0);
        assert!(pos.0.distance(turret_pos) < 0.01);
        assert!((hp.current - expected_turret_hp).abs() < 0.01);
        assert!(
            sh.current >= expected_turret_shield - 0.01
                && sh.current <= expected_turret_shield + 40.0
        );
    }
}

#[test]
fn test_outpost_placement_rejects_invalid_locations() {
    let mut app = build_headless_sim_app(0x0079_0002);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 50_000;
        prog.scrap = 100;
    }

    // 1. Place MiningHub far from any FrontierBay asteroid -> must be rejected
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: Vec2::new(1_000.0, 1_000.0),
    });
    // 2. Place Turret with no nearby MiningHub -> must be rejected
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Turret(TurretKind::RailgunPylon),
        position: Vec2::new(2_800.0, 2_100.0),
    });
    step_ticks(&mut app, 3);

    // Neither structure was spawned and Credits/Scrap were untouched
    {
        let mut hq = app.world_mut().query::<&MiningHub>();
        assert_eq!(hq.iter(app.world()).count(), 0);
        let mut tq = app.world_mut().query::<&DefenseTurret>();
        assert_eq!(tq.iter(app.world()).count(), 0);
    }
    let prog = app.world().resource::<PlayerProgression>();
    assert_eq!(prog.credits, 50_000);
    assert_eq!(prog.scrap, 100);
}

#[test]
fn test_outpost_survives_full_save_load_roundtrip() {
    let mut app = build_headless_sim_app(0x0079_0003);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 100_000;
        prog.scrap = 200;
        prog.ore = 777;
    }

    let asteroid_pos = sector_asteroid_nodes(SectorId::FrontierBay)[0].position;
    let hub_pos = Vec2::new(asteroid_pos.x + 140.0, asteroid_pos.y);
    let turret_pos = Vec2::new(hub_pos.x + 150.0, hub_pos.y - 60.0);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Turret(TurretKind::CryoBeacon),
        position: turret_pos,
    });
    step_ticks(&mut app, 2);

    // Save -> encode -> decode
    let snapshot = extract_save_data_from_world(app.world_mut()).expect("player must exist");
    let encoded = encode_save(&snapshot, 1_733_600_123).expect("encode must succeed");
    let decoded = decode_and_validate_save(&encoded).expect("decode must succeed");
    assert_eq!(decoded.ore, 777);
    assert_eq!(decoded.sector_outposts.len(), 1);
    assert_eq!(decoded.sector_outposts[0].structures.len(), 2);

    // Reset progress and confirm structures are gone
    app.world_mut().write_message(ResetProgressMessage);
    step_ticks(&mut app, 2);
    {
        let mut hq = app.world_mut().query::<&MiningHub>();
        assert_eq!(hq.iter(app.world()).count(), 0);
        let mut tq = app.world_mut().query::<&DefenseTurret>();
        assert_eq!(tq.iter(app.world()).count(), 0);
    }

    // Load save and assert both structures & Ore are cleanly restored
    app.world_mut()
        .write_message(LoadSaveDataMessage { data: decoded });
    step_ticks(&mut app, 2);

    assert_eq!(app.world().resource::<PlayerProgression>().ore, 777);
    {
        let mut hq = app.world_mut().query::<(&MiningHub, &Position2D)>();
        let (_, pos) = hq.single(app.world()).expect("MiningHub must be restored");
        assert!(pos.0.distance(hub_pos) < 0.01);
    }
    {
        let mut tq = app.world_mut().query::<(&DefenseTurret, &Position2D)>();
        let (turret, pos) = tq.single(app.world()).expect("CryoBeacon must be restored");
        assert_eq!(turret.kind, TurretKind::CryoBeacon);
        assert!(pos.0.distance(turret_pos) < 0.01);
    }
}
