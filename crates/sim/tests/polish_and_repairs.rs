//! Headless integration tests for Task 25: Universal Shield Regen, Fleet Auto-Repair,
//! Paid Structure Repair, and Empty Non-Reinforcing Sweep Auto-Clear.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::config::BASE_SAFE_ZONE;
use domain::fleet::{EmpireReservePool, FleetAssignment, FleetUnitKind};
use domain::industry::{
    FactoryKind, MINING_HUB_CREDIT_COST, MINING_HUB_SCRAP_COST, StructureKind,
    calculate_structure_repair_cost, factory_stats, sector_asteroid_nodes,
};
use domain::sector::SectorId;
use sim::{
    Alien, CombatDamageTimer, EmpireReserveState, FleetUnit, Health, LaunchSectorSweepMessage,
    MiningHub, OutpostFactory, PlaceOutpostStructureMessage, PlayerProgression, Position2D,
    RecruitFleetUnitMessage, RepairOutpostAllMessage, SIM_FIXED_HZ, SectorRegistry, Shield,
    SimPlugin, to_bevy_vec2,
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
fn test_fleet_and_alien_shields_and_fleet_hull_regen_out_of_combat() {
    let mut app = build_headless_sim_app(0x25_0001);

    // Grant resources and recruit 1 Vanguard FleetUnit
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 100_000;
        prog.scrap = 500;
    }
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    step_ticks(&mut app, 2);

    // Keep only one alien with shields > 0 far away from player/fleet so no combat occurs
    let mut kept_alien: Option<Entity> = None;
    {
        let mut aq = app.world_mut().query::<(
            Entity,
            &Alien,
            &mut Position2D,
            &mut Health,
            &mut Shield,
            &mut CombatDamageTimer,
        )>();
        let entities: Vec<(Entity, f32)> = aq
            .iter(app.world())
            .map(|(e, _, _, _, sh, _)| (e, sh.max))
            .collect();
        for (e, sh_max) in entities {
            if kept_alien.is_none() && sh_max > 0.0 {
                kept_alien = Some(e);
            } else {
                app.world_mut().entity_mut(e).despawn();
            }
        }
    }
    let alien_entity = kept_alien.expect("FrontierBay must have an alien with shields");

    let safe_center = to_bevy_vec2(BASE_SAFE_ZONE.center());
    let (alien_init_hp, alien_init_sh) = {
        let mut aq = app.world_mut().query::<(
            &mut Position2D,
            &mut Health,
            &mut Shield,
            &mut CombatDamageTimer,
        )>();
        let (mut pos, mut hp, mut sh, mut timer) = aq
            .get_mut(app.world_mut(), alien_entity)
            .expect("kept alien must exist");
        pos.0 = Vec2::new(400.0, 400.0);
        hp.current = hp.max * 0.5;
        sh.current = sh.max * 0.2;
        timer.secs_since_damage = 0.0;
        (hp.current, sh.current)
    };

    let (fleet_entity, fleet_init_hp, fleet_init_sh) = {
        let mut fq = app.world_mut().query_filtered::<(
            Entity,
            &mut Position2D,
            &mut Health,
            &mut Shield,
            &mut CombatDamageTimer,
        ), With<FleetUnit>>();
        let (fe, mut pos, mut hp, mut sh, mut timer) = fq
            .single_mut(app.world_mut())
            .expect("one recruited FleetUnit");
        pos.0 = safe_center;
        hp.current = hp.max * 0.5;
        sh.current = sh.max * 0.2;
        timer.secs_since_damage = 0.0;
        (fe, hp.current, sh.current)
    };

    // Step 9.0 seconds (540 ticks at 60 Hz) without taking combat damage
    step_ticks(&mut app, 540);

    let (fleet_after_hp, fleet_after_sh) = {
        let mut fq = app.world_mut().query::<(&Health, &Shield)>();
        let (hp, sh) = fq.get(app.world(), fleet_entity).unwrap();
        (hp.current, sh.current)
    };
    let (alien_after_hp, alien_after_sh) = {
        let mut aq = app.world_mut().query::<(&Health, &Shield)>();
        let (hp, sh) = aq.get(app.world(), alien_entity).unwrap();
        (hp.current, sh.current)
    };

    assert!(
        fleet_after_sh > fleet_init_sh,
        "FleetUnit shield should regen after 6s out of combat (before={fleet_init_sh}, after={fleet_after_sh})"
    );
    assert!(
        fleet_after_hp > fleet_init_hp,
        "FleetUnit hull HP should auto-repair after 8s out of combat (before={fleet_init_hp}, after={fleet_after_hp})"
    );
    assert!(
        alien_after_sh > alien_init_sh,
        "Alien shield should regen after 6s out of combat (before={alien_init_sh}, after={alien_after_sh})"
    );
    assert!(
        (alien_after_hp - alien_init_hp).abs() < 1e-4,
        "Alien hull HP must NOT auto-repair out of combat (before={alien_init_hp}, after={alien_after_hp})"
    );
}

