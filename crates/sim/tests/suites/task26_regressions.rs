//! Headless regression tests for Task 26:
//! - `SectorSweep` death-cloning fix & unified `SectorScoped` teardown
//! - `TransitSquad` overflow routing to `EmpireReserveState` & non-outpost sector rejection
//! - Active vs. off-screen factory production parity (`cycle_progress`, pause, 200-ship cap)
//! - `MiningBot` out-of-combat shield regen, off-screen `RepairOutpostAllMessage`, orphaned factory rebinding, and cancelled sweep conversion
//! - `RecruitFleetUnitMessage` `global_supply_cap` gate & `FlagshipWing`-only CMD capacity

use crate::common::{build_headless_sim_app, step_ticks, warp_to_sector};
use bevy::prelude::*;
use domain::defense::TurretKind;
use domain::fleet::{
    BASE_EMPIRE_SUPPLY_CAP, EmpireReservePool, FleetAssignment, FleetUnitKind,
    MAX_SECTOR_FLEET_UNITS, SUPPLY_CAP_PER_MINING_HUB, SavedGarrisonUnit, TransitSquad,
    fleet_unit_stats,
};
use domain::industry::{
    FactoryKind, ShipyardOutputMode, StructureKind, sector_asteroid_nodes, structure_max_pools,
};
use domain::progression::ShipHullId;
use domain::save::SavedFleetUnit;
use domain::sector::SectorId;
use sim::{
    ActiveSector, Alien, AmmoStock, CancelSectorSweepMessage, CombatDamageTimer,
    DeployFromReserveMessage, DispatchCrossSectorTransitMessage, EmpireAlertMessage,
    EmpireReserveState, FleetCommandState, FleetTransitRegistry, FleetUnit, Health,
    LaunchSectorSweepMessage, MiningBot, MiningHub, OutpostFactory, PlaceOutpostStructureMessage,
    Player, PlayerLoadout, PlayerProgression, PurchaseShipHullMessage, RecruitFleetUnitMessage,
    RepairOutpostAllMessage, SectorRegistry, SellOutpostStructureMessage, SetFactoryPausedMessage,
    SetShipyardOutputModeMessage, Shield, SimClockTimers, SimPaused, SimUpdateSet,
};

#[test]
fn player_death_with_active_sector_sweep_does_not_duplicate_sweep_units_into_frontier_bay() {
    let mut app = build_headless_sim_app(0x2601_DEAD);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 300;
    }
    // Recruit 1 personal FlagshipWing Vanguard
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    step_ticks(&mut app, 2);

    // Seed EmpireReserveState and warp to AmberBelt
    app.world_mut().resource_mut::<EmpireReserveState>().pool = EmpireReservePool {
        vanguards: 5,
        aegis_drones: 0,
        frigates: 0,
    };
    warp_to_sector(&mut app, SectorId::AmberBelt);

    // Launch a 3-ship Sector Sweep in AmberBelt
    app.world_mut().write_message(LaunchSectorSweepMessage {
        sector: SectorId::AmberBelt,
        vanguards: 3,
        aegis_drones: 0,
        frigates: 0,
        auto_reinforce: false,
    });
    step_ticks(&mut app, 3);

    // Verify 1 FlagshipWing + 3 SectorSweep live in AmberBelt
    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let wing_count = fq
            .iter(app.world())
            .filter(|u| u.assignment == FleetAssignment::FlagshipWing)
            .count();
        let sweep_count = fq
            .iter(app.world())
            .filter(|u| matches!(u.assignment, FleetAssignment::SectorSweep { .. }))
            .count();
        assert_eq!(wing_count, 1);
        assert_eq!(sweep_count, 3);
    }

    // Kill the player in AmberBelt
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Health, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().current = 0.0;
    }
    step_ticks(&mut app, 5);

    // Player must respawn in FrontierBay with ONLY the 1 FlagshipWing unit (0 sweep units cloned!)
    assert_eq!(
        app.world().resource::<ActiveSector>().current,
        SectorId::FrontierBay
    );
    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let wing_count = fq
            .iter(app.world())
            .filter(|u| u.assignment == FleetAssignment::FlagshipWing)
            .count();
        let sweep_count = fq
            .iter(app.world())
            .filter(|u| matches!(u.assignment, FleetAssignment::SectorSweep { .. }))
            .count();
        let garrison_count = fq
            .iter(app.world())
            .filter(|u| matches!(u.assignment, FleetAssignment::Garrison { .. }))
            .count();
        assert_eq!(wing_count, 1);
        assert_eq!(
            sweep_count, 0,
            "SectorSweep units must NOT leak into FrontierBay on player death"
        );
        assert_eq!(garrison_count, 0);
    }

    // AmberBelt SectorRegistry must still hold the 3 snapshotted sweep units
    let persisted_amber = app
        .world()
        .resource::<SectorRegistry>()
        .sectors
        .get(&SectorId::AmberBelt)
        .expect("AmberBelt must be snapshotted on death");
    assert_eq!(persisted_amber.sweep_units.len(), 3);
}

