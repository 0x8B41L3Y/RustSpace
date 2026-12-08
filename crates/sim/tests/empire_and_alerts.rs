//! Headless integration tests for Task 22: Empire Overview Cache, Economy Bottlenecks,
//! Off-Screen Raid Resolution, Seamless Live Join, and Empire Alerts.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::defense::TurretKind;
use domain::empire::AlertSeverity;
use domain::fleet::{FleetUnitKind, SavedGarrisonUnit, fleet_unit_stats};
use domain::industry::{FactoryKind, StructureKind, sector_asteroid_nodes};
use domain::sector::SectorId;
use sim::{
    ActiveOffscreenRaid, ActiveSector, Alien, EmpireAlertMessage, EmpireOverviewCache, JumpGate,
    MiningHub, PlaceOutpostStructureMessage, Player, PlayerInput, PlayerProgression, Position2D,
    RaiderTarget, SIM_FIXED_HZ, SectorRaidEntry, SectorRaidState, SectorRegistry, SimPlugin,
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
            .expect("Active sector must have JumpGate to destination")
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
fn test_fortified_offscreen_outpost_repels_raid_with_garrison_and_turrets() {
    let mut app = build_headless_sim_app(0xE11F_0001);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 500_000;
        prog.scrap = 1_000;
        prog.ore = 1_000;
    }

    // Warp to AmberBelt, build MiningHub + 4 turrets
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

    let turret_offsets = [
        Vec2::new(140.0, 0.0),
        Vec2::new(-140.0, 0.0),
        Vec2::new(0.0, 140.0),
        Vec2::new(0.0, -140.0),
    ];
    for off in turret_offsets {
        app.world_mut().write_message(PlaceOutpostStructureMessage {
            kind: StructureKind::Turret(TurretKind::FlakBattery),
            position: hub_pos + off,
        });
    }
    step_ticks(&mut app, 2);

    // Warp back to FrontierBay and station 8 strong garrison ships in AmberBelt's persisted entry
    warp_to_sector(&mut app, SectorId::FrontierBay);
    {
        let mut reg = app.world_mut().resource_mut::<SectorRegistry>();
        let data = reg
            .sectors
            .get_mut(&SectorId::AmberBelt)
            .expect("AmberBelt must be persisted");
        let v_stats = fleet_unit_stats(FleetUnitKind::VanguardInterceptor);
        let f_stats = fleet_unit_stats(FleetUnitKind::SiegeFrigate);
        for _ in 0..4 {
            data.garrison_units.push(SavedGarrisonUnit {
                kind: FleetUnitKind::VanguardInterceptor,
                hp: v_stats.hp,
                shield: v_stats.shield,
                hub_id,
            });
        }
        for _ in 0..4 {
            data.garrison_units.push(SavedGarrisonUnit {
                kind: FleetUnitKind::SiegeFrigate,
                hp: f_stats.hp,
                shield: f_stats.shield,
                hub_id,
            });
        }
    }

    // Trigger an off-screen raid in AmberBelt (push threat to 99.9%)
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

    let mut alerts: Vec<EmpireAlertMessage> = Vec::new();
    let mut cursor = app
        .world()
        .resource::<Messages<EmpireAlertMessage>>()
        .get_cursor();

    // Step 1_200 ticks (20.0s) -> raid triggers and fortified garrison + turrets repel it
    for _ in 0..1_200 {
        app.update();
        let msgs = app.world().resource::<Messages<EmpireAlertMessage>>();
        alerts.extend(cursor.read(msgs).cloned());
    }

    assert!(
        alerts
            .iter()
            .any(|a| a.severity == AlertSeverity::Logistics && a.title == "RAID REPELLED"),
        "Fortified off-screen outpost must emit Logistics RAID REPELLED alert"
    );
    assert!(
        app.world()
            .resource::<SectorRaidState>()
            .offscreen_raids
            .is_empty(),
        "Repelled off-screen raid must be cleared"
    );
    let hub_survived = app
        .world()
        .resource::<SectorRegistry>()
        .sectors
        .get(&SectorId::AmberBelt)
        .is_some_and(|d| {
            d.structures
                .iter()
                .any(|s| s.structure_id == hub_id && s.hp > 0.0)
        });
    assert!(hub_survived, "Fortified MiningHub must survive the raid");
}