#[test]
fn test_paid_structure_repair_deducts_resources_and_restores_hp() {
    let mut app = build_headless_sim_app(0x25_0002);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 500;
        prog.ore = 500;
    }

    let asteroid_pos = sector_asteroid_nodes(SectorId::FrontierBay)[0].position;
    let hub_pos = Vec2::new(asteroid_pos.x + 140.0, asteroid_pos.y);
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);

    let factory_pos = Vec2::new(hub_pos.x + 140.0, hub_pos.y);
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Factory(FactoryKind::ScrapSmelter),
        position: factory_pos,
    });
    step_ticks(&mut app, 2);

    let (hub_id, hub_cost) = {
        let mut hq = app.world_mut().query::<(&MiningHub, &mut Health)>();
        let (hub, mut hp) = hq.single_mut(app.world_mut()).unwrap();
        hp.current = hp.max * 0.5;
        (
            hub.structure_id,
            calculate_structure_repair_cost(
                hp.current,
                hp.max,
                MINING_HUB_CREDIT_COST,
                MINING_HUB_SCRAP_COST,
            ),
        )
    };
    let factory_cost = {
        let mut fq = app.world_mut().query::<(&OutpostFactory, &mut Health)>();
        let (fac, mut hp) = fq.single_mut(app.world_mut()).unwrap();
        hp.current = hp.max * 0.5;
        let fstats = factory_stats(fac.kind);
        calculate_structure_repair_cost(hp.current, hp.max, fstats.credit_cost, fstats.scrap_cost)
    };

    let expected_credits = hub_cost.0 + factory_cost.0;
    let expected_scrap = hub_cost.1 + factory_cost.1;
    assert!(expected_credits > 0 && expected_scrap > 0);

    let (credits_before, scrap_before) = {
        let prog = app.world().resource::<PlayerProgression>();
        (prog.credits, prog.scrap)
    };

    app.world_mut().write_message(RepairOutpostAllMessage {
        sector: SectorId::FrontierBay,
        hub_id,
    });
    step_ticks(&mut app, 2);

    let (credits_after, scrap_after) = {
        let prog = app.world().resource::<PlayerProgression>();
        (prog.credits, prog.scrap)
    };
    assert_eq!(credits_before - credits_after, expected_credits);
    assert_eq!(scrap_before - scrap_after, expected_scrap);

    {
        let mut hq = app.world_mut().query::<(&MiningHub, &Health)>();
        let (_, hp) = hq.single(app.world()).unwrap();
        assert_eq!(hp.current, hp.max);
    }
    {
        let mut fq = app.world_mut().query::<(&OutpostFactory, &Health)>();
        let (_, hp) = fq.single(app.world()).unwrap();
        assert_eq!(hp.current, hp.max);
    }
}

#[test]
fn test_empty_non_reinforcing_sweep_auto_clears() {
    let mut app = build_headless_sim_app(0x25_0003);

    {
        let mut reserve = app.world_mut().resource_mut::<EmpireReserveState>();
        reserve.pool = EmpireReservePool {
            vanguards: 4,
            aegis_drones: 0,
            frigates: 0,
        };
    }

    app.world_mut().write_message(LaunchSectorSweepMessage {
        sector: SectorId::FrontierBay,
        vanguards: 2,
        aegis_drones: 0,
        frigates: 0,
        auto_reinforce: false,
    });
    step_ticks(&mut app, 2);

    // Confirm sweep order is enabled and 2 sweepers spawned
    {
        let reg = app.world().resource::<SectorRegistry>();
        let order = reg.sectors[&SectorId::FrontierBay].sweep_order;
        assert!(order.enabled);
        assert!(!order.auto_reinforce);
    }

    let mut destroyed_count = 0usize;
    {
        let mut fq = app.world_mut().query::<(&FleetUnit, &mut Health)>();
        for (unit, mut hp) in fq.iter_mut(app.world_mut()) {
            if matches!(unit.assignment, FleetAssignment::SectorSweep { .. }) {
                hp.current = 0.0;
                destroyed_count += 1;
            }
        }
    }
    assert_eq!(destroyed_count, 2);

    // Step 3.0 seconds (180 ticks at 60 Hz)
    step_ticks(&mut app, 180);

    let reg = app.world().resource::<SectorRegistry>();
    let order = reg.sectors[&SectorId::FrontierBay].sweep_order;
    assert!(
        !order.enabled,
        "Empty non-reinforcing sweep order should auto-clear"
    );
    assert_eq!(order.target_vanguards, 0);
    assert_eq!(order.target_aegis, 0);
    assert_eq!(order.target_frigates, 0);
}