#[test]
fn transit_arrival_overflow_routes_safely_to_reserve_and_rejects_defense_gate() {
    let mut app = build_headless_sim_app(0x2602_7A15);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 500_000;
        prog.scrap = 500;
        prog.ore = 500;
    }

    // Build a MiningHub in AmberBelt, then warp back to FrontierBay so AmberBelt is off-screen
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

    // Attempt to dispatch transit to DefenseGate (non-outpost sector) -> must be rejected
    app.world_mut()
        .write_message(DispatchCrossSectorTransitMessage {
            from_sector: SectorId::AmberBelt,
            from_hub_id: Some(hub_id),
            to_sector: SectorId::DefenseGate,
            to_hub_id: 0,
            vanguards: 1,
            aegis_drones: 0,
            frigates: 0,
        });
    step_ticks(&mut app, 2);
    assert!(
        app.world()
            .resource::<FleetTransitRegistry>()
            .squads
            .is_empty(),
        "Transit to non-outpost DefenseGate must be rejected"
    );

    warp_to_sector(&mut app, SectorId::FrontierBay);

    // Fill off-screen AmberBelt to 195 garrison + 3 sweep = 198 total ships (2 slots remaining)
    let v_stats = fleet_unit_stats(FleetUnitKind::VanguardInterceptor);
    {
        let mut reg = app.world_mut().resource_mut::<SectorRegistry>();
        let data = reg
            .sectors
            .get_mut(&SectorId::AmberBelt)
            .expect("AmberBelt persisted");
        data.garrison_units = (0..195)
            .map(|_| SavedGarrisonUnit {
                kind: FleetUnitKind::VanguardInterceptor,
                hp: v_stats.hp,
                shield: v_stats.shield,
                hub_id,
            })
            .collect();
        data.sweep_units = (0..3)
            .map(|_| SavedFleetUnit {
                kind: FleetUnitKind::VanguardInterceptor,
                hp: v_stats.hp,
                shield: v_stats.shield,
            })
            .collect();
    }

    // Enqueue a 5-ship TransitSquad about to arrive at AmberBelt
    {
        let mut transit = app.world_mut().resource_mut::<FleetTransitRegistry>();
        let id = transit.allocate_transit_id();
        transit.squads.push(TransitSquad {
            id,
            from_sector: SectorId::FrontierBay,
            to_sector: SectorId::AmberBelt,
            target_hub_id: Some(hub_id),
            units: (0..5)
                .map(|_| SavedFleetUnit {
                    kind: FleetUnitKind::VanguardInterceptor,
                    hp: v_stats.hp,
                    shield: v_stats.shield,
                })
                .collect(),
            remaining_secs: 0.05,
            total_secs: 5.0,
        });
    }

    // Step tick-by-tick until arrival while collecting EmpireAlertMessages (Bevy clears messages after 2 frames)
    let mut alert_cursor = app
        .world()
        .resource::<Messages<EmpireAlertMessage>>()
        .get_cursor();
    let mut collected_alerts: Vec<(String, String)> = Vec::new();
    for _ in 0..10 {
        step_ticks(&mut app, 1);
        let alerts = app.world().resource::<Messages<EmpireAlertMessage>>();
        for a in alert_cursor.read(alerts) {
            collected_alerts.push((a.title.clone(), a.detail.clone()));
        }
    }

    // Verify AmberBelt hit exact cap (197 garrison + 3 sweep = 200) and 3 overflow ships went to Reserve!
    let amber = app
        .world()
        .resource::<SectorRegistry>()
        .sectors
        .get(&SectorId::AmberBelt)
        .unwrap();
    assert_eq!(amber.garrison_units.len(), 197);
    assert_eq!(amber.sweep_units.len(), 3);
    assert_eq!(
        amber.garrison_units.len() + amber.sweep_units.len(),
        MAX_SECTOR_FLEET_UNITS
    );
    assert_eq!(
        app.world().resource::<EmpireReserveState>().pool.vanguards,
        3,
        "3 overflow arriving ships must be routed safely into EmpireReserveState"
    );

    // Verify logistics alert was emitted for the overflow
    assert!(
        collected_alerts.iter().any(|(title, detail)| {
            title.to_uppercase().contains("RESERVE")
                || title.to_uppercase().contains("CAP")
                || detail.to_uppercase().contains("RESERVE")
                || detail.to_uppercase().contains("CAP")
        }),
        "Expected logistics alert explaining overflow routing to reserve, got: {collected_alerts:?}"
    );
}

