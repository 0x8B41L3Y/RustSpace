//! Headless integration tests for Save / Load snapshot extraction, validated round-trip
//! restoration, and full progress reset.

mod common;

use bevy::prelude::*;
use common::{build_headless_sim_app, step_ticks, warp_to_sector};
use domain::config::{BASE_SAFE_ZONE, PLAYER_SPAWN_POSITION};
use domain::defense::{TurretKind, turret_shield_mult, turret_stats};
use domain::fleet::{EmpireReservePool, FleetAssignment, FleetStance, FleetUnitKind};
use domain::industry::{
    FactoryKind, ForgeRecipe, SavedSectorStructure, ShipyardOutputMode, ShipyardRecipe,
    StructureKind, sector_asteroid_nodes,
};
use domain::models::{LaserAmmoType, Position, ShieldModulatorId, WeaponEmitterId};
use domain::progression::{ShipHullId, ShipUpgradeKind};
use domain::save::{decode_and_validate_save, encode_save};
use domain::sector::SectorId;
use sim::{
    ActiveOffscreenRaid, ActiveSector, AmmoStock, AssignFleetToGarrisonMessage, ConquestState,
    DefenseWaveState, DispatchCrossSectorTransitMessage, EmpireReserveState, FleetCommandState,
    FleetTransitRegistry, FleetUnit, Health, LaunchSectorSweepMessage, LoadSaveDataMessage,
    MiningHub, NextAlienId, OutpostFactory, PlaceOutpostStructureMessage, Player, PlayerInput,
    PlayerLoadout, PlayerProgression, Position2D, PurchaseAutoRocketCpuMessage,
    PurchaseItemMessage, PurchaseReactorMessage, PurchaseShieldModulatorMessage,
    PurchaseShipHullMessage, PurchaseSystemUpgradeMessage, PurchaseWeaponEmitterMessage,
    RecruitFleetUnitMessage, ResetProgressMessage, SectorChangedMessage, SectorRaidEntry,
    SectorRaidState, SectorRegistry, SetFactoryPausedMessage, SetFactoryRecipeMessage,
    SetFleetStanceMessage, SetGlobalShipyardPauseMessage, Shield, ShipHullChangedMessage,
    SimClockTimers, SimTickCounter, ToggleAutoRocketCpuMessage, UpgradeMiningHubMessage,
    extract_save_data_from_world, to_bevy_vec2,
};

