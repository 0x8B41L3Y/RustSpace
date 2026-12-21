//! Multi-system headless soak tests verifying end-to-end state transitions across
//! hundreds of 60 Hz ticks against panics, NaN values, supply/unit leaks, and dirty reset state.

mod common;

use bevy::prelude::*;
use common::{build_headless_sim_app, step_ticks, warp_to_sector};
use domain::config::PLAYER_SPAWN_POSITION;
use domain::fleet::{
    EmpireReservePool, FleetAssignment, FleetUnitKind, MAX_SECTOR_FLEET_UNITS, TransitSquad,
    fleet_unit_stats, hull_command_capacity,
};
use domain::industry::{
    FactoryKind, StructureKind, sector_asteroid_nodes, sector_supports_outposts,
};
use domain::models::{Faction, LaserAmmoType, Position};
use domain::progression::ShipHullId;
use domain::quests::QuestId;
use domain::save::{SavedFleetUnit, decode_and_validate_save, encode_save};
use domain::sector::SectorId;
use sim::{
    ActiveSector, AimState, Alien, Boss, BossShieldPylon, ConquestState,
    ContinueDefenseEndlessMessage, DefensePhase, DefenseTurret, DefenseWaveState,
    DeployFromReserveMessage, DevCommandMessage, EmpireOverviewCache, EmpireReserveState,
    FleetTransitRegistry, FleetUnit, Health, LaserProjectile, LaunchReplaySiegeMessage,
    LaunchSectorSweepMessage, LoadSaveDataMessage, MiningHub, OutpostFactory, PendingQuestToasts,
    PersistentSectorData, PlaceOutpostStructureMessage, Player, PlayerInput, PlayerLoadout,
    PlayerProgression, Position2D, ProximityMine, PurchaseShipHullMessage, QuestState,
    RaiderTarget, RecruitFleetUnitMessage, ResetProgressMessage, SectorRaidEntry, SectorRaidState,
    SectorRegistry, SectorScoped, SelectShipHullMessage, Shield, SimClockTimers,
    StartDefenseWaveEarlyMessage, StrongholdCore, StrongholdShieldPylon,
    extract_save_data_from_world, to_bevy_vec2,
};

type HealthyFilter = Or<(
    With<Player>,
    With<Alien>,
    With<FleetUnit>,
    With<MiningHub>,
    With<OutpostFactory>,
    With<DefenseTurret>,
    With<Boss>,
    With<StrongholdCore>,
)>;

fn assert_world_finite_and_healthy(app: &mut App) {
    let mut q = app
        .world_mut()
        .query_filtered::<(&Position2D, &Health, &Shield), HealthyFilter>();
    for (pos, hp, sh) in q.iter(app.world()) {
        assert!(pos.0.is_finite(), "Non-finite Position2D: {:?}", pos.0);
        assert!(
            hp.current.is_finite() && hp.max.is_finite() && hp.max > 0.0 && hp.current >= 0.0,
            "Invalid Health: {}/{}",
            hp.current,
            hp.max
        );
        assert!(
            sh.current.is_finite() && sh.max.is_finite() && sh.max >= 0.0 && sh.current >= 0.0,
            "Invalid Shield: {}/{}",
            sh.current,
            sh.max
        );
    }
    let live_fleet = count_live_fleet(app);
    assert!(
        live_fleet <= MAX_SECTOR_FLEET_UNITS,
        "Live FleetUnit count ({live_fleet}) exceeded cap ({MAX_SECTOR_FLEET_UNITS})"
    );
    let elapsed = app.world().resource::<SimClockTimers>().sim_elapsed_secs;
    assert!(elapsed.is_finite(), "sim_elapsed_secs must be finite");
}

fn step_checked(app: &mut App, bursts: usize, ticks_per_burst: usize) {
    for _ in 0..bursts {
        step_ticks(app, ticks_per_burst);
        assert_world_finite_and_healthy(app);
    }
}

fn grant_resources(app: &mut App, credits: u32, scrap: u32, ore: u32) {
    let mut p = app.world_mut().resource_mut::<PlayerProgression>();
    (p.credits, p.scrap, p.ore) = (credits, scrap, ore);
}

