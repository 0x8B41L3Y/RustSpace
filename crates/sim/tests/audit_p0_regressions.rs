//! Headless integration regression tests for Batch 1 P0 simulation/domain fixes:
//! - Auto-docking overflow FlagshipWing units into EmpireReserveState on hull downsize
//! - Demoting live outpost raids to off-screen on Jump Gate warp and player death
//! - Unpowered orphaned factories (`parent_hub_id == 0`) with distant surviving hubs
//! - `f64` simulation clock off-screen catch-up past `524_288.0_f64` seconds

mod common;

use bevy::prelude::*;
use common::{build_headless_sim_app, step_ticks, warp_to_sector};
use domain::fleet::{FleetAssignment, FleetUnitKind, fleet_unit_stats, hull_command_capacity};
use domain::industry::{
    FactoryKind, ForgeRecipe, SavedSectorStructure, ShipyardOutputMode, ShipyardRecipe,
    StructureKind, sector_asteroid_nodes,
};
use domain::models::Position;
use domain::progression::ShipHullId;
use domain::save::{decode_and_validate_save, encode_save};
use domain::sector::SectorId;
use sim::{
    ActiveSector, Alien, EmpireReserveState, FleetUnit, Health, LoadSaveDataMessage, MiningHub,
    OutpostFactory, PersistentSectorData, PlaceOutpostStructureMessage, Player, PlayerLoadout,
    PlayerProgression, PurchaseShipHullMessage, RaiderTarget, RecruitFleetUnitMessage,
    SectorRaidEntry, SectorRaidState, SectorRegistry, SelectShipHullMessage,
    SellOutpostStructureMessage, SimClockTimers, extract_save_data_from_world, to_bevy_vec2,
};

fn count_live_wing_units(app: &mut App) -> (usize, u32) {
    let mut q = app.world_mut().query::<(&FleetUnit, &Health)>();
    let mut count = 0usize;
    let mut cmd_cost = 0u32;
    for (unit, hp) in q.iter(app.world()) {
        if hp.current > 0.0 && unit.assignment == FleetAssignment::FlagshipWing {
            count += 1;
            cmd_cost += fleet_unit_stats(unit.kind).command_cost;
        }
    }
    (count, cmd_cost)
}

fn spawn_amber_belt_outpost_and_trigger_live_raid(app: &mut App) -> (u64, usize) {
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 500_000;
        prog.scrap = 500;
        prog.ore = 1_000;
    }
    warp_to_sector(app, SectorId::AmberBelt);

    let ast = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
    let hub_pos = to_bevy_vec2(Position::new(ast.x + 140.0, ast.y));
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(app, 2);

    let hub_id = {
        let mut q = app.world_mut().query::<&MiningHub>();
        q.single(app.world())
            .expect("MiningHub must exist")
            .structure_id
    };

    // Push threat to 100.0 and step to trigger a live outpost raid
    app.world_mut()
        .resource_mut::<SectorRaidState>()
        .sectors
        .insert(
            SectorId::AmberBelt,
            SectorRaidEntry {
                threat: 100.0,
                raid_count: 0,
            },
        );
    step_ticks(app, 5);

    let live_raiders = {
        let mut q = app
            .world_mut()
            .query_filtered::<&Health, (With<Alien>, With<RaiderTarget>)>();
        q.iter(app.world()).filter(|hp| hp.current > 0.0).count()
    };
    assert!(
        live_raiders > 0,
        "Live outpost raid must have spawned in AmberBelt"
    );
    assert_eq!(
        app.world().resource::<SectorRaidState>().active_raid_sector,
        Some(SectorId::AmberBelt)
    );
    (hub_id, live_raiders)
}