#[test]
fn offscreen_factory_production_parity_pause_cycle_progress_and_200_cap() {
    let mut app = build_headless_sim_app(0x2603_FAC7);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 1_000_000;
        prog.scrap = 500;
        prog.ore = 5_000;
    }

    warp_to_sector(&mut app, SectorId::AmberBelt);
    let asteroid = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
    let hub_pos = Vec2::new(asteroid.x + 140.0, asteroid.y);

    // Place MiningHub + ScrapSmelter + MunitionsForge (will pause) + FleetShipyard (LocalGarrison)
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);
    let hub_id = {
        let mut hq = app.world_mut().query::<&MiningHub>();
        hq.single(app.world()).unwrap().structure_id
    };

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Factory(FactoryKind::ScrapSmelter),
        position: Vec2::new(hub_pos.x + 140.0, hub_pos.y),
    });
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Factory(FactoryKind::MunitionsForge),
        position: Vec2::new(hub_pos.x - 140.0, hub_pos.y),
    });
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Factory(FactoryKind::FleetShipyard),
        position: Vec2::new(hub_pos.x, hub_pos.y + 140.0),
    });
    step_ticks(&mut app, 2);

    // Find factory IDs, pause MunitionsForge, set FleetShipyard to LocalGarrison
    let (forge_id, shipyard_id) = {
        let mut fq = app.world_mut().query::<&OutpostFactory>();
        let mut forge = 0;
        let mut yard = 0;
        for f in fq.iter(app.world()) {
            match f.kind {
                FactoryKind::MunitionsForge => forge = f.structure_id,
                FactoryKind::FleetShipyard => yard = f.structure_id,
                _ => {}
            }
        }
        (forge, yard)
    };
    assert!(forge_id > 0 && shipyard_id > 0);

    app.world_mut().write_message(SetFactoryPausedMessage {
        structure_id: forge_id,
        paused: true,
    });
    app.world_mut().write_message(SetShipyardOutputModeMessage {
        structure_id: shipyard_id,
        output_mode: ShipyardOutputMode::LocalGarrison,
    });
    step_ticks(&mut app, 2);

    // Set specific mid-cycle progress on FleetShipyard (0.60) and paused MunitionsForge (0.25)
    {
        let mut fq = app.world_mut().query::<&mut OutpostFactory>();
        for mut f in fq.iter_mut(app.world_mut()) {
            if f.structure_id == shipyard_id {
                f.cycle_progress = 0.60;
            } else if f.structure_id == forge_id {
                f.cycle_progress = 0.25;
            }
        }
    }

    let scrap_before = app.world().resource::<PlayerProgression>().scrap;

    // Warp away to FrontierBay so AmberBelt runs off-screen
    warp_to_sector(&mut app, SectorId::FrontierBay);

    // Verify cycle_progress persisted into SectorRegistry on warp
    {
        let amber = app
            .world()
            .resource::<SectorRegistry>()
            .sectors
            .get(&SectorId::AmberBelt)
            .unwrap();
        let saved_yard = amber
            .structures
            .iter()
            .find(|s| s.structure_id == shipyard_id)
            .unwrap();
        assert!(
            saved_yard.cycle_progress >= 0.59,
            "FleetShipyard cycle_progress must persist across warp, got {}",
            saved_yard.cycle_progress
        );
    }

    // Advance off-screen clock by 14.5s + prime 5s catch-up accumulator, then step 60 ticks (15.5s total):
    // - ScrapSmelter (10s cycle) completes >= 1 cycle -> scrap increases
    // - FleetShipyard (30s cycle starting from 0.60 -> needs 12s) completes 1 ship -> garrison == 1
    // - Paused MunitionsForge stays strictly frozen at 0.25
    {
        let mut timers = app.world_mut().resource_mut::<SimClockTimers>();
        timers.sim_elapsed_secs += 14.5;
        timers.background_prod_accumulator = 4.9;
    }
    step_ticks(&mut app, 60);

    let scrap_after = app.world().resource::<PlayerProgression>().scrap;
    assert!(
        scrap_after > scrap_before,
        "Off-screen ScrapSmelter must produce scrap (before={scrap_before}, after={scrap_after})"
    );
    {
        let amber = app
            .world()
            .resource::<SectorRegistry>()
            .sectors
            .get(&SectorId::AmberBelt)
            .unwrap();
        assert!(
            !amber.garrison_units.is_empty(),
            "Off-screen FleetShipyard resuming from 0.60 must finish a Vanguard within 15s"
        );
        let saved_forge = amber
            .structures
            .iter()
            .find(|s| s.structure_id == forge_id)
            .unwrap();
        assert!(
            (saved_forge.cycle_progress - 0.25).abs() < 1e-4,
            "Paused MunitionsForge must stay frozen at 0.25, got {}",
            saved_forge.cycle_progress
        );
    }

    // Now fill AmberBelt to combined 200 units (150 garrison + 50 sweep) and set shipyard progress to 0.30
    let v_stats = fleet_unit_stats(FleetUnitKind::VanguardInterceptor);
    {
        let mut reg = app.world_mut().resource_mut::<SectorRegistry>();
        let amber = reg.sectors.get_mut(&SectorId::AmberBelt).unwrap();
        amber.garrison_units = (0..150)
            .map(|_| SavedGarrisonUnit {
                kind: FleetUnitKind::VanguardInterceptor,
                hp: v_stats.hp,
                shield: v_stats.shield,
                hub_id,
            })
            .collect();
        amber.sweep_units = (0..50)
            .map(|_| SavedFleetUnit {
                kind: FleetUnitKind::VanguardInterceptor,
                hp: v_stats.hp,
                shield: v_stats.shield,
            })
            .collect();
        let saved_yard = amber
            .structures
            .iter_mut()
            .find(|s| s.structure_id == shipyard_id)
            .unwrap();
        saved_yard.cycle_progress = 0.30;
    }

    // Advance off-screen clock by 39.5s + prime catch-up accumulator, then step 60 ticks (40.5s total)
    // -> capped sector must NOT produce unit #201 AND must freeze at 0.30 (not bank 0.99)
    {
        let mut timers = app.world_mut().resource_mut::<SimClockTimers>();
        timers.sim_elapsed_secs += 39.5;
        timers.background_prod_accumulator = 4.9;
    }
    step_ticks(&mut app, 60);
    {
        let amber = app
            .world()
            .resource::<SectorRegistry>()
            .sectors
            .get(&SectorId::AmberBelt)
            .unwrap();
        assert_eq!(
            amber.garrison_units.len() + amber.sweep_units.len(),
            MAX_SECTOR_FLEET_UNITS
        );
        let saved_yard = amber
            .structures
            .iter()
            .find(|s| s.structure_id == shipyard_id)
            .unwrap();
        assert!(
            (saved_yard.cycle_progress - 0.30).abs() < 1e-4,
            "Capped off-screen FleetShipyard must freeze at 0.30 instead of banking 0.99, got {}",
            saved_yard.cycle_progress
        );
    }

    // Warp back to AmberBelt -> live FleetShipyard must restore 0.30 cycle_progress
    warp_to_sector(&mut app, SectorId::AmberBelt);
    {
        let mut fq = app.world_mut().query::<&OutpostFactory>();
        let live_yard = fq
            .iter(app.world())
            .find(|f| f.structure_id == shipyard_id)
            .unwrap();
        assert!(
            (live_yard.cycle_progress - 0.30).abs() < 0.05,
            "Live FleetShipyard must restore persisted cycle_progress, got {}",
            live_yard.cycle_progress
        );
    }
}