fn place_structure(app: &mut App, kind: StructureKind, position: Vec2) {
    app.world_mut()
        .write_message(PlaceOutpostStructureMessage { kind, position });
    step_ticks(app, 2);
}

fn deploy_amber(app: &mut App, hub_id: u64, vanguards: u32, aegis_drones: u32, frigates: u32) {
    app.world_mut().write_message(DeployFromReserveMessage {
        sector: SectorId::AmberBelt,
        hub_id,
        vanguards,
        aegis_drones,
        frigates,
    });
    step_ticks(app, 2);
}

fn seed_raid(app: &mut App, sector: SectorId, threat: f32, raid_count: u32) {
    app.world_mut()
        .resource_mut::<SectorRaidState>()
        .sectors
        .insert(sector, SectorRaidEntry { threat, raid_count });
}

fn push_amber_transit(app: &mut App, hub_id: u64, kind: FleetUnitKind, count: usize, secs: f32) {
    let s = fleet_unit_stats(kind);
    let unit = SavedFleetUnit {
        kind,
        hp: s.hp,
        shield: s.shield,
    };
    let squad = TransitSquad {
        id: hub_id + 400,
        from_sector: SectorId::FrontierBay,
        to_sector: SectorId::AmberBelt,
        target_hub_id: Some(hub_id),
        units: vec![unit; count],
        remaining_secs: secs,
        total_secs: 8.0,
    };
    let mut reg = app.world_mut().resource_mut::<FleetTransitRegistry>();
    reg.squads.push(squad);
}

fn count_live_fleet(app: &mut App) -> usize {
    let mut q = app.world_mut().query::<(&FleetUnit, &Health)>();
    q.iter(app.world())
        .filter(|(_, hp)| hp.current > 0.0)
        .count()
}

fn count_live_wing(app: &mut App) -> (usize, u32) {
    let mut q = app.world_mut().query::<(&FleetUnit, &Health)>();
    q.iter(app.world())
        .filter(|(u, hp)| hp.current > 0.0 && u.assignment == FleetAssignment::FlagshipWing)
        .fold((0, 0), |(c, cmd), (u, _)| {
            (c + 1, cmd + fleet_unit_stats(u.kind).command_cost)
        })
}

fn count_all_empire_ships(app: &mut App) -> usize {
    let active_fleet = count_live_fleet(app);
    let w = app.world();
    let active = w.resource::<ActiveSector>().current;
    let offscreen: usize = w
        .resource::<SectorRegistry>()
        .sectors
        .iter()
        .filter(|&(&sec, _)| sec != active && sector_supports_outposts(sec))
        .map(|(_, d)| {
            d.garrison_units.iter().filter(|u| u.hp > 0.0).count()
                + d.sweep_units.iter().filter(|u| u.hp > 0.0).count()
        })
        .sum();
    let transit: usize = w
        .resource::<FleetTransitRegistry>()
        .squads
        .iter()
        .map(|s| s.units.len())
        .sum();
    active_fleet + offscreen + transit + w.resource::<EmpireReserveState>().pool.total()
}

fn kill_all<T: Component>(app: &mut App) {
    let mut q = app.world_mut().query_filtered::<&mut Health, With<T>>();
    for mut hp in q.iter_mut(app.world_mut()) {
        hp.current = 0.0;
    }
}

fn single_factory(app: &mut App) -> OutpostFactory {
    let mut q = app.world_mut().query::<&OutpostFactory>();
    *q.single(app.world()).expect("OutpostFactory")
}

fn player_aim(app: &mut App) -> AimState {
    let mut q = app.world_mut().query_filtered::<&AimState, With<Player>>();
    *q.single(app.world()).expect("player AimState")
}

fn liberate_active_sector(app: &mut App, sector: SectorId) {
    kill_all::<StrongholdShieldPylon>(app);
    step_ticks(app, 3);
    kill_all::<StrongholdCore>(app);
    step_ticks(app, 2);
    for _ in 0..4 {
        kill_all::<BossShieldPylon>(app);
        kill_all::<Boss>(app);
        step_ticks(app, 2);
        let bosses = app.world_mut().query::<&Boss>().iter(app.world()).count();
        if bosses == 0 {
            break;
        }
    }
    assert!(app.world().resource::<ConquestState>().is_liberated(sector));
}

