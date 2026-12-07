//! Headless integration tests for Galaxy Gate Tower Defense: turret placement,
//! wave clearing, Shield Dome healing, and Warp Core destruction evacuation.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::defense::{TurretKind, WARP_CORE_POSITION};
use domain::sector::SectorId;
use sim::{
    ActiveSector, DefenseCoreDestroyedMessage, DefenseTurret, DefenseWaveClearedMessage,
    DefenseWaveState, Health, JumpGate, PlaceTurretMessage, Player, PlayerInput, PlayerProgression,
    Position2D, SIM_FIXED_HZ, Shield, SimPlugin, StartDefenseWaveEarlyMessage, WarpCore,
    to_bevy_vec2,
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

fn warp_to_defense_gate(app: &mut App) {
    let gate_pos = {
        let mut q = app.world_mut().query::<(&Position2D, &JumpGate)>();
        q.iter(app.world())
            .find(|(_, g)| g.destination == SectorId::DefenseGate)
            .expect("FrontierBay must have Jump Gate to DefenseGate")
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
    assert_eq!(
        app.world().resource::<ActiveSector>().current,
        SectorId::DefenseGate
    );
}

#[test]
fn test_enter_defense_gate_place_turrets_and_clear_wave_1() {
    let mut app = build_headless_sim_app(0xDEF0_0001);

    // Grant resources to fund turrets
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 500;
    }

    warp_to_defense_gate(&mut app);

    // Place a ring of turrets around the Warp Core (Flak + Railgun Pylons + ShieldDome)
    let core = to_bevy_vec2(WARP_CORE_POSITION);
    let placements = [
        (TurretKind::FlakBattery, core + Vec2::new(210.0, 0.0)),
        (TurretKind::FlakBattery, core + Vec2::new(-210.0, 0.0)),
        (TurretKind::RailgunPylon, core + Vec2::new(0.0, 220.0)),
        (TurretKind::RailgunPylon, core + Vec2::new(0.0, -220.0)),
        (TurretKind::ShieldDome, core + Vec2::new(140.0, -140.0)),
    ];
    for (kind, pos) in placements {
        app.world_mut().write_message(PlaceTurretMessage {
            kind,
            position: pos,
        });
    }
    step_ticks(&mut app, 2);

    let turret_count = {
        let mut q = app.world_mut().query::<&DefenseTurret>();
        q.iter(app.world()).count()
    };
    assert_eq!(turret_count, 5, "All 5 valid turrets must be placed");

    // Start Wave 1 immediately
    app.world_mut().write_message(StartDefenseWaveEarlyMessage);

    let mut wave_cleared = false;
    for _ in 0..3_600 {
        app.update();
        let events = app
            .world()
            .resource::<Messages<DefenseWaveClearedMessage>>();
        let mut cursor = events.get_cursor();
        if cursor.read(events).any(|m| m.wave == 1) {
            wave_cleared = true;
            break;
        }
    }

    let sector = app.world().resource::<ActiveSector>().current;
    let dstate = app.world().resource::<DefenseWaveState>().clone();
    let live_aliens = app
        .world_mut()
        .query_filtered::<&Position2D, With<sim::Alien>>()
        .iter(app.world())
        .map(|p| p.0)
        .collect::<Vec<_>>();
    assert!(
        wave_cleared,
        "Placed Flak & Railgun turrets must defeat Wave 1 and emit DefenseWaveClearedMessage (sector={sector:?}, phase={:?}, to_spawn={}, live_aliens={live_aliens:?})",
        dstate.phase,
        dstate.enemies_remaining_to_spawn.len(),
    );
    assert!(
        app.world()
            .resource::<DefenseWaveState>()
            .highest_wave_cleared
            >= 1,
        "highest_wave_cleared must record Wave 1 victory"
    );
}

#[test]
fn test_shield_dome_repairs_damaged_warp_core() {
    let mut app = build_headless_sim_app(0xDEF0_0002);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 100_000;
        prog.scrap = 200;
    }

    warp_to_defense_gate(&mut app);

    // Damage WarpCore shield
    let initial_shield = {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Shield, With<WarpCore>>();
        let mut sh = q.single_mut(app.world_mut()).unwrap();
        sh.current = sh.max * 0.4;
        sh.current
    };

    // Place ShieldDome 200px from WarpCore (within 300px aura range)
    let core = to_bevy_vec2(WARP_CORE_POSITION);
    app.world_mut().write_message(PlaceTurretMessage {
        kind: TurretKind::ShieldDome,
        position: core + Vec2::new(200.0, 0.0),
    });

    step_ticks(&mut app, 60);

    let shield_after = {
        let mut q = app.world_mut().query_filtered::<&Shield, With<WarpCore>>();
        q.single(app.world()).unwrap().current
    };
    assert!(
        shield_after > initial_shield + 300.0,
        "ShieldDome must regenerate damaged WarpCore shield (before={initial_shield}, after={shield_after})"
    );
}

#[test]
fn test_warp_core_destruction_returns_player_safely_to_frontier_bay() {
    let mut app = build_headless_sim_app(0xDEF0_0003);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 77_777;
        prog.scrap = 123;
    }

    warp_to_defense_gate(&mut app);

    // Destroy WarpCore by setting HP to 0
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Health, With<WarpCore>>();
        q.single_mut(app.world_mut()).unwrap().current = 0.0;
    }

    step_ticks(&mut app, 1);

    let core_destroyed_fired = {
        let events = app
            .world()
            .resource::<Messages<DefenseCoreDestroyedMessage>>();
        let mut cursor = events.get_cursor();
        cursor.read(events).next().is_some()
    };
    assert!(
        core_destroyed_fired,
        "Destroying WarpCore must emit DefenseCoreDestroyedMessage"
    );

    step_ticks(&mut app, 1);

    assert_eq!(
        app.world().resource::<ActiveSector>().current,
        SectorId::FrontierBay,
        "Player must be safely returned to FrontierBay when WarpCore is destroyed"
    );
    let prog = app.world().resource::<PlayerProgression>();
    assert_eq!(
        prog.credits, 77_777,
        "Player must retain all earned credits after evacuation"
    );
    assert_eq!(
        prog.scrap, 123,
        "Player must retain all earned scrap after evacuation"
    );
}