#[test]
fn save_encode_decode_reset_and_restore_full_state() {
    let mut app = build_headless_sim_app(0x5A1E_10AD);

    // 1. Grant resources & progression
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 2_000_000;
        prog.scrap = 300;
        prog.ore = 1_450;
        prog.xp = 4_250;
        prog.aliens_defeated = 19;
    }
    {
        let mut dstate = app.world_mut().resource_mut::<DefenseWaveState>();
        dstate.highest_wave_cleared = 7;
        dstate.defense_gate_clears = 2;
    }

    // 2. Buy Bastion hull, equipment, emitters/modulators, reactor core, and permanent system upgrades
    app.world_mut().write_message(PurchaseShipHullMessage {
        hull: ShipHullId::Bastion,
    });
    app.world_mut().write_message(PurchaseWeaponEmitterMessage {
        emitter: WeaponEmitterId::Mortar,
    });
    app.world_mut()
        .write_message(PurchaseShieldModulatorMessage {
            modulator: ShieldModulatorId::Bulwark,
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
    app.world_mut().write_message(PurchaseAutoRocketCpuMessage);
    step_ticks(&mut app, 2);
    // Toggle Auto-Rocket CPU OFF to verify unlocked=true, enabled=false persists cleanly
    app.world_mut().write_message(ToggleAutoRocketCpuMessage);
    step_ticks(&mut app, 1);

    // Recruit 3 fleet units (2 Vanguards + 1 Aegis Drone), assign 1 Vanguard to AmberBelt hub garrison later
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::AegisSupportDrone,
    });
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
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
    warp_to_sector(&mut app, SectorId::AmberBelt);

    // Place a MiningHub near an AmberBelt asteroid and upgrade it to Tier 2 to verify tier persistence
    let amber_asteroid = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
    let hub_pos = Vec2::new(amber_asteroid.x + 140.0, amber_asteroid.y);
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);

    let hub_id = {
        let mut hq = app.world_mut().query::<&MiningHub>();
        hq.single(app.world()).unwrap().structure_id
    };
    app.world_mut().write_message(UpgradeMiningHubMessage {
        structure_id: hub_id,
    });
    step_ticks(&mut app, 2);

    // Also place a MunitionsForge with custom AcidX3 recipe and a Mastery-buffed FlakBattery turret,
    // and set AmberBelt raid threat
    let forge_pos = Vec2::new(hub_pos.x + 150.0, hub_pos.y);
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Factory(FactoryKind::MunitionsForge),
        position: forge_pos,
    });
    let turret_pos = Vec2::new(hub_pos.x - 150.0, hub_pos.y);
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Turret(TurretKind::FlakBattery),
        position: turret_pos,
    });
    step_ticks(&mut app, 2);

    let forge_id = {
        let mut fq = app.world_mut().query::<&OutpostFactory>();
        fq.single(app.world()).unwrap().structure_id
    };
    app.world_mut().write_message(SetFactoryRecipeMessage {
        structure_id: forge_id,
        forge_recipe: Some(ForgeRecipe::AcidX3),
        shipyard_recipe: None,
    });
    app.world_mut()
        .resource_mut::<SectorRaidState>()
        .sectors
        .insert(
            SectorId::AmberBelt,
            SectorRaidEntry {
                threat: 62.5,
                raid_count: 2,
            },
        );

    // Assign 1 Vanguard to AmberBelt MiningHub garrison and dispatch 1 Vanguard in transit to FrontierBay
    let vanguard_ids: Vec<u64> = {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        fq.iter(app.world())
            .filter(|u| u.kind == FleetUnitKind::VanguardInterceptor)
            .map(|u| u.id)
            .collect()
    };
    assert!(vanguard_ids.len() >= 3);
    app.world_mut().write_message(AssignFleetToGarrisonMessage {
        unit_ids: vec![vanguard_ids[1], vanguard_ids[2]],
        hub_id,
    });
    step_ticks(&mut app, 2);

    // Seed a live FrontierBay hub #100 and dispatch 1 garrisoned Vanguard from AmberBelt to it
    app.world_mut()
        .resource_mut::<SectorRegistry>()
        .sectors
        .insert(
            SectorId::FrontierBay,
            sim::PersistentSectorData {
                structures: vec![SavedSectorStructure {
                    structure_id: 100,
                    kind: StructureKind::MiningHub,
                    position: Position::new(2_760.0, 2_180.0),
                    hp: 14_000.0,
                    shield: 8_000.0,
                    tier: 1,
                    parent_hub_id: 0,
                    forge_recipe: ForgeRecipe::default(),
                    shipyard_recipe: ShipyardRecipe::default(),
                    paused: false,
                    output_mode: ShipyardOutputMode::default(),
                    cycle_progress: 0.0,
                    ore_remainder: 0.0,
                }],
                last_sim_elapsed_secs: 0.0,
                ..Default::default()
            },
        );
    app.world_mut()
        .write_message(DispatchCrossSectorTransitMessage {
            from_sector: SectorId::AmberBelt,
            from_hub_id: Some(hub_id),
            to_sector: SectorId::FrontierBay,
            to_hub_id: 100,
            vanguards: 1,
            aegis_drones: 0,
            frigates: 0,
        });
    step_ticks(&mut app, 2);

    // Seed EmpireReserveState, launch a small Sector Sweep in AmberBelt, and pause MunitionsForge + global shipyards
    {
        let mut reserve = app.world_mut().resource_mut::<EmpireReserveState>();
        reserve.pool = EmpireReservePool {
            vanguards: 9,
            aegis_drones: 3,
            frigates: 2,
        };
    }
    app.world_mut().write_message(LaunchSectorSweepMessage {
        sector: SectorId::AmberBelt,
        vanguards: 2,
        aegis_drones: 0,
        frigates: 0,
        auto_reinforce: true,
    });
    app.world_mut()
        .write_message(SetGlobalShipyardPauseMessage { paused: true });
    let forge_id = {
        let mut fq = app.world_mut().query::<&OutpostFactory>();
        fq.single(app.world()).unwrap().structure_id
    };
    app.world_mut().write_message(SetFactoryPausedMessage {
        structure_id: forge_id,
        paused: true,
    });
    app.world_mut().write_message(SetFleetStanceMessage {
        stance: FleetStance::Engage,
    });
    app.world_mut().resource_mut::<PlayerInput>().selected_ammo = LaserAmmoType::Arc;
    step_ticks(&mut app, 2);

    // Set fractional factory cycle_progress and an active off-screen raid to verify round-trip persistence
    {
        let mut fq = app.world_mut().query::<&mut OutpostFactory>();
        fq.single_mut(app.world_mut()).unwrap().cycle_progress = 0.55;
    }
    app.world_mut()
        .resource_mut::<SectorRegistry>()
        .sectors
        .insert(
            SectorId::CrimsonRift,
            sim::PersistentSectorData {
                structures: vec![SavedSectorStructure {
                    structure_id: 99,
                    kind: StructureKind::MiningHub,
                    position: Position::new(3_220.0, 3_120.0),
                    hp: 14_000.0,
                    shield: 8_000.0,
                    tier: 1,
                    parent_hub_id: 0,
                    forge_recipe: ForgeRecipe::default(),
                    shipyard_recipe: ShipyardRecipe::default(),
                    paused: false,
                    output_mode: ShipyardOutputMode::default(),
                    cycle_progress: 0.0,
                    ore_remainder: 0.0,
                }],
                last_sim_elapsed_secs: 0.0,
                ..Default::default()
            },
        );
    app.world_mut()
        .resource_mut::<SectorRaidState>()
        .offscreen_raids
        .push(ActiveOffscreenRaid {
            sector: SectorId::CrimsonRift,
            target_hub_id: 99,
            raider_power: 140.0,
            initial_raider_power: 200.0,
            remaining_raiders: 4,
            alert_cooldown: 0.0,
            low_hp_alerted: false,
        });

    // 4. Extract SaveData, encode -> decode -> validate
    let snapshot = extract_save_data_from_world(app.world_mut()).expect("player must exist");
    let encoded = encode_save(&snapshot, 1_733_600_000).expect("encode must succeed");
    let validated = decode_and_validate_save(&encoded).expect("decode & validate must succeed");
    assert_eq!(validated.sector, SectorId::AmberBelt);
    assert_eq!(validated.active_hull, ShipHullId::Bastion);
    assert_eq!(validated.active_weapon_emitter, WeaponEmitterId::Mortar);
    assert_eq!(
        validated.unlocked_weapon_emitters,
        vec![WeaponEmitterId::Pulse, WeaponEmitterId::Mortar]
    );
    assert_eq!(
        validated.active_shield_modulator,
        ShieldModulatorId::Bulwark
    );
    assert_eq!(
        validated.unlocked_shield_modulators,
        vec![ShieldModulatorId::Deflector, ShieldModulatorId::Bulwark]
    );
    assert!(validated.auto_rocket_cpu_unlocked);
    assert!(!validated.auto_rocket_cpu_enabled);
    assert_eq!(validated.fleet_units.len(), 2);
    assert_eq!(validated.highest_defense_wave, 7);
    assert_eq!(validated.defense_gate_clears, 2);
    assert_eq!(validated.ore, 1_250);
    assert_eq!(validated.default_stance, FleetStance::Engage);
    assert_eq!(validated.selected_ammo, LaserAmmoType::Arc);
    assert_eq!(validated.offscreen_raids.len(), 1);
    assert_eq!(validated.offscreen_raids[0].sector, SectorId::CrimsonRift);
    assert_eq!(validated.offscreen_raids[0].target_hub_id, 99);
    assert_eq!(validated.offscreen_raids[0].remaining_raiders, 4);
    assert_eq!(validated.sector_outposts.len(), 3);
    let saved_amber = validated
        .sector_outposts
        .iter()
        .find(|s| s.sector == SectorId::AmberBelt)
        .expect("AmberBelt outpost must be saved");
    assert_eq!(saved_amber.structures.len(), 3);
    assert_eq!(saved_amber.structures[0].tier, 2);
    let saved_forge = saved_amber
        .structures
        .iter()
        .find(|s| s.kind == StructureKind::Factory(FactoryKind::MunitionsForge))
        .expect("MunitionsForge must be in saved structures");
    assert!((saved_forge.cycle_progress - 0.55).abs() < 1e-4);
    assert_eq!(saved_amber.garrison_units.len(), 1);
    assert!(saved_amber.sweep_order.enabled);
    assert!(saved_amber.sweep_order.auto_reinforce);
    assert_eq!(saved_amber.sweep_units.len(), 2);
    assert_eq!(saved_amber.garrison_units[0].hub_id, hub_id);
    assert_eq!(validated.raid_states.len(), 1);
    assert_eq!(validated.raid_states[0].raid_count, 2);
    assert_eq!(validated.transit_squads.len(), 1);
    assert_eq!(validated.transit_squads[0].to_sector, SectorId::FrontierBay);
    assert_eq!(
        validated.reserve_pool,
        EmpireReservePool {
            vanguards: 7,
            aegis_drones: 3,
            frigates: 2,
        }
    );
    assert!(validated.shipyards_globally_paused);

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
        assert_eq!(prog.ore, 0);
        assert_eq!(prog.xp, 0);
        assert_eq!(prog.aliens_defeated, 0);
    }
    assert!(app.world().resource::<SectorRegistry>().sectors.is_empty());
    assert!(
        app.world()
            .resource::<SimClockTimers>()
            .background_prod_accumulator
            < 0.5
    );
    assert_eq!(
        app.world().resource::<PlayerInput>().selected_ammo,
        LaserAmmoType::Plasma
    );
    assert_eq!(
        app.world().resource::<FleetCommandState>().default_stance,
        FleetStance::Escort
    );
    assert!(
        app.world()
            .resource::<SectorRaidState>()
            .offscreen_raids
            .is_empty()
    );
    assert!(app.world().resource::<SimTickCounter>().ticks <= 4);
    assert!(app.world().resource::<NextAlienId>().0 < 50);
    assert!(
        app.world()
            .resource::<FleetTransitRegistry>()
            .squads
            .is_empty()
    );
    {
        let reserve = app.world().resource::<EmpireReserveState>();
        assert!(reserve.pool.is_empty());
        assert!(!reserve.shipyards_globally_paused);
    }
    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert_eq!(loadout.active_hull, ShipHullId::DartMk1);
        assert_eq!(loadout.owned_hulls, vec![ShipHullId::DartMk1]);
        assert_eq!(loadout.active_weapon_emitter, WeaponEmitterId::Pulse);
        assert_eq!(
            loadout.unlocked_weapon_emitters,
            vec![WeaponEmitterId::Pulse]
        );
        assert_eq!(
            loadout.active_shield_modulator,
            ShieldModulatorId::Deflector
        );
        assert_eq!(
            loadout.unlocked_shield_modulators,
            vec![ShieldModulatorId::Deflector]
        );
        assert!(!loadout.auto_rocket_cpu_unlocked);
        assert!(!loadout.auto_rocket_cpu_enabled);
        assert!(loadout.inventory.is_empty());
        assert!(loadout.purchased_reactors.is_empty());
        assert_eq!(loadout.system_upgrades.munitions_bay, 0);
    }
    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        assert_eq!(fq.iter(app.world()).count(), 0);
    }
    {
        let dstate = app.world().resource::<DefenseWaveState>();
        assert_eq!(dstate.highest_wave_cleared, 0);
        assert_eq!(dstate.defense_gate_clears, 0);
        assert!(!dstate.has_mastery());
    }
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
        assert_eq!(prog.ore, validated.ore);
        assert_eq!(prog.xp, validated.xp);
        assert_eq!(prog.aliens_defeated, validated.aliens_defeated);
    }
    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert_eq!(loadout.active_hull, ShipHullId::Bastion);
        assert!(loadout.owns_hull(ShipHullId::Bastion));
        assert!(loadout.owns_hull(ShipHullId::DartMk1));
        assert_eq!(loadout.active_weapon_emitter, WeaponEmitterId::Mortar);
        assert!(loadout.owns_weapon_emitter(WeaponEmitterId::Pulse));
        assert!(loadout.owns_weapon_emitter(WeaponEmitterId::Mortar));
        assert_eq!(loadout.active_shield_modulator, ShieldModulatorId::Bulwark);
        assert!(loadout.owns_shield_modulator(ShieldModulatorId::Deflector));
        assert!(loadout.owns_shield_modulator(ShieldModulatorId::Bulwark));
        assert!(loadout.auto_rocket_cpu_unlocked);
        assert!(!loadout.auto_rocket_cpu_enabled);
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
        // Bulwark expands max_shield by +30% without free HP on swap, so 2 ticks of out-of-combat
        // regen after load may regenerate a small amount toward sh.max.
        assert!(
            sh.current >= validated.player_shield - 1.0 && sh.current <= sh.max + 1e-3,
            "restored shield {} should be >= saved {} and <= max {}",
            sh.current,
            validated.player_shield,
            sh.max
        );
        assert!(hp.max >= 23_000.0);
    }
    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let wing_kinds: Vec<FleetUnitKind> = fq
            .iter(app.world())
            .filter(|u| u.assignment == FleetAssignment::FlagshipWing)
            .map(|u| u.kind)
            .collect();
        let garrison_units: Vec<(FleetUnitKind, FleetAssignment)> = fq
            .iter(app.world())
            .filter(|u| matches!(u.assignment, FleetAssignment::Garrison { .. }))
            .map(|u| (u.kind, u.assignment))
            .collect();
        let sweep_units: Vec<FleetUnitKind> = fq
            .iter(app.world())
            .filter(|u| matches!(u.assignment, FleetAssignment::SectorSweep { .. }))
            .map(|u| u.kind)
            .collect();
        assert_eq!(wing_kinds.len(), 2);
        assert!(wing_kinds.contains(&FleetUnitKind::VanguardInterceptor));
        assert!(wing_kinds.contains(&FleetUnitKind::AegisSupportDrone));
        assert_eq!(garrison_units.len(), 1);
        assert_eq!(sweep_units.len(), 2);
        assert_eq!(garrison_units[0].0, FleetUnitKind::VanguardInterceptor);
        assert_eq!(
            garrison_units[0].1,
            FleetAssignment::Garrison {
                sector: SectorId::AmberBelt,
                hub_id,
            }
        );
    }
    {
        let transit = app.world().resource::<FleetTransitRegistry>();
        assert_eq!(transit.squads.len(), 1);
        assert_eq!(transit.squads[0].to_sector, SectorId::FrontierBay);
        assert_eq!(transit.squads[0].units.len(), 1);
    }
    {
        let dstate = app.world().resource::<DefenseWaveState>();
        assert_eq!(dstate.highest_wave_cleared, 7);
        assert_eq!(dstate.defense_gate_clears, 2);
        assert!(dstate.has_mastery());
    }
    {
        let mut tq = app.world_mut().query::<(&sim::DefenseTurret, &Shield)>();
        let (turret, tsh) = tq
            .iter(app.world())
            .find(|(t, _)| t.structure_id > 0)
            .expect("Restored open-sector FlakBattery must exist");
        assert_eq!(turret.kind, TurretKind::FlakBattery);
        let expected_sh = turret_stats(TurretKind::FlakBattery).shield * turret_shield_mult(true);
        assert!(
            (tsh.max - expected_sh).abs() < 1e-2,
            "Restored Mastery turret max shield {} must equal {}",
            tsh.max,
            expected_sh
        );
    }
    {
        let mut hq = app.world_mut().query::<(&MiningHub, &Position2D)>();
        let hubs: Vec<(u8, Vec2)> = hq.iter(app.world()).map(|(h, p)| (h.tier, p.0)).collect();
        assert_eq!(hubs.len(), 1);
        assert_eq!(hubs[0].0, 2);
        assert!(hubs[0].1.distance(hub_pos) < 1.0);
    }
    {
        let mut fq = app.world_mut().query::<(&OutpostFactory, &Position2D)>();
        let (factory, fpos) = fq
            .single(app.world())
            .expect("MunitionsForge must be restored");
        assert_eq!(factory.kind, FactoryKind::MunitionsForge);
        assert_eq!(factory.forge_recipe, ForgeRecipe::AcidX3);
        assert!(factory.paused);
        assert!((factory.cycle_progress - 0.55).abs() < 1e-4);
        assert_eq!(factory.output_mode, ShipyardOutputMode::Reserve);
        assert!(fpos.0.distance(forge_pos) < 1.0);
    }
    assert_eq!(
        app.world().resource::<FleetCommandState>().default_stance,
        FleetStance::Engage
    );
    assert_eq!(
        app.world().resource::<PlayerInput>().selected_ammo,
        LaserAmmoType::Arc
    );
    {
        let raids = &app.world().resource::<SectorRaidState>().offscreen_raids;
        assert_eq!(raids.len(), 1);
        assert_eq!(raids[0].sector, SectorId::CrimsonRift);
        assert_eq!(raids[0].target_hub_id, 99);
        assert_eq!(raids[0].remaining_raiders, 4);
    }
    {
        let reserve = app.world().resource::<EmpireReserveState>();
        assert_eq!(
            reserve.pool,
            EmpireReservePool {
                vanguards: 7,
                aegis_drones: 3,
                frigates: 2,
            }
        );
        assert!(reserve.shipyards_globally_paused);
    }
    assert!(
        (app.world()
            .resource::<SectorRaidState>()
            .threat_for(SectorId::AmberBelt)
            - 62.5)
            .abs()
            < 2.0
    );
}