#[test]
fn test_undefended_offscreen_outpost_takes_damage_and_emits_critical_alert() {
    let mut app = build_headless_sim_app(0xE11F_0002);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 400;
    }

    // Build an undefended MiningHub in AmberBelt, then warp back to FrontierBay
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

    warp_to_sector(&mut app, SectorId::FrontierBay);
    let initial_hp = app
        .world()
        .resource::<SectorRegistry>()
        .sectors
        .get(&SectorId::AmberBelt)
        .unwrap()
        .structures
        .iter()
        .find(|s| s.structure_id == hub_id)
        .unwrap()
        .hp;

    // Trigger off-screen raid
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

    let mut alerts: Vec<EmpireAlertMessage> = Vec::new();
    let mut cursor = app
        .world()
        .resource::<Messages<EmpireAlertMessage>>()
        .get_cursor();

    // Step 360 ticks (6.0s -> triggers raid + 2–3 resolution steps)
    for _ in 0..360 {
        app.update();
        let msgs = app.world().resource::<Messages<EmpireAlertMessage>>();
        alerts.extend(cursor.read(msgs).cloned());
    }

    assert!(
        alerts
            .iter()
            .any(|a| a.severity == AlertSeverity::Critical && a.sector == SectorId::AmberBelt),
        "Undefended off-screen raid must emit a Critical alert"
    );

    let after_hp = app
        .world()
        .resource::<SectorRegistry>()
        .sectors
        .get(&SectorId::AmberBelt)
        .unwrap()
        .structures
        .iter()
        .find(|s| s.structure_id == hub_id)
        .unwrap()
        .hp;
    assert!(
        after_hp < initial_hp,
        "Undefended hub HP must decrease during off-screen raid ({after_hp} vs {initial_hp})"
    );
}

#[test]
fn test_warping_into_raided_sector_spawns_live_remaining_raiders() {
    let mut app = build_headless_sim_app(0xE11F_0003);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 400;
    }

    // Build a MiningHub in AmberBelt, then warp back to FrontierBay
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

    warp_to_sector(&mut app, SectorId::FrontierBay);

    // Insert an active off-screen raid with 5 remaining raiders in AmberBelt
    app.world_mut()
        .resource_mut::<SectorRaidState>()
        .offscreen_raids
        .push(ActiveOffscreenRaid {
            sector: SectorId::AmberBelt,
            target_hub_id: hub_id,
            raider_power: 75.0,
            initial_raider_power: 90.0,
            remaining_raiders: 5,
            alert_cooldown: 5.0,
            low_hp_alerted: false,
        });

    // Warp into AmberBelt -> offscreen raid must clear and 5 live RaiderTarget Aliens must spawn!
    warp_to_sector(&mut app, SectorId::AmberBelt);

    assert!(
        !app.world()
            .resource::<SectorRaidState>()
            .offscreen_raids
            .iter()
            .any(|r| r.sector == SectorId::AmberBelt),
        "Off-screen raid entry must clear when player warps into AmberBelt"
    );

    let mut rq = app
        .world_mut()
        .query_filtered::<&RaiderTarget, With<Alien>>();
    let live_raiders = rq.iter(app.world()).count();
    assert_eq!(
        live_raiders, 5,
        "Warping into raided sector must spawn all 5 remaining live RaiderTarget Aliens"
    );
}

#[test]
fn test_empire_overview_cache_reports_accurate_economy_and_bottlenecks() {
    let mut app = build_headless_sim_app(0xE11F_0004);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 300_000;
        prog.scrap = 600;
        prog.ore = 600;
    }

    // Place 1 Tier-1 MiningHub + 3 ScrapSmelters in FrontierBay (3 smelters consume > 1 Tier-1 hub's Ore)
    let asteroid = sector_asteroid_nodes(SectorId::FrontierBay)[0].position;
    let hub_pos = Vec2::new(asteroid.x + 140.0, asteroid.y);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);

    let smelter_offsets = [
        Vec2::new(150.0, 0.0),
        Vec2::new(0.0, 150.0),
        Vec2::new(0.0, -150.0),
    ];
    for off in smelter_offsets {
        app.world_mut().write_message(PlaceOutpostStructureMessage {
            kind: StructureKind::Factory(FactoryKind::ScrapSmelter),
            position: hub_pos + off,
        });
    }
    // Step 40 ticks (> 0.5s cache refresh interval)
    step_ticks(&mut app, 40);

    let cache = app.world().resource::<EmpireOverviewCache>();
    assert_eq!(cache.outposts.len(), 1);
    assert_eq!(cache.outposts[0].factory_count, 3);
    assert!(cache.economy.has_ore_bottleneck);
    assert!(cache.economy.ore_consumed_per_min > cache.economy.ore_produced_per_min);
    assert!(cache.economy.net_ore_per_min < 0.0);
    assert!(cache.economy.credits_per_min > 0.0);
    assert!(cache.economy.scrap_per_min > 0.0);
}