#[test]
fn mining_bot_shield_regen_orphan_rebinding_cancelled_sweep_and_offscreen_repair() {
    let mut app = build_headless_sim_app(0x2604_B075);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 1_000_000;
        prog.scrap = 500;
        prog.ore = 1_000;
    }

    warp_to_sector(&mut app, SectorId::AmberBelt);
    let asteroid = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
    let hub1_pos = Vec2::new(asteroid.x + 200.0, asteroid.y);
    let hub2_pos = Vec2::new(asteroid.x - 200.0, asteroid.y);

    // Place Hub 1 (spawns MiningBots), Hub 2, a ScrapSmelter tethered to Hub 1, and a nearby Turret
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub1_pos,
    });
    step_ticks(&mut app, 2);
    let hub1_id = {
        let mut hq = app.world_mut().query::<&MiningHub>();
        hq.single(app.world()).unwrap().structure_id
    };

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub2_pos,
    });
    step_ticks(&mut app, 2);
    let hub2_id = {
        let mut hq = app.world_mut().query::<&MiningHub>();
        hq.iter(app.world())
            .find(|h| h.structure_id != hub1_id)
            .unwrap()
            .structure_id
    };

    // Place factory between Hub 1 and Hub 2 (within tether radius of both, closer to Hub 1)
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Factory(FactoryKind::ScrapSmelter),
        position: Vec2::new(asteroid.x + 30.0, asteroid.y + 110.0),
    });
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Turret(TurretKind::FlakBattery),
        position: Vec2::new(hub2_pos.x, hub2_pos.y + 120.0),
    });
    step_ticks(&mut app, 2);

    // Clear ambient AmberBelt aliens so the MiningBot remains genuinely out-of-combat during the 8s regen window
    {
        let alien_entities: Vec<Entity> = {
            let mut aq = app.world_mut().query_filtered::<Entity, With<Alien>>();
            aq.iter(app.world()).collect()
        };
        for e in alien_entities {
            app.world_mut().despawn(e);
        }
    }

    // 1. MiningBot out-of-combat shield regeneration
    let bot_entity = {
        let mut bq = app
            .world_mut()
            .query_filtered::<(Entity, &mut Shield, &mut CombatDamageTimer), With<MiningBot>>();
        let (entity, mut shield, mut timer) = bq
            .iter_mut(app.world_mut())
            .next()
            .expect("MiningHub must spawn at least one MiningBot");
        shield.current = 100.0;
        timer.secs_since_damage = 0.0;
        entity
    };
    // Step 3s (below 6.0s delay) -> shield must still be 100.0
    step_ticks(&mut app, 180);
    let shield_mid = app.world().get::<Shield>(bot_entity).unwrap().current;
    assert!(
        (shield_mid - 100.0).abs() < 1e-3,
        "MiningBot shield must not regenerate before combat delay, got {shield_mid}"
    );
    // Step 5s more (past 6.0s delay) -> shield must regenerate
    step_ticks(&mut app, 300);
    let shield_after = app.world().get::<Shield>(bot_entity).unwrap().current;
    assert!(
        shield_after > 250.0,
        "MiningBot shield must regenerate out of combat, got {shield_after}"
    );

    // 2. Orphaned factory rebinding when parent hub is sold
    {
        let mut fq = app.world_mut().query::<&OutpostFactory>();
        assert_eq!(fq.single(app.world()).unwrap().parent_hub_id, hub1_id);
    }
    app.world_mut().write_message(SellOutpostStructureMessage {
        structure_id: hub1_id,
    });
    step_ticks(&mut app, 2);
    {
        let mut fq = app.world_mut().query::<&OutpostFactory>();
        assert_eq!(
            fq.single(app.world()).unwrap().parent_hub_id,
            hub2_id,
            "Selling Hub 1 must re-bind nearby factory to surviving Hub 2"
        );
    }

    // 3. CancelSectorSweepMessage { recall_to_reserve: false } converts sweepers to Garrison permanently
    app.world_mut().resource_mut::<EmpireReserveState>().pool = EmpireReservePool {
        vanguards: 3,
        aegis_drones: 0,
        frigates: 0,
    };
    app.world_mut().write_message(LaunchSectorSweepMessage {
        sector: SectorId::AmberBelt,
        vanguards: 2,
        aegis_drones: 0,
        frigates: 0,
        auto_reinforce: false,
    });
    step_ticks(&mut app, 2);
    app.world_mut().write_message(CancelSectorSweepMessage {
        sector: SectorId::AmberBelt,
        recall_to_reserve: false,
    });
    step_ticks(&mut app, 2);
    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let sweep_count = fq
            .iter(app.world())
            .filter(|u| matches!(u.assignment, FleetAssignment::SectorSweep { .. }))
            .count();
        let garrison_count = fq
            .iter(app.world())
            .filter(|u| matches!(u.assignment, FleetAssignment::Garrison { .. }))
            .count();
        assert_eq!(
            sweep_count, 0,
            "Cancelled sweepers must leave SectorSweep assignment"
        );
        assert_eq!(
            garrison_count, 2,
            "Cancelled non-recalled sweepers must convert to Garrison"
        );
    }

    // 4. Off-screen RepairOutpostAllMessage restores Hub 2 + linked Factory + nearby Turret
    warp_to_sector(&mut app, SectorId::FrontierBay);
    {
        let mut reg = app.world_mut().resource_mut::<SectorRegistry>();
        let amber = reg.sectors.get_mut(&SectorId::AmberBelt).unwrap();
        // Also verify cancelled sweepers persisted as garrison, not sweep
        assert_eq!(amber.garrison_units.len(), 2);
        assert!(amber.sweep_units.is_empty());
        // Damage every structure in AmberBelt to 50% HP
        for s in &mut amber.structures {
            let (max_hp, _) = structure_max_pools(s.kind, s.tier);
            s.hp = max_hp * 0.5;
        }
    }

    let credits_before = app.world().resource::<PlayerProgression>().credits;
    app.world_mut().write_message(RepairOutpostAllMessage {
        sector: SectorId::AmberBelt,
        hub_id: hub2_id,
    });
    step_ticks(&mut app, 2);

    let credits_after = app.world().resource::<PlayerProgression>().credits;
    assert!(
        credits_after < credits_before,
        "Off-screen RepairOutpostAllMessage must deduct repair credits"
    );
    {
        let amber = app
            .world()
            .resource::<SectorRegistry>()
            .sectors
            .get(&SectorId::AmberBelt)
            .unwrap();
        assert_eq!(amber.structures.len(), 3);
        for s in &amber.structures {
            let (max_hp, _) = structure_max_pools(s.kind, s.tier);
            assert!(
                (s.hp - max_hp).abs() < 1e-2,
                "Off-screen structure {:?} should be repaired to full HP {max_hp}, got {}",
                s.kind,
                s.hp
            );
        }
    }
}