#[test]
fn hull_downsize_auto_docks_overflow_wing_to_reserve_with_zero_loss_across_save_reload() {
    let mut app = build_headless_sim_app(0xA0D0_0001);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 2_000_000;
        prog.scrap = 500;
    }

    // Buy & equip AegisTitan (command cap 16)
    app.world_mut().write_message(PurchaseShipHullMessage {
        hull: ShipHullId::AegisTitan,
    });
    step_ticks(&mut app, 2);
    assert_eq!(
        app.world().resource::<PlayerLoadout>().active_hull,
        ShipHullId::AegisTitan
    );

    // Recruit 3 SiegeFrigates (3 * 3 = 9) + 2 Vanguards (2 * 1 = 2) = 11 command cost (> DartMk1 cap 4)
    for kind in [
        FleetUnitKind::SiegeFrigate,
        FleetUnitKind::SiegeFrigate,
        FleetUnitKind::SiegeFrigate,
        FleetUnitKind::VanguardInterceptor,
        FleetUnitKind::VanguardInterceptor,
    ] {
        app.world_mut()
            .write_message(RecruitFleetUnitMessage { kind });
    }
    step_ticks(&mut app, 2);

    let (wing_before, cmd_before) = count_live_wing_units(&mut app);
    assert_eq!(wing_before, 5);
    assert_eq!(cmd_before, 11);
    assert_eq!(app.world().resource::<EmpireReserveState>().pool.total(), 0);

    // Downsize to DartMk1 (command cap 4): keeps 1 Frigate (3) + 1 Vanguard (1) = 4, docks 2 Frigates + 1 Vanguard
    app.world_mut().write_message(SelectShipHullMessage {
        hull: ShipHullId::DartMk1,
    });
    step_ticks(&mut app, 2);

    let dart_cap = hull_command_capacity(ShipHullId::DartMk1);
    let (wing_after, cmd_after) = count_live_wing_units(&mut app);
    let reserve_after = app.world().resource::<EmpireReserveState>().pool;
    assert!(
        cmd_after <= dart_cap,
        "Live wing command cost ({cmd_after}) must not exceed DartMk1 cap ({dart_cap})"
    );
    assert_eq!(
        wing_after + reserve_after.total(),
        5,
        "All 5 ships must be preserved across live wing + EmpireReserveState"
    );
    assert_eq!(wing_after, 2);
    assert_eq!(cmd_after, dart_cap);
    assert_eq!(reserve_after.frigates, 2);
    assert_eq!(reserve_after.vanguards, 1);

    // Round-trip save -> encode -> decode -> reload and verify zero unit loss
    let saved = extract_save_data_from_world(app.world_mut()).expect("save snapshot");
    let encoded = encode_save(&saved, 1_770_000_000).expect("encode save");
    let decoded = decode_and_validate_save(&encoded).expect("decode save");
    assert_eq!(decoded.fleet_units.len(), 2);
    assert_eq!(decoded.reserve_pool.total(), 3);

    app.world_mut()
        .write_message(LoadSaveDataMessage { data: decoded });
    step_ticks(&mut app, 2);

    let (wing_reloaded, cmd_reloaded) = count_live_wing_units(&mut app);
    let reserve_reloaded = app.world().resource::<EmpireReserveState>().pool;
    assert_eq!(wing_reloaded, 2);
    assert_eq!(cmd_reloaded, dart_cap);
    assert_eq!(reserve_reloaded.frigates, 2);
    assert_eq!(reserve_reloaded.vanguards, 1);
    assert_eq!(wing_reloaded + reserve_reloaded.total(), 5);
}

#[test]
fn warping_out_mid_raid_demotes_surviving_raiders_to_offscreen_and_repromotes_on_return() {
    let mut app = build_headless_sim_app(0xA0D0_0002);
    let (hub_id, live_raiders_before) = spawn_amber_belt_outpost_and_trigger_live_raid(&mut app);

    // Warp back to FrontierBay mid-raid
    warp_to_sector(&mut app, SectorId::FrontierBay);

    {
        let raid_state = app.world().resource::<SectorRaidState>();
        assert_eq!(raid_state.active_raid_sector, None);
        let demoted = raid_state
            .offscreen_raids
            .iter()
            .find(|r| r.sector == SectorId::AmberBelt)
            .expect("Live AmberBelt raid must demote to offscreen_raids on warp");
        assert_eq!(demoted.target_hub_id, hub_id);
        assert_eq!(demoted.remaining_raiders, live_raiders_before);
        assert!(demoted.raider_power > 0.0);
    }

    // Warping back into AmberBelt promotes the off-screen raid right back to live raiders
    warp_to_sector(&mut app, SectorId::AmberBelt);
    let live_raiders_after = {
        let mut q = app
            .world_mut()
            .query_filtered::<&Health, (With<Alien>, With<RaiderTarget>)>();
        q.iter(app.world()).filter(|hp| hp.current > 0.0).count()
    };
    assert_eq!(live_raiders_after, live_raiders_before);
    assert_eq!(
        app.world().resource::<SectorRaidState>().active_raid_sector,
        Some(SectorId::AmberBelt)
    );
    assert!(
        !app.world()
            .resource::<SectorRaidState>()
            .offscreen_raids
            .iter()
            .any(|r| r.sector == SectorId::AmberBelt)
    );
}

#[test]
fn dying_mid_raid_demotes_surviving_raiders_to_offscreen_instead_of_deleting_raid() {
    let mut app = build_headless_sim_app(0xA0D0_0003);
    let (hub_id, live_raiders_before) = spawn_amber_belt_outpost_and_trigger_live_raid(&mut app);

    // Destroy the player mid-raid in AmberBelt -> triggers respawn in FrontierBay
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Health, With<Player>>();
        q.single_mut(app.world_mut()).expect("player").current = 0.0;
    }
    step_ticks(&mut app, 2);

    assert_eq!(
        app.world().resource::<ActiveSector>().current,
        SectorId::FrontierBay
    );
    let raid_state = app.world().resource::<SectorRaidState>();
    assert_eq!(raid_state.active_raid_sector, None);
    let demoted = raid_state
        .offscreen_raids
        .iter()
        .find(|r| r.sector == SectorId::AmberBelt)
        .expect("Live AmberBelt raid must demote to offscreen_raids on player death");
    assert_eq!(demoted.target_hub_id, hub_id);
    assert_eq!(demoted.remaining_raiders, live_raiders_before);
    assert!(demoted.raider_power > 0.0);
}