#[test]
fn soak_200_unit_battle_warp_mid_raid_hull_downsize_and_save_reload() {
    let mut app = build_headless_sim_app(0xF4EE_0001);
    grant_resources(&mut app, 5_000_000, 5_000, 5_000);

    // Purchase/equip AegisTitan (16 cap) & recruit multi-class FlagshipWing (> 8 cmd)
    let buy = PurchaseShipHullMessage {
        hull: ShipHullId::AegisTitan,
    };
    app.world_mut().write_message(buy);
    step_ticks(&mut app, 2);
    let active_hull = app.world().resource::<PlayerLoadout>().active_hull;
    assert_eq!(active_hull, ShipHullId::AegisTitan);

    for (kind, n) in [
        (FleetUnitKind::SiegeFrigate, 3),
        (FleetUnitKind::AegisSupportDrone, 2),
        (FleetUnitKind::VanguardInterceptor, 3),
    ] {
        for _ in 0..n {
            app.world_mut()
                .write_message(RecruitFleetUnitMessage { kind });
        }
    }
    step_ticks(&mut app, 2);
    let (wing_init, cmd_init) = count_live_wing(&mut app);
    let titan_cap = hull_command_capacity(ShipHullId::AegisTitan);
    assert_eq!((wing_init, cmd_init), (8, titan_cap));
    assert!(cmd_init > 8);

    // Warp to AmberBelt, build MiningHub + FleetShipyard, seed 180 garrison + sweep units
    warp_to_sector(&mut app, SectorId::AmberBelt);
    assert_world_finite_and_healthy(&mut app);

    let ast = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
    let hub_pos = to_bevy_vec2(Position::new(ast.x + 140.0, ast.y));
    place_structure(&mut app, StructureKind::MiningHub, hub_pos);
    let shipyard = StructureKind::Factory(FactoryKind::FleetShipyard);
    place_structure(&mut app, shipyard, hub_pos + Vec2::new(160.0, 0.0));
    let mut hq = app.world_mut().query::<&MiningHub>();
    let hub_id = hq.single(app.world()).expect("Hub").structure_id;

    app.world_mut().resource_mut::<EmpireReserveState>().pool = EmpireReservePool {
        vanguards: 100,
        aegis_drones: 40,
        frigates: 40,
    };
    deploy_amber(&mut app, hub_id, 60, 20, 20);
    app.world_mut().write_message(LaunchSectorSweepMessage {
        sector: SectorId::AmberBelt,
        vanguards: 40,
        aegis_drones: 20,
        frigates: 20,
        auto_reinforce: false,
    });
    step_ticks(&mut app, 2);
    assert!((180..=MAX_SECTOR_FLEET_UNITS).contains(&count_live_fleet(&mut app)));
    assert_world_finite_and_healthy(&mut app);

    // Trigger live outpost raid, step 60 ticks of live combat, then warp back to FrontierBay
    seed_raid(&mut app, SectorId::AmberBelt, 100.0, 0);
    step_ticks(&mut app, 5);
    let rs = app.world().resource::<SectorRaidState>();
    assert_eq!(rs.active_raid_sector, Some(SectorId::AmberBelt));
    step_checked(&mut app, 2, 30);

    warp_to_sector(&mut app, SectorId::FrontierBay);
    {
        let rs = app.world().resource::<SectorRaidState>();
        assert_eq!(rs.active_raid_sector, None);
        let demoted = rs
            .offscreen_raids
            .iter()
            .find(|r| r.sector == SectorId::AmberBelt)
            .expect("Live AmberBelt raid must demote on warp");
        assert!(demoted.remaining_raiders > 0 && demoted.raider_power > 0.0);
    }

    // Queue inbound transit squad and step 600 ticks (10s) off-screen
    push_amber_transit(&mut app, hub_id, FleetUnitKind::VanguardInterceptor, 2, 4.0);
    step_checked(&mut app, 3, 200);
    let squads = &app.world().resource::<FleetTransitRegistry>().squads;
    assert!(
        squads.is_empty(),
        "Transit must arrive during 600-tick soak"
    );

    // Downsize hull to DartMk1 (4 cap) -> overflow docks into Reserve with zero ship loss
    let (wing_before, _) = count_live_wing(&mut app);
    let reserve_before = app.world().resource::<EmpireReserveState>().pool.total();
    let downsize = SelectShipHullMessage {
        hull: ShipHullId::DartMk1,
    };
    app.world_mut().write_message(downsize);
    step_ticks(&mut app, 2);
    let hull_after = app.world().resource::<PlayerLoadout>().active_hull;
    assert_eq!(hull_after, ShipHullId::DartMk1);

    let (wing_after, cmd_after) = count_live_wing(&mut app);
    let reserve_after = app.world().resource::<EmpireReserveState>().pool.total();
    assert!(cmd_after <= hull_command_capacity(ShipHullId::DartMk1) && wing_after < wing_before);
    assert_eq!(wing_after + reserve_after, wing_before + reserve_before);

    // Round-trip save -> encode -> decode -> reload -> warp back into AmberBelt
    let raid_active = app
        .world()
        .resource::<SectorRaidState>()
        .offscreen_raids
        .iter()
        .any(|r| r.sector == SectorId::AmberBelt);
    let ships_before_save = count_all_empire_ships(&mut app);

    let saved = extract_save_data_from_world(app.world_mut()).expect("save snapshot");
    let encoded = encode_save(&saved, 1_780_000_001).expect("encode save");
    let decoded = decode_and_validate_save(&encoded).expect("decode save");
    app.world_mut()
        .write_message(LoadSaveDataMessage { data: decoded });
    step_checked(&mut app, 1, 2);
    assert_eq!(count_all_empire_ships(&mut app), ships_before_save);

    warp_to_sector(&mut app, SectorId::AmberBelt);
    assert_world_finite_and_healthy(&mut app);
    if raid_active {
        let rs = app.world().resource::<SectorRaidState>();
        assert_eq!(rs.active_raid_sector, Some(SectorId::AmberBelt));
        let mut rq = app
            .world_mut()
            .query_filtered::<&Health, (With<Alien>, With<RaiderTarget>)>();
        assert!(rq.iter(app.world()).any(|hp| hp.current > 0.0));
    }
    assert_eq!(count_all_empire_ships(&mut app), ships_before_save);
    assert!(count_live_fleet(&mut app) <= MAX_SECTOR_FLEET_UNITS);
}