#[test]
fn recruit_enforces_global_supply_cap_while_ignoring_garrison_and_sweep_for_flagship_cmd() {
    let mut app = build_headless_sim_app(0x2605_5C07);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 2_000_000;
        prog.scrap = 2_000;
        prog.ore = 1_000;
    }

    // Warp to AmberBelt and place 1 MiningHub -> global_supply_cap = 30 + 25 = 55
    warp_to_sector(&mut app, SectorId::AmberBelt);
    let asteroid = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: Vec2::new(asteroid.x + 140.0, asteroid.y),
    });
    step_ticks(&mut app, 2);
    let hub_id = {
        let mut hq = app.world_mut().query::<&MiningHub>();
        hq.single(app.world()).unwrap().structure_id
    };

    // Deploy 6 Garrison Vanguards + 4 SectorSweep Vanguards in AmberBelt (10 CMD worth of non-wing ships!)
    app.world_mut().resource_mut::<EmpireReserveState>().pool = EmpireReservePool {
        vanguards: 10,
        aegis_drones: 0,
        frigates: 0,
    };
    app.world_mut().write_message(DeployFromReserveMessage {
        sector: SectorId::AmberBelt,
        hub_id,
        vanguards: 6,
        aegis_drones: 0,
        frigates: 0,
    });
    app.world_mut().write_message(LaunchSectorSweepMessage {
        sector: SectorId::AmberBelt,
        vanguards: 4,
        aegis_drones: 0,
        frigates: 0,
        auto_reinforce: false,
    });
    step_ticks(&mut app, 3);

    // DartMk1 has CMD capacity = 4. Despite 10 garrison/sweep ships in sector, recruiting 4 FlagshipWing Vanguards MUST succeed!
    for _ in 0..4 {
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
    }
    step_ticks(&mut app, 3);
    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let wing_count = fq
            .iter(app.world())
            .filter(|u| u.assignment == FleetAssignment::FlagshipWing)
            .count();
        assert_eq!(
            wing_count, 4,
            "All 4 FlagshipWing Vanguards must recruit despite 10 garrison/sweep ships in sector"
        );
    }

    // 5th Vanguard must fail personal FlagshipWing CMD cap (4/4)
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    step_ticks(&mut app, 2);
    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let wing_count = fq
            .iter(app.world())
            .filter(|u| u.assignment == FleetAssignment::FlagshipWing)
            .count();
        assert_eq!(wing_count, 4);
    }

    // Upgrade to Bastion (CMD cap > 4) so FlagshipWing has spare CMD room,
    // then fill Reserve so total empire ships == global_supply_cap (55).
    app.world_mut().write_message(PurchaseShipHullMessage {
        hull: ShipHullId::Bastion,
    });
    step_ticks(&mut app, 2);

    let expected_cap = BASE_EMPIRE_SUPPLY_CAP + SUPPLY_CAP_PER_MINING_HUB; // 55
    // Currently alive: 6 garrison + 4 sweep + 4 wing = 14 ships. Fill reserve with 41 ships -> 55/55.
    app.world_mut()
        .resource_mut::<EmpireReserveState>()
        .pool
        .vanguards = (expected_cap - 14) as u32;

    // Attempt to recruit 1 more Vanguard -> MUST be blocked by global_supply_cap!
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    step_ticks(&mut app, 2);
    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let wing_count = fq
            .iter(app.world())
            .filter(|u| u.assignment == FleetAssignment::FlagshipWing)
            .count();
        assert_eq!(
            wing_count, 4,
            "RecruitFleetUnitMessage must enforce global_supply_cap even when FlagshipWing CMD has room"
        );
    }
}

