//! Headless integration tests for Autonomous Sector Sweep Operations, 50% Auto-Reinforcement,
//! Reserve Depletion warnings, and Save/Load persistence.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::empire::AlertSeverity;
use domain::fleet::{EmpireReservePool, FleetAssignment};
use domain::save::{decode_and_validate_save, encode_save};
use domain::sector::SectorId;
use sim::{
    Alien, EmpireAlertMessage, EmpireReserveState, FleetUnit, Health, LaunchSectorSweepMessage,
    LoadSaveDataMessage, PlayerProgression, ResetProgressMessage, SIM_FIXED_HZ, SectorRegistry,
    SimPlugin, extract_save_data_from_world,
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

fn step_ticks_collecting_alerts(app: &mut App, ticks: usize) -> Vec<EmpireAlertMessage> {
    let mut collected = Vec::new();
    let mut cursor = app
        .world()
        .resource::<Messages<EmpireAlertMessage>>()
        .get_cursor();
    for _ in 0..ticks {
        app.update();
        let alerts = app.world().resource::<Messages<EmpireAlertMessage>>();
        collected.extend(cursor.read(alerts).cloned());
    }
    collected
}

#[test]
fn test_sector_sweep_task_force_hunts_and_clears_sector_aliens() {
    let mut app = build_headless_sim_app(0x5EEE_0001);

    // Seed Reserves with 8 Vanguards + 4 Siege Frigates
    {
        let mut reserve = app.world_mut().resource_mut::<EmpireReserveState>();
        reserve.pool = EmpireReservePool {
            vanguards: 8,
            aegis_drones: 0,
            frigates: 4,
        };
    }

    let initial_aliens = {
        let mut aq = app.world_mut().query::<&Alien>();
        aq.iter(app.world()).count()
    };
    assert!(
        initial_aliens > 0,
        "FrontierBay must start with live aliens"
    );

    app.world_mut().write_message(LaunchSectorSweepMessage {
        sector: SectorId::FrontierBay,
        vanguards: 8,
        aegis_drones: 0,
        frigates: 4,
        auto_reinforce: true,
    });
    step_ticks(&mut app, 2);

    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let sweepers: Vec<&FleetUnit> = fq
            .iter(app.world())
            .filter(|u| {
                u.assignment
                    == FleetAssignment::SectorSweep {
                        sector: SectorId::FrontierBay,
                    }
            })
            .collect();
        assert_eq!(sweepers.len(), 12);
    }

    // Step 1_500 fixed ticks (25s) -> task force hunts across the sector and destroys aliens
    step_ticks(&mut app, 1_500);

    let defeated = app.world().resource::<PlayerProgression>().aliens_defeated;
    assert!(
        defeated >= 3,
        "Sector Sweep task force must hunt and destroy sector aliens (defeated={defeated})"
    );
}

#[test]
fn test_auto_reinforce_deploys_from_reserve_when_sweep_drops_below_50_percent() {
    let mut app = build_headless_sim_app(0x5EEE_0002);

    // Seed Reserves with 20 Vanguards (10 for initial sweep, 10 held in reserve)
    {
        let mut reserve = app.world_mut().resource_mut::<EmpireReserveState>();
        reserve.pool = EmpireReservePool {
            vanguards: 20,
            aegis_drones: 0,
            frigates: 0,
        };
    }

    app.world_mut().write_message(LaunchSectorSweepMessage {
        sector: SectorId::FrontierBay,
        vanguards: 10,
        aegis_drones: 0,
        frigates: 0,
        auto_reinforce: true,
    });
    step_ticks(&mut app, 2);

    assert_eq!(
        app.world().resource::<EmpireReserveState>().pool.vanguards,
        10
    );

    // Destroy 6 of the 10 sweepers (leaving 4 <= 5 = 50% threshold)
    {
        let mut fq = app.world_mut().query::<(&FleetUnit, &mut Health)>();
        let mut killed = 0usize;
        for (u, mut hp) in fq.iter_mut(app.world_mut()) {
            if matches!(u.assignment, FleetAssignment::SectorSweep { .. }) && killed < 6 {
                hp.current = 0.0;
                killed += 1;
            }
        }
        assert_eq!(killed, 6);
    }

    // Step 150 ticks (2.5s > 2.0s Auto-Reinforce Director interval)
    let alerts = step_ticks_collecting_alerts(&mut app, 150);

    {
        let mut fq = app.world_mut().query::<(&FleetUnit, &Health)>();
        let live_sweepers = fq
            .iter(app.world())
            .filter(|(u, hp)| {
                hp.current > 0.0 && matches!(u.assignment, FleetAssignment::SectorSweep { .. })
            })
            .count();
        assert_eq!(
            live_sweepers, 10,
            "Auto-Reinforce Director must restore live sweepers back to 10"
        );
    }

    assert_eq!(
        app.world().resource::<EmpireReserveState>().pool.vanguards,
        4,
        "6 replacement Vanguards must be deducted from EmpireReserveState"
    );

    // Verify Logistics EmpireAlertMessage was emitted
    assert!(
        alerts
            .iter()
            .any(|m| m.severity == AlertSeverity::Logistics && m.title.contains("AUTO-REINFORCED")),
        "Must emit Logistics SWEEP AUTO-REINFORCED alert"
    );
}