#[test]
fn soak_distant_hub_loss_orphan_cleanup_and_high_f64_clock_catchup() {
    let mut app = build_headless_sim_app(0xF4EE_0002);
    grant_resources(&mut app, 500_000, 500, 1_000);
    warp_to_sector(&mut app, SectorId::AmberBelt);

    let roaming: Vec<Entity> = app
        .world_mut()
        .query_filtered::<Entity, With<Alien>>()
        .iter(app.world())
        .collect();
    for e in roaming {
        app.world_mut().despawn(e);
    }

    // Build two MiningHubs separated by > 1000px
    let ast = sector_asteroid_nodes(SectorId::AmberBelt);
    let hub1_pos = to_bevy_vec2(Position::new(ast[0].position.x + 140.0, ast[0].position.y));
    let hub2_pos = to_bevy_vec2(Position::new(ast[4].position.x + 140.0, ast[4].position.y));
    assert!(hub1_pos.distance(hub2_pos) > 1_000.0);

    place_structure(&mut app, StructureKind::MiningHub, hub1_pos);
    let hub1_id = app
        .world_mut()
        .query::<&MiningHub>()
        .single(app.world())
        .expect("h1")
        .structure_id;
    place_structure(&mut app, StructureKind::MiningHub, hub2_pos);
    let mut hq = app.world_mut().query::<&MiningHub>();
    let hub2_id = hq
        .iter(app.world())
        .find(|h| h.structure_id != hub1_id)
        .expect("h2")
        .structure_id;

    // Tether ScrapSmelter + 3 Vanguard garrisons to Hub #1, plus inbound TransitSquad
    let smelter = StructureKind::Factory(FactoryKind::ScrapSmelter);
    place_structure(&mut app, smelter, hub1_pos + Vec2::new(140.0, 0.0));
    assert_eq!(single_factory(&mut app).parent_hub_id, hub1_id);

    let mut res = app.world_mut().resource_mut::<EmpireReserveState>();
    res.pool.vanguards = 3;
    deploy_amber(&mut app, hub1_id, 3, 0, 0);
    push_amber_transit(&mut app, hub1_id, FleetUnitKind::SiegeFrigate, 2, 0.25);
    assert_eq!(count_all_empire_ships(&mut app), 5);

    // Destroy Hub #1 live while Hub #2 remains alive; step until transit arrives
    {
        let mut q = app.world_mut().query::<(&MiningHub, &mut Health)>();
        for (hub, mut hp) in q.iter_mut(app.world_mut()) {
            if hub.structure_id == hub1_id {
                hp.current = 0.0;
            }
        }
    }
    step_checked(&mut app, 1, 35);

    let fac_before = single_factory(&mut app);
    assert_eq!(fac_before.parent_hub_id, 0);
    let credits_before = app.world().resource::<PlayerProgression>().credits;
    step_checked(&mut app, 1, 180);

    let fac_after = single_factory(&mut app);
    assert_eq!(fac_after.parent_hub_id, 0);
    assert!((fac_after.cycle_progress - fac_before.cycle_progress).abs() < 1e-6);
    assert_eq!(
        app.world().resource::<PlayerProgression>().credits,
        credits_before
    );
    let squads = &app.world().resource::<FleetTransitRegistry>().squads;
    assert!(squads.is_empty());

    let expected_garrison = FleetAssignment::Garrison {
        sector: SectorId::AmberBelt,
        hub_id: hub2_id,
    };
    let mut fq = app.world_mut().query::<(&FleetUnit, &Health)>();
    let rebound: Vec<_> = fq
        .iter(app.world())
        .filter(|(_, hp)| hp.current > 0.0)
        .map(|(u, _)| u.assignment)
        .collect();
    assert_eq!(rebound.len(), 5);
    assert!(rebound.iter().all(|&a| a == expected_garrison));
    assert_eq!(count_all_empire_ships(&mut app), 5);
    let eco = &app.world().resource::<EmpireOverviewCache>().economy;
    assert_eq!(eco.total_empire_ships, 5);

    // Warp to FrontierBay, set f64 clock past 524_288.0, destroy Hub #2 via off-screen raid
    warp_to_sector(&mut app, SectorId::FrontierBay);
    {
        let mut t = app.world_mut().resource_mut::<SimClockTimers>();
        t.sim_elapsed_secs = 524_288.0_f64;
        t.background_prod_accumulator = 0.0;
        t.offscreen_raid_step_accumulator = 0.0;
    }
    {
        let mut reg = app.world_mut().resource_mut::<SectorRegistry>();
        let amber = reg.sectors.get_mut(&SectorId::AmberBelt).expect("Amber");
        amber.last_sim_elapsed_secs = 524_288.0_f64;
        let hub2 = amber
            .structures
            .iter_mut()
            .find(|s| s.structure_id == hub2_id)
            .expect("Hub #2");
        let mut cr_hub = hub2.clone();
        (hub2.hp, hub2.shield) = (400.0, 0.0);
        cr_hub.structure_id = 950;
        cr_hub.position = Position::new(3_220.0, 3_120.0);
        (cr_hub.hp, cr_hub.shield, cr_hub.tier) = (14_000.0, 8_000.0, 2);
        let cr_data = PersistentSectorData {
            structures: vec![cr_hub],
            last_sim_elapsed_secs: 524_288.0_f64,
            ..Default::default()
        };
        reg.sectors.insert(SectorId::CrimsonRift, cr_data);
    }

    seed_raid(&mut app, SectorId::AmberBelt, 100.0, 5);
    let ore_before = app.world().resource::<PlayerProgression>().ore;
    step_checked(&mut app, 3, 200);

    let w = app.world();
    let reg = w.resource::<SectorRegistry>();
    let amber = &reg.sectors[&SectorId::AmberBelt];
    let has_hub = amber
        .structures
        .iter()
        .any(|s| s.kind == StructureKind::MiningHub && s.hp > 0.0);
    assert!(!has_hub && amber.garrison_units.is_empty());
    assert!(amber.last_sim_elapsed_secs > 524_293.0_f64);
    assert!(reg.sectors[&SectorId::CrimsonRift].last_sim_elapsed_secs > 524_293.0_f64);

    let pool = w.resource::<EmpireReserveState>().pool;
    assert!(pool.frigates == 2 && pool.total() >= 2);
    assert!(w.resource::<SimClockTimers>().sim_elapsed_secs > 524_298.0_f64);
    assert!(w.resource::<PlayerProgression>().ore > ore_before);
    assert_world_finite_and_healthy(&mut app);
}

