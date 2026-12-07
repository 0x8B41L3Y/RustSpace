//! Headless integration tests for Save / Load snapshot extraction, validated round-trip
//! restoration, and full progress reset.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::config::PLAYER_SPAWN_POSITION;
use domain::fleet::FleetUnitKind;
use domain::progression::{ShipHullId, ShipUpgradeKind};
use domain::save::{decode_and_validate_save, encode_save};
use domain::sector::SectorId;
use sim::{
    ActiveSector, AmmoStock, DefenseWaveState, FleetUnit, Health, JumpGate, LoadSaveDataMessage,
    Player, PlayerInput, PlayerLoadout, PlayerProgression, Position2D, PurchaseItemMessage,
    PurchaseReactorMessage, PurchaseShipHullMessage, PurchaseSystemUpgradeMessage,
    RecruitFleetUnitMessage, ResetProgressMessage, SIM_FIXED_HZ, SectorChangedMessage, Shield,
    ShipHullChangedMessage, SimPlugin, extract_save_data_from_world, to_bevy_vec2,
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
fn save_encode_decode_reset_and_restore_full_state() {
    let mut app = build_headless_sim_app(0x5A1E_10AD);

    // 1. Grant resources & progression
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 500_000;
        prog.scrap = 300;
        prog.xp = 4_250;
        prog.aliens_defeated = 19;
    }
    app.world_mut()
        .resource_mut::<DefenseWaveState>()
        .highest_wave_cleared = 7;

    // 2. Buy Bastion hull, equipment, reactor core, and permanent system upgrades
    app.world_mut().write_message(PurchaseShipHullMessage {
        hull: ShipHullId::Bastion,
    });
    app.world_mut().write_message(PurchaseItemMessage {
        item_id: "las_4".to_string(),
    });
    app.world_mut().write_message(PurchaseItemMessage {
        item_id: "shd_3".to_string(),
    });
    app.world_mut().write_message(PurchaseReactorMessage {
        reactor_id: "reactor_1".to_string(),
    });
    app.world_mut().write_message(PurchaseSystemUpgradeMessage {
        kind: ShipUpgradeKind::MunitionsBay,
    });
    app.world_mut().write_message(PurchaseSystemUpgradeMessage {
        kind: ShipUpgradeKind::ReinforcedHullPlating,
    });
    step_ticks(&mut app, 2);

    // Recruit 2 fleet units (Vanguard + Aegis Drone) to verify fleet persistence
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::AegisSupportDrone,
    });
    step_ticks(&mut app, 2);

    // Modify ammo reserves to verify exact restoration
    {
        let mut ammo = app.world_mut().resource_mut::<AmmoStock>();
        ammo.plasma = 2_450;
        ammo.cryo = 180;
        ammo.acid = 77;
        ammo.arc = 33;
        ammo.sab = 1_111;
        ammo.rockets = 41;
    }

    // 3. Warp to AmberBelt via FrontierBay Jump Gate
    let gate_pos = {
        let mut q = app.world_mut().query::<(&Position2D, &JumpGate)>();
        q.iter(app.world())
            .find(|(_, g)| g.destination == SectorId::AmberBelt)
            .expect("FrontierBay must have gate to AmberBelt")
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
    step_ticks(&mut app, 2);

    assert_eq!(
        app.world().resource::<ActiveSector>().current,
        SectorId::AmberBelt
    );

    // 4. Extract SaveData, encode -> decode -> validate
    let snapshot = extract_save_data_from_world(app.world_mut()).expect("player must exist");
    let encoded = encode_save(&snapshot, 1_733_600_000).expect("encode must succeed");
    let validated = decode_and_validate_save(&encoded).expect("decode & validate must succeed");
    assert_eq!(validated.sector, SectorId::AmberBelt);
    assert_eq!(validated.active_hull, ShipHullId::Bastion);
    assert_eq!(validated.fleet_units.len(), 2);
    assert_eq!(validated.highest_defense_wave, 7);

    // 5. Emit ResetProgressMessage and verify clean reset to FrontierBay DartMk1
    app.world_mut().write_message(ResetProgressMessage);
    step_ticks(&mut app, 2);

    assert_eq!(
        app.world().resource::<ActiveSector>().current,
        SectorId::FrontierBay
    );
    {
        let prog = app.world().resource::<PlayerProgression>();
        assert_eq!(prog.credits, 0);
        assert_eq!(prog.scrap, 0);
        assert_eq!(prog.xp, 0);
        assert_eq!(prog.aliens_defeated, 0);
    }
    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert_eq!(loadout.active_hull, ShipHullId::DartMk1);
        assert_eq!(loadout.owned_hulls, vec![ShipHullId::DartMk1]);
        assert!(loadout.inventory.is_empty());
        assert!(loadout.purchased_reactors.is_empty());
        assert_eq!(loadout.system_upgrades.munitions_bay, 0);
    }
    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        assert_eq!(fq.iter(app.world()).count(), 0);
    }
    assert_eq!(
        app.world()
            .resource::<DefenseWaveState>()
            .highest_wave_cleared,
        0
    );
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&Position2D, With<Player>>();
        let pos = q.single(app.world()).unwrap().0;
        assert!(pos.distance(to_bevy_vec2(PLAYER_SPAWN_POSITION)) < 5.0);
    }

    // 6. Emit LoadSaveDataMessage and step ticks
    app.world_mut().write_message(LoadSaveDataMessage {
        data: validated.clone(),
    });
    step_ticks(&mut app, 1);

    // Verify SectorChangedMessage and ShipHullChangedMessage were emitted
    {
        let sector_events = app.world().resource::<Messages<SectorChangedMessage>>();
        let mut cursor = sector_events.get_cursor();
        assert!(
            cursor
                .read(sector_events)
                .any(|m| m.to == SectorId::AmberBelt)
        );

        let hull_events = app.world().resource::<Messages<ShipHullChangedMessage>>();
        let mut cursor = hull_events.get_cursor();
        assert!(
            cursor
                .read(hull_events)
                .any(|m| m.hull == ShipHullId::Bastion)
        );
    }

    step_ticks(&mut app, 2);

    // 7. Assert full state restoration
    assert_eq!(
        app.world().resource::<ActiveSector>().current,
        SectorId::AmberBelt
    );
    {
        let prog = app.world().resource::<PlayerProgression>();
        assert_eq!(prog.credits, validated.credits);
        assert_eq!(prog.scrap, validated.scrap);
        assert_eq!(prog.xp, validated.xp);
        assert_eq!(prog.aliens_defeated, validated.aliens_defeated);
    }
    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert_eq!(loadout.active_hull, ShipHullId::Bastion);
        assert!(loadout.owns_hull(ShipHullId::Bastion));
        assert!(loadout.owns_hull(ShipHullId::DartMk1));
        assert!(loadout.owns_item("las_4"));
        assert!(loadout.owns_item("shd_3"));
        assert!(loadout.is_equipped("las_4"));
        assert!(loadout.is_equipped("shd_3"));
        assert_eq!(loadout.purchased_reactors, vec!["reactor_1".to_string()]);
        assert!(loadout.reactor_bonus_mw > 0.0);
        assert_eq!(loadout.system_upgrades.munitions_bay, 1);
        assert_eq!(loadout.system_upgrades.hull_plating, 1);
    }
    {
        let ammo = app.world().resource::<AmmoStock>();
        assert_eq!(ammo.plasma, 2_450);
        assert_eq!(ammo.cryo, 180);
        assert_eq!(ammo.acid, 77);
        assert_eq!(ammo.arc, 33);
        assert_eq!(ammo.sab, 1_111);
        assert_eq!(ammo.rockets, 41);
        assert!(ammo.plasma_capacity > 2_000);
    }
    {
        let mut q = app
            .world_mut()
            .query_filtered::<(&Position2D, &Health, &Shield), With<Player>>();
        let (pos, hp, sh) = q.single(app.world()).unwrap();
        assert!(pos.0.distance(to_bevy_vec2(validated.player_pos)) < 1.0);
        assert!((hp.current - validated.player_hp).abs() < 1.0);
        assert!((sh.current - validated.player_shield).abs() < 1.0);
        assert!(hp.max >= 23_000.0);
    }
    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let restored_kinds: Vec<FleetUnitKind> = fq.iter(app.world()).map(|u| u.kind).collect();
        assert_eq!(restored_kinds.len(), 2);
        assert!(restored_kinds.contains(&FleetUnitKind::VanguardInterceptor));
        assert!(restored_kinds.contains(&FleetUnitKind::AegisSupportDrone));
    }
    assert_eq!(
        app.world()
            .resource::<DefenseWaveState>()
            .highest_wave_cleared,
        7
    );
}