#[test]
fn orphaned_factory_loses_power_despite_distant_hub_and_f64_clock_runs_past_524288s() {
    let mut app = build_headless_sim_app(0xA0D0_0004);
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 500_000;
        prog.scrap = 500;
        prog.ore = 1_000;
    }
    warp_to_sector(&mut app, SectorId::AmberBelt);

    // Clear roaming aliens so the test isolates factory power behavior deterministically
    let alien_entities: Vec<Entity> = {
        let mut q = app.world_mut().query_filtered::<Entity, With<Alien>>();
        q.iter(app.world()).collect()
    };
    for e in alien_entities {
        app.world_mut().despawn(e);
    }

    // Build two distant hubs (> 460px tether apart) and a ScrapSmelter tethered to Hub 1
    let asteroids = sector_asteroid_nodes(SectorId::AmberBelt);
    let hub1_pos = to_bevy_vec2(Position::new(
        asteroids[0].position.x + 140.0,
        asteroids[0].position.y,
    ));
    let hub2_pos = to_bevy_vec2(Position::new(
        asteroids[4].position.x + 140.0,
        asteroids[4].position.y,
    ));
    assert!(hub1_pos.distance(hub2_pos) > 1_000.0);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub1_pos,
    });
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub2_pos,
    });
    step_ticks(&mut app, 2);

    let factory_pos = hub1_pos + Vec2::new(140.0, 0.0);
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Factory(FactoryKind::ScrapSmelter),
        position: factory_pos,
    });
    step_ticks(&mut app, 2);

    let hub1_id = {
        let mut q = app.world_mut().query::<&OutpostFactory>();
        let fac = q.single(app.world()).expect("factory must exist");
        assert!(fac.parent_hub_id > 0);
        fac.parent_hub_id
    };

    // Sell Hub 1 -> factory becomes orphaned (parent_hub_id == 0) while Hub 2 survives far away
    app.world_mut().write_message(SellOutpostStructureMessage {
        structure_id: hub1_id,
    });
    step_ticks(&mut app, 2);

    let prog_before = {
        let mut q = app.world_mut().query::<&OutpostFactory>();
        let fac = q.single(app.world()).expect("factory must still exist");
        assert_eq!(fac.parent_hub_id, 0);
        fac.cycle_progress
    };
    let credits_before = app.world().resource::<PlayerProgression>().credits;

    // Step 10 seconds (600 ticks): orphaned factory must NOT advance progress or smelt credits
    step_ticks(&mut app, 600);
    let prog_after = {
        let mut q = app.world_mut().query::<&OutpostFactory>();
        q.single(app.world()).expect("factory").cycle_progress
    };
    assert!(
        (prog_after - prog_before).abs() < 1e-6,
        "Orphaned factory must stay unpowered even when a distant hub lives"
    );
    assert_eq!(
        app.world().resource::<PlayerProgression>().credits,
        credits_before
    );

    // Verify f64 clock off-screen production continues past 524_288.0_f64s (where f32 froze)
    warp_to_sector(&mut app, SectorId::FrontierBay);
    {
        let mut timers = app.world_mut().resource_mut::<SimClockTimers>();
        timers.sim_elapsed_secs = 524_288.0_f64;
        timers.background_prod_accumulator = 0.0;
    }
    app.world_mut()
        .resource_mut::<SectorRegistry>()
        .sectors
        .insert(
            SectorId::CrimsonRift,
            PersistentSectorData {
                structures: vec![SavedSectorStructure {
                    structure_id: 901,
                    kind: StructureKind::MiningHub,
                    position: Position::new(3_220.0, 3_120.0),
                    hp: 14_000.0,
                    shield: 8_000.0,
                    tier: 2,
                    parent_hub_id: 0,
                    forge_recipe: ForgeRecipe::default(),
                    shipyard_recipe: ShipyardRecipe::default(),
                    paused: false,
                    output_mode: ShipyardOutputMode::default(),
                    cycle_progress: 0.0,
                    ore_remainder: 0.0,
                }],
                last_sim_elapsed_secs: 524_288.0_f64,
                ..Default::default()
            },
        );

    let ore_before = app.world().resource::<PlayerProgression>().ore;
    // Step 310 ticks (> 5.0s background production cadence)
    step_ticks(&mut app, 310);
    let ore_after = app.world().resource::<PlayerProgression>().ore;
    assert!(
        ore_after > ore_before,
        "Off-screen production must keep generating ore past 524_288.0s with f64 clock (before={ore_before}, after={ore_after})"
    );
    assert!(
        app.world().resource::<SimClockTimers>().sim_elapsed_secs > 524_293.0_f64,
        "SimClockTimers::sim_elapsed_secs must advance smoothly past 524_288.0s"
    );
}