#[test]
fn soak_conquest_replay_siege_warden_victory_and_full_reset() {
    let mut app = build_headless_sim_app(0xF4EE_0003);
    grant_resources(&mut app, 500_000, 500, 500);

    // 1. Liberate AmberBelt (with an outpost hub) and CrimsonRift
    warp_to_sector(&mut app, SectorId::AmberBelt);
    let ast = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
    let hub_pos = to_bevy_vec2(Position::new(ast.x + 140.0, ast.y));
    place_structure(&mut app, StructureKind::MiningHub, hub_pos);
    liberate_active_sector(&mut app, SectorId::AmberBelt);

    warp_to_sector(&mut app, SectorId::CrimsonRift);
    liberate_active_sector(&mut app, SectorId::CrimsonRift);
    assert_eq!(app.world().resource::<ConquestState>().liberated_count(), 2);

    // 2. Warp into AmberBelt, send TWO LaunchReplaySiegeMessages same frame -> 1 Core
    warp_to_sector(&mut app, SectorId::AmberBelt);
    for _ in 0..2 {
        let msg = LaunchReplaySiegeMessage {
            sector: SectorId::AmberBelt,
        };
        app.world_mut().write_message(msg);
    }
    step_ticks(&mut app, 2);
    {
        let mut q = app.world_mut().query::<&StrongholdCore>();
        let cores: Vec<_> = q.iter(app.world()).collect();
        assert_eq!(cores.len(), 1);
        assert!(cores[0].is_replay);
    }
    step_checked(&mut app, 2, 30);

    // 3. Warp into DefenseGate -> Wave 10 Warden finale with hostile mines & projectiles
    warp_to_sector(&mut app, SectorId::FrontierBay);
    warp_to_sector(&mut app, SectorId::DefenseGate);
    app.world_mut()
        .write_message(DevCommandMessage::SkipToDefenseWave10);
    step_ticks(&mut app, 2);
    app.world_mut().write_message(StartDefenseWaveEarlyMessage);
    step_ticks(&mut app, 2);

    let mut ds = app.world_mut().resource_mut::<DefenseWaveState>();
    ds.enemies_remaining_to_spawn.clear();
    kill_all::<Alien>(&mut app);
    {
        let mut bq = app.world_mut().query::<(&Boss, &mut Health)>();
        let (_, mut hp) = bq.single_mut(app.world_mut()).expect("Warden");
        hp.current = hp.max * 0.60;
    }
    step_ticks(&mut app, 2);
    kill_all::<BossShieldPylon>(&mut app);
    step_ticks(&mut app, 2);

    let mine = ProximityMine {
        faction: Faction::Enemy,
        arm_timer: 1.0,
        lifetime: 10.0,
        trigger_radius: 65.0,
        blast_radius: 110.0,
        damage: 2_800.0,
    };
    let bolt = LaserProjectile {
        faction: Faction::Enemy,
        owner_entity: None,
        ammo_type: LaserAmmoType::Plasma,
        angle: 0.0,
        speed: 500.0,
        traveled: 0.0,
        max_range: 1_000.0,
        damage: 900.0,
        is_mortar: false,
        splash_radius: 0.0,
    };
    for pos in [Vec2::new(1_600.0, 1_200.0), Vec2::new(1_640.0, 1_260.0)] {
        let m_tf = Transform::from_xyz(pos.x, pos.y, 4.5);
        app.world_mut()
            .spawn((SectorScoped, mine, Position2D(pos), m_tf));
        let b_pos = pos - Vec2::new(50.0, 0.0);
        let b_tf = Transform::from_xyz(b_pos.x, b_pos.y, 8.0);
        app.world_mut()
            .spawn((SectorScoped, bolt, Position2D(b_pos), b_tf));
    }

    kill_all::<Boss>(&mut app);
    kill_all::<Alien>(&mut app);
    step_checked(&mut app, 1, 3);

    {
        let ds = app.world().resource::<DefenseWaveState>();
        assert_eq!(
            (ds.phase, ds.defense_gate_clears),
            (DefensePhase::Victory, 1)
        );
    }
    let mut mq = app.world_mut().query::<&ProximityMine>();
    assert!(
        !mq.iter(app.world())
            .any(|m| Faction::Player.is_hostile_to(m.faction))
    );
    let mut pq = app.world_mut().query::<&LaserProjectile>();
    assert!(
        !pq.iter(app.world())
            .any(|p| Faction::Player.is_hostile_to(p.faction))
    );

    // 4. ContinueDefenseEndlessMessage -> step ticks -> dirty state -> ResetProgressMessage
    app.world_mut().write_message(ContinueDefenseEndlessMessage);
    step_checked(&mut app, 1, 10);
    {
        let ds = app.world().resource::<DefenseWaveState>();
        assert!(ds.endless_mode && ds.wave_number == 11);
        assert!(matches!(ds.phase, DefensePhase::Prep { .. }));
    }

    app.world_mut().resource_mut::<PlayerInput>().aim_world_pos = Vec2::new(100.0, 2_500.0);
    app.world_mut()
        .resource_mut::<EmpireReserveState>()
        .pool
        .vanguards = 4;
    push_amber_transit(&mut app, 1, FleetUnitKind::VanguardInterceptor, 1, 5.0);
    seed_raid(&mut app, SectorId::AmberBelt, 55.0, 1);
    let mut toasts = app.world_mut().resource_mut::<PendingQuestToasts>();
    toasts.queue.push(QuestId::FlightCheck);
    app.update();

    // ResetProgressMessage: verify exact immediate reset on tick 1, then step tick 2
    app.world_mut().write_message(ResetProgressMessage);
    step_ticks(&mut app, 1);

    let spawn_pos = to_bevy_vec2(PLAYER_SPAWN_POSITION);
    let aim_t1 = player_aim(&mut app);
    assert!(aim_t1.angle.abs() < 1e-6 && !aim_t1.facing_left);
    assert!(aim_t1.target_world.distance(spawn_pos + Vec2::X * 100.0) < 1e-3);
    assert_eq!(
        app.world().resource::<SimClockTimers>().sim_elapsed_secs,
        0.0
    );

    step_checked(&mut app, 1, 1);
    let aim_t2 = player_aim(&mut app);
    assert!(aim_t2.angle.is_finite() && aim_t2.target_world == Vec2::ZERO);

    let w = app.world();
    assert_eq!(w.resource::<ActiveSector>().current, SectorId::FrontierBay);
    assert_eq!(*w.resource::<ConquestState>(), ConquestState::default());
    let ds = w.resource::<DefenseWaveState>();
    assert_eq!(*ds, DefenseWaveState::default());
    assert_eq!(ds.defense_gate_clears, 0);
    assert_eq!(*w.resource::<QuestState>(), QuestState::default());
    assert!(w.resource::<PendingQuestToasts>().queue.is_empty());
    let rs = w.resource::<SectorRaidState>();
    assert!(
        rs.sectors.is_empty() && rs.active_raid_sector.is_none() && rs.offscreen_raids.is_empty()
    );
    assert!(w.resource::<SectorRegistry>().sectors.is_empty());
    let reserve = w.resource::<EmpireReserveState>();
    assert!(reserve.pool.is_empty() && !reserve.shipyards_globally_paused);
    assert!(w.resource::<FleetTransitRegistry>().squads.is_empty());
    assert!(w.resource::<SimClockTimers>().sim_elapsed_secs < 0.05);
}
