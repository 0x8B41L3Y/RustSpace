//! Headless integration tests for Autonomous Mining Bots, Mining Hub tier upgrades,
//! and off-screen sector production catch-up.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::industry::{StructureKind, sector_asteroid_nodes};
use domain::sector::SectorId;
use sim::{
    ActiveSector, JumpGate, MiningBot, MiningBotState, MiningHub, OreDepositedMessage,
    PlaceOutpostStructureMessage, Player, PlayerInput, PlayerProgression, Position2D, SIM_FIXED_HZ,
    SimPlugin, UpgradeMiningHubMessage,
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
fn test_mining_hub_spawns_bots_that_mine_and_deposit_ore() {
    let mut app = build_headless_sim_app(0xB075_0001);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 50_000;
        prog.scrap = 100;
        prog.ore = 0;
    }

    let asteroid = sector_asteroid_nodes(SectorId::FrontierBay)[0].position;
    let hub_pos = Vec2::new(asteroid.x + 140.0, asteroid.y);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);

    // Tier 1 MiningHub spawns 2 autonomous MiningBots immediately
    {
        let mut bq = app.world_mut().query::<&MiningBot>();
        assert_eq!(bq.iter(app.world()).count(), 2);
    }

    let mut saw_mining_state = false;
    let mut saw_deposit_event = false;

    // Step up to 480 fixed ticks (8.0s) — plenty for a 140px trip + 3.0s mine + return
    for _ in 0..480 {
        app.update();
        if !saw_mining_state {
            let mut bq = app.world_mut().query::<&MiningBot>();
            if bq
                .iter(app.world())
                .any(|b| b.state == MiningBotState::Mining)
            {
                saw_mining_state = true;
            }
        }
        if !saw_deposit_event {
            let events = app.world().resource::<Messages<OreDepositedMessage>>();
            let mut cursor = events.get_cursor();
            if cursor
                .read(events)
                .any(|m| !m.from_offscreen && m.amount >= 20)
            {
                saw_deposit_event = true;
            }
        }
        if saw_mining_state
            && saw_deposit_event
            && app.world().resource::<PlayerProgression>().ore >= 20
        {
            break;
        }
    }

    assert!(saw_mining_state, "MiningBot must enter Mining state");
    assert!(saw_deposit_event, "OreDepositedMessage must be emitted");
    assert!(
        app.world().resource::<PlayerProgression>().ore >= 20,
        "PlayerProgression.ore must increase after deposit"
    );
}

#[test]
fn test_upgrading_mining_hub_increases_bot_cap_and_yield() {
    let mut app = build_headless_sim_app(0xB075_0002);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 100_000;
        prog.scrap = 200;
        prog.ore = 500;
    }

    let asteroid = sector_asteroid_nodes(SectorId::FrontierBay)[0].position;
    let hub_pos = Vec2::new(asteroid.x + 150.0, asteroid.y);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);

    let hub_id = {
        let mut hq = app.world_mut().query::<&MiningHub>();
        let hub = hq.single(app.world()).expect("MiningHub must exist");
        assert_eq!(hub.tier, 1);
        hub.structure_id
    };
    {
        let mut bq = app.world_mut().query::<&MiningBot>();
        assert_eq!(bq.iter(app.world()).count(), 2);
    }

    let credits_before = app.world().resource::<PlayerProgression>().credits;
    let scrap_before = app.world().resource::<PlayerProgression>().scrap;
    let ore_before = app.world().resource::<PlayerProgression>().ore;

    app.world_mut().write_message(UpgradeMiningHubMessage {
        structure_id: hub_id,
    });
    step_ticks(&mut app, 2);

    // Assert Tier 2 resources deducted (18_000 C + 45 Scrap + 120 Ore)
    {
        let prog = app.world().resource::<PlayerProgression>();
        assert_eq!(prog.credits, credits_before - 18_000);
        assert_eq!(prog.scrap, scrap_before - 45);
        assert_eq!(prog.ore, ore_before - 120);
    }

    // Assert hub tier == 2 and a 3rd MiningBot spawned immediately
    {
        let mut hq = app.world_mut().query::<&MiningHub>();
        let hub = hq.single(app.world()).expect("MiningHub must exist");
        assert_eq!(hub.tier, 2);
    }
    {
        let mut bq = app.world_mut().query::<&MiningBot>();
        assert_eq!(bq.iter(app.world()).count(), 3);
    }
}

#[test]
fn test_offscreen_mining_hub_produces_ore_while_player_is_in_other_sector() {
    let mut app = build_headless_sim_app(0xB075_0003);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 100_000;
        prog.scrap = 200;
        prog.ore = 0;
    }

    // Warp to AmberBelt and place a MiningHub near a Rich asteroid
    warp_to_sector(&mut app, SectorId::AmberBelt);
    let amber_asteroid = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
    let hub_pos = Vec2::new(amber_asteroid.x + 150.0, amber_asteroid.y);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);

    // Warp back to FrontierBay (no MiningHubs in FrontierBay)
    warp_to_sector(&mut app, SectorId::FrontierBay);
    app.world_mut().resource_mut::<PlayerProgression>().ore = 0;

    // Step 360 fixed ticks (6.0s) -> triggers 5.0s background production tick for AmberBelt
    step_ticks(&mut app, 360);

    let ore = app.world().resource::<PlayerProgression>().ore;
    assert!(
        ore > 0,
        "Off-screen AmberBelt MiningHub must produce Ore while player is in FrontierBay (got {ore})"
    );
}