#[test]
fn test_auto_reinforce_warns_when_reserve_empty_and_sweep_persists_in_save() {
    let mut app = build_headless_sim_app(0x5EEE_0003);

    // Seed Reserves with exactly 6 Vanguards + 2 Frigates so reserve is empty after launch
    {
        let mut reserve = app.world_mut().resource_mut::<EmpireReserveState>();
        reserve.pool = EmpireReservePool {
            vanguards: 6,
            aegis_drones: 0,
            frigates: 2,
        };
    }

    app.world_mut().write_message(LaunchSectorSweepMessage {
        sector: SectorId::FrontierBay,
        vanguards: 6,
        aegis_drones: 0,
        frigates: 2,
        auto_reinforce: true,
    });
    step_ticks(&mut app, 2);
    assert!(app.world().resource::<EmpireReserveState>().pool.is_empty());

    // Destroy 5 of the 8 sweepers (leaving 3 <= 4 = 50% threshold) while reserve is empty
    {
        let mut fq = app.world_mut().query::<(&FleetUnit, &mut Health)>();
        let mut killed = 0usize;
        for (u, mut hp) in fq.iter_mut(app.world_mut()) {
            if matches!(u.assignment, FleetAssignment::SectorSweep { .. }) && killed < 5 {
                hp.current = 0.0;
                killed += 1;
            }
        }
        assert_eq!(killed, 5);
    }

    let alerts = step_ticks_collecting_alerts(&mut app, 150);

    // Verify Warning EmpireAlertMessage was emitted
    assert!(
        alerts
            .iter()
            .any(|m| m.severity == AlertSeverity::Warning && m.title.contains("RESERVE DEPLETED")),
        "Must emit Warning RESERVE DEPLETED alert when reserves are empty"
    );

    // Save -> encode -> decode -> reset -> load and verify sweep_order & surviving sweep_units persist
    let saved = extract_save_data_from_world(app.world_mut()).expect("extract must succeed");
    let encoded = encode_save(&saved, 1_733_800_000).expect("encode must succeed");
    let decoded = decode_and_validate_save(&encoded).expect("decode must succeed");

    let fb_state = decoded
        .sector_outposts
        .iter()
        .find(|s| s.sector == SectorId::FrontierBay)
        .expect("FrontierBay sweep state must be persisted");
    assert!(fb_state.sweep_order.enabled);
    assert!(fb_state.sweep_order.auto_reinforce);
    assert_eq!(fb_state.sweep_order.target_total(), 8);
    assert_eq!(fb_state.sweep_units.len(), 3);

    app.world_mut().write_message(ResetProgressMessage);
    step_ticks(&mut app, 2);

    app.world_mut()
        .write_message(LoadSaveDataMessage { data: decoded });
    step_ticks(&mut app, 3);

    {
        let reg = app.world().resource::<SectorRegistry>();
        let data = reg
            .sectors
            .get(&SectorId::FrontierBay)
            .expect("FrontierBay entry must be restored");
        assert!(data.sweep_order.enabled);
        assert!(data.sweep_order.auto_reinforce);
        assert_eq!(data.sweep_order.target_total(), 8);

        let mut fq = app.world_mut().query::<&FleetUnit>();
        let restored_sweepers = fq
            .iter(app.world())
            .filter(|u| {
                u.assignment
                    == FleetAssignment::SectorSweep {
                        sector: SectorId::FrontierBay,
                    }
            })
            .count();
        assert_eq!(
            restored_sweepers, 3,
            "All 3 surviving sweep units must respawn after save/load"
        );
    }
}