#[test]
fn save_inside_defense_gate_redirects_safely_to_frontier_bay() {
    let mut app = build_headless_sim_app(0xDEF0_5A1E);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 120_000;
        prog.scrap = 85;
        prog.ore = 420;
    }
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    step_ticks(&mut app, 2);

    // Warp into DefenseGate arena and record wave progress
    warp_to_sector(&mut app, SectorId::DefenseGate);
    app.world_mut()
        .resource_mut::<DefenseWaveState>()
        .highest_wave_cleared = 5;

    // Extract save while inside DefenseGate
    let snapshot = extract_save_data_from_world(app.world_mut()).expect("player must exist");
    let encoded = encode_save(&snapshot, 1_733_600_123).expect("encode must succeed");
    let validated = decode_and_validate_save(&encoded).expect("decode must succeed");

    // Must redirect cleanly to FrontierBay Base Safe Zone while keeping all earned progress
    assert_eq!(validated.sector, SectorId::FrontierBay);
    let safe_center = BASE_SAFE_ZONE.center();
    assert!((validated.player_pos.x - safe_center.x).abs() < 1e-3);
    assert!((validated.player_pos.y - safe_center.y).abs() < 1e-3);
    assert_eq!(validated.highest_defense_wave, 5);
    assert_eq!(validated.ore, 420);
    assert_eq!(validated.fleet_units.len(), 1);

    // Reloading this save must spawn cleanly in FrontierBay (not a wiped empty DefenseGate)
    app.world_mut().write_message(LoadSaveDataMessage {
        data: validated.clone(),
    });
    step_ticks(&mut app, 3);
    assert_eq!(
        app.world().resource::<ActiveSector>().current,
        SectorId::FrontierBay
    );
    assert_eq!(
        app.world()
            .resource::<DefenseWaveState>()
            .highest_wave_cleared,
        5
    );
}