#[derive(Resource, Default, Debug, PartialEq, Eq)]
struct ModalWatchedChangeCounts {
    progression: u32,
    loadout: u32,
    ammo: u32,
    fleet_state: u32,
    sector_registry: u32,
    transit_registry: u32,
    reserve_state: u32,
}

#[allow(clippy::too_many_arguments)]
fn record_modal_watched_changes(
    mut counts: ResMut<ModalWatchedChangeCounts>,
    progression: Res<PlayerProgression>,
    loadout: Res<PlayerLoadout>,
    ammo: Res<AmmoStock>,
    fleet_state: Res<FleetCommandState>,
    sector_registry: Res<SectorRegistry>,
    transit_registry: Res<FleetTransitRegistry>,
    reserve_state: Res<EmpireReserveState>,
) {
    if progression.is_changed() {
        counts.progression += 1;
    }
    if loadout.is_changed() {
        counts.loadout += 1;
    }
    if ammo.is_changed() {
        counts.ammo += 1;
    }
    if fleet_state.is_changed() {
        counts.fleet_state += 1;
    }
    if sector_registry.is_changed() {
        counts.sector_registry += 1;
    }
    if transit_registry.is_changed() {
        counts.transit_registry += 1;
    }
    if reserve_state.is_changed() {
        counts.reserve_state += 1;
    }
}

#[test]
fn idle_paused_update_does_not_mark_modal_watched_resources_changed() {
    let mut app = build_headless_sim_app(0x2700_1D1E);
    app.init_resource::<ModalWatchedChangeCounts>()
        .add_systems(Update, record_modal_watched_changes.after(SimUpdateSet));

    app.world_mut().resource_mut::<SimPaused>().0 = true;
    step_ticks(&mut app, 2);

    *app.world_mut().resource_mut::<ModalWatchedChangeCounts>() =
        ModalWatchedChangeCounts::default();

    step_ticks(&mut app, 5);

    let counts = app.world().resource::<ModalWatchedChangeCounts>();
    assert_eq!(
        *counts,
        ModalWatchedChangeCounts::default(),
        "Idle paused Update frames must not mark modal-watched resources changed: {counts:?}"
    );
}