#[test]
fn liberated_sectors_round_trip_and_clear_on_reset() {
    let mut app = build_headless_sim_app(0xC0C0_5A1E);
    app.world_mut()
        .resource_mut::<ConquestState>()
        .liberated_sectors = vec![SectorId::AmberBelt, SectorId::CrimsonRift];

    let snapshot = extract_save_data_from_world(app.world_mut()).expect("player must exist");
    let encoded = encode_save(&snapshot, 1_760_000_000).expect("encode must succeed");
    let validated = decode_and_validate_save(&encoded).expect("decode must succeed");
    assert_eq!(
        validated.liberated_sectors,
        vec![SectorId::AmberBelt, SectorId::CrimsonRift]
    );

    app.world_mut().write_message(ResetProgressMessage);
    step_ticks(&mut app, 2);
    assert!(
        app.world()
            .resource::<ConquestState>()
            .liberated_sectors
            .is_empty(),
        "ResetProgressMessage must clear liberated_sectors"
    );

    app.world_mut()
        .write_message(LoadSaveDataMessage { data: validated });
    step_ticks(&mut app, 2);
    assert_eq!(
        app.world().resource::<ConquestState>().liberated_sectors,
        vec![SectorId::AmberBelt, SectorId::CrimsonRift]
    );
}
